//! Windows' own small recogniser, for a few fixed phrases ("Jarvis, stop"). It
//! works without internet and understands nothing else. Everything stays on this PC.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::{NotRead, Read};

/// It takes a few hundredths of a second for a second of sound.
const LONGEST: Duration = Duration::from_secs(5);

/// What came while it listened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Came {
    Nothing,
    /// One of the phrases, and whether Windows is sure of it.
    Phrase {
        sure: bool,
        /// The same for its least sure word: -1, 0 or 1 (low, usual, high).
        weakest: i8,
        /// From 0 to 1, by the recogniser's own measure.
        engine: f32,
    },
    /// The file or the sound has no more sound.
    End,
}

/// What it listens to.
#[derive(Clone, Copy, Debug)]
pub enum To<'a> {
    Microphone,
    /// A WAV.
    File(&'a Path),
    /// One that is there already, with the rate of [`crate::microphone::RATE`].
    Sound(&'a [i16]),
}

/// Belongs to the thread that made it.
pub struct Listener(here::Listener);

impl Listener {
    /// It does not listen yet.
    ///
    /// # Errors
    /// Windows has no recogniser for its language, or there is no microphone.
    pub fn new(phrases: &[&str], to: To) -> Read<Self> {
        here::Listener::new(phrases, to).map(Self)
    }

    /// Takes the microphone, or gives it back.
    ///
    /// # Errors
    /// Windows refuses.
    pub fn listen(&self, on: bool) -> Read<()> {
        self.0.listen(on)
    }

    /// Waits so long for one of the phrases.
    ///
    /// # Errors
    /// Windows refuses.
    pub fn wait(&self, ms: u32) -> Read<Came> {
        self.0.wait(ms)
    }
}

/// A phrase that was found in a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// For its least sure word: -1, 0 or 1 (low, usual, high).
    pub weakest: i8,
    /// From 0 to 1, by the recogniser's own measure.
    pub engine: f32,
}

impl Found {
    /// The recogniser knows nothing else than the phrases, so it finds one now and then
    /// in other words too, but then it is not sure of every word.
    #[must_use]
    pub fn is_sure(&self) -> bool {
        self.weakest >= 0 && self.engine >= 0.75
    }
}

/// Looks for one of the phrases in a short sound: the surest one.
///
/// # Errors
/// Windows has no recogniser for its language, or refuses.
pub fn find(phrases: &[&str], sound: &[i16]) -> Read<Option<Found>> {
    // The recogniser judges what stands between two pauses.
    let quiet = [0; crate::microphone::RATE as usize * 3 / 10];
    let sound = [&quiet[..], sound, &quiet[..]].concat();
    let listener = Listener::new(phrases, To::Sound(&sound))?;
    listener.listen(true)?;
    let end = Instant::now() + LONGEST;
    let mut best: Option<Found> = None;
    while Instant::now() < end {
        match listener.wait(200)? {
            Came::Phrase { weakest, engine, .. } => {
                if best.is_none_or(|best| engine > best.engine) {
                    best = Some(Found { weakest, engine });
                }
            }
            Came::End => return Ok(best),
            Came::Nothing => {}
        }
    }
    Err(NotRead::Refused("Windows' recogniser does not come to an end".into()))
}

#[cfg(not(windows))]
mod here {
    use super::{Came, To};
    use crate::{NotRead, Read};

    pub struct Listener;

    impl Listener {
        pub fn new(_: &[&str], _: To) -> Read<Self> {
            Err(NotRead::OnlyWindows)
        }

        pub fn listen(&self, _: bool) -> Read<()> {
            Err(NotRead::OnlyWindows)
        }

        pub fn wait(&self, _: u32) -> Read<Came> {
            Err(NotRead::OnlyWindows)
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::ptr::null;

    use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, ISpRecoContext, ISpRecoGrammar, ISpRecoResult, ISpRecognizer,
        ISpStream, SPCAT_AUDIOIN, SPEI_END_SR_STREAM, SPEI_RECOGNITION, SPEVENT, SPFM_OPEN_READONLY, SPRAF_Active,
        SPRAF_TopLevel, SPRS_ACTIVE, SPRST_ACTIVE, SPRST_INACTIVE, SPSTATEHANDLE, SPWT_LEXICAL, SpInprocRecognizer,
        SpObjectToken, SpObjectTokenCategory, SpStream,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::SHCreateMemStream;
    use windows::core::{GUID, HSTRING, Interface, PCWSTR, w};

    use super::{Came, To};
    use crate::microphone::RATE;
    use crate::win::Com;
    use crate::{NotRead, Read};

    /// The number of the only rule.
    const PHRASES: u32 = 1;
    /// `SPDFID_WaveFormatEx` of Windows' `sapi.h`.
    const WAVE: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
    const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };

    pub struct Listener {
        // Let go in this order, and Windows' objects as the last.
        _grammar: ISpRecoGrammar,
        context: ISpRecoContext,
        recognizer: ISpRecognizer,
        _com: Com,
    }

    fn no(e: windows::core::Error) -> NotRead {
        NotRead::Refused(format!("{} {}", e.message(), e.code()).trim().to_owned())
    }

    fn made<T: Interface>(what: &GUID) -> Read<T> {
        // SAFETY: COM is ready on this thread, and the type asks for its own interface.
        unsafe { CoCreateInstance(what, None, CLSCTX_INPROC_SERVER) }.map_err(no)
    }

    /// The bit of an event, with the two that Windows wants to see besides (SPFEI).
    const fn bit(event: i32) -> u64 {
        (1 << event) | (1 << 30) | (1 << 33)
    }

    impl Listener {
        pub fn new(phrases: &[&str], to: To) -> Read<Self> {
            let com = Com::here();
            let recognizer: ISpRecognizer = made(&SpInprocRecognizer)?;
            // SAFETY: every object lives on this thread and is held while it is used; each
            // text ends with a zero and outlives its call.
            unsafe {
                match to {
                    To::File(file) => {
                        let stream: ISpStream = made(&SpStream)?;
                        let name = HSTRING::from(file.as_os_str());
                        stream
                            .BindToFile(&name, SPFM_OPEN_READONLY, None, None, 0)
                            .map_err(no)?;
                        recognizer.SetInput(&stream, true).map_err(no)?;
                    }
                    To::Sound(sound) => {
                        let bytes: Vec<u8> = sound.iter().flat_map(|one| one.to_le_bytes()).collect();
                        let memory = SHCreateMemStream(Some(&bytes))
                            .ok_or_else(|| NotRead::Refused("Windows has no room for the sound".into()))?;
                        let stream: ISpStream = made(&SpStream)?;
                        stream.SetBaseStream(&memory, &WAVE, &FORMAT).map_err(no)?;
                        recognizer.SetInput(&stream, true).map_err(no)?;
                    }
                    To::Microphone => {
                        let all: ISpObjectTokenCategory = made(&SpObjectTokenCategory)?;
                        all.SetId(SPCAT_AUDIOIN, false).map_err(no)?;
                        let usual = all.GetDefaultTokenId().map_err(no)?;
                        let microphone: ISpObjectToken = made(&SpObjectToken)?;
                        let set = microphone.SetId(PCWSTR::null(), PCWSTR(usual.0), false);
                        CoTaskMemFree(Some(usual.0.cast()));
                        set.map_err(no)?;
                        recognizer.SetInput(&microphone, true).map_err(no)?;
                    }
                }
                recognizer.SetRecoState(SPRST_INACTIVE).map_err(no)?;
                let context = recognizer.CreateRecoContext().map_err(no)?;
                context.SetNotifyWin32Event().map_err(no)?;
                let wanted = bit(SPEI_RECOGNITION.0) | bit(SPEI_END_SR_STREAM.0);
                context.SetInterest(wanted, wanted).map_err(no)?;
                let grammar = context.CreateGrammar(1).map_err(no)?;
                let mut begin = SPSTATEHANDLE::default();
                let attributes = (SPRAF_TopLevel.0 | SPRAF_Active.0) as u32;
                grammar
                    .GetRule(w!("phrases"), PHRASES, attributes, true, &raw mut begin)
                    .map_err(no)?;
                for phrase in phrases {
                    // To the state without a number: the end of the phrase.
                    grammar
                        .AddWordTransition(
                            begin,
                            SPSTATEHANDLE::default(),
                            &HSTRING::from(*phrase),
                            w!(" "),
                            SPWT_LEXICAL,
                            1.0,
                            null(),
                        )
                        .map_err(no)?;
                }
                grammar.Commit(0).map_err(no)?;
                grammar.SetRuleIdState(PHRASES, SPRS_ACTIVE).map_err(no)?;
                Ok(Self {
                    _grammar: grammar,
                    context,
                    recognizer,
                    _com: com,
                })
            }
        }

        pub fn listen(&self, on: bool) -> Read<()> {
            // SAFETY: a call on an object this thread holds.
            unsafe {
                self.recognizer
                    .SetRecoState(if on { SPRST_ACTIVE } else { SPRST_INACTIVE })
            }
            .map_err(no)?;
            if !on {
                // What was heard at the end belongs to a speech that is over.
                while self.next()? != Came::Nothing {}
            }
            Ok(())
        }

        pub fn wait(&self, ms: u32) -> Read<Came> {
            // SAFETY: as in `listen`.
            unsafe { self.context.WaitForNotifyEvent(ms) }.map_err(no)?;
            self.next()
        }

        /// The next thing that happened already.
        fn next(&self) -> Read<Came> {
            let (mut event, mut count) = (SPEVENT::default(), 0);
            // SAFETY: room for one event, and it is told so.
            unsafe { self.context.GetEvents(1, &raw mut event, &raw mut count) }.map_err(no)?;
            if count == 0 {
                return Ok(Came::Nothing);
            }
            let what = event._bitfield & 0xffff;
            if what == SPEI_END_SR_STREAM.0 {
                return Ok(Came::End);
            }
            if what != SPEI_RECOGNITION.0 || event.lParam.0 == 0 {
                return Ok(Came::Nothing);
            }
            // SAFETY: with this event Windows hands over a result, and with it the duty to
            // let it go; the phrase is a copy that is ours to free.
            unsafe {
                let result = ISpRecoResult::from_raw(event.lParam.0 as *mut _);
                let phrase = result.GetPhrase().map_err(no)?;
                let what = &(*phrase).Base;
                let count = what.Rule.ulCountOfElements as usize;
                let weakest = if what.pElements.is_null() {
                    -1
                } else {
                    let words = std::slice::from_raw_parts(what.pElements, count);
                    words.iter().map(|word| word.ActualConfidence).min().unwrap_or(-1)
                };
                let came = Came::Phrase {
                    sure: what.Rule.Confidence >= 0,
                    weakest,
                    engine: what.Rule.SREngineConfidence,
                };
                CoTaskMemFree(Some(phrase.cast()));
                Ok(came)
            }
        }
    }
}
