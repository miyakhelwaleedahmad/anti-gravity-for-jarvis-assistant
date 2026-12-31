//! Windows' own small recogniser, for a few fixed phrases ("Jarvis, stop"). It
//! works without internet and understands nothing else. Everything stays on this PC.

use std::path::Path;

use crate::Read;

/// What came while it listened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Came {
    Nothing,
    /// One of the phrases, and whether Windows is sure of it.
    Phrase {
        sure: bool,
        /// The same for its least sure word: -1, 0 or 1.
        weakest: i8,
        engine: f32,
    },
    /// Something else than the phrases.
    Other,
    /// The file has no more sound.
    End,
}

/// What the phrases are held against, so that not everything becomes one of them.
#[derive(Clone, Copy, Debug)]
pub enum Against<'a> {
    Nothing,
    Phrases(&'a [&'a str]),
    /// Every word of the language.
    Everything,
}

/// Belongs to the thread that made it.
pub struct Listener(here::Listener);

impl Listener {
    /// `file`: a WAV instead of the microphone. It does not listen yet.
    ///
    /// # Errors
    /// Windows has no recogniser for its language, or there is no microphone.
    pub fn new(phrases: &[&str], against: Against, file: Option<&Path>) -> Read<Self> {
        here::Listener::new(phrases, against, file).map(Self)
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

#[cfg(not(windows))]
mod here {
    use std::path::Path;

    use super::{Against, Came};
    use crate::{NotRead, Read};

    pub struct Listener;

    impl Listener {
        pub fn new(_: &[&str], _: Against, _: Option<&Path>) -> Read<Self> {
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
    use std::path::Path;
    use std::ptr::null;

    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, ISpRecoContext, ISpRecoGrammar, ISpRecoResult, ISpRecognizer,
        ISpStream, SPCAT_AUDIOIN, SPEI_END_SR_STREAM, SPEI_RECOGNITION, SPEVENT, SPFM_OPEN_READONLY, SPLO_STATIC,
        SPRAF_Active, SPRAF_TopLevel, SPRS_ACTIVE, SPRST_ACTIVE, SPRST_INACTIVE, SPSTATEHANDLE, SPWT_LEXICAL,
        SpInprocRecognizer, SpObjectToken, SpObjectTokenCategory, SpStream,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::core::{GUID, HSTRING, Interface, PCWSTR, w};

    use super::{Against, Came};
    use crate::win::Com;
    use crate::{NotRead, Read};

    /// The numbers of the rules, and of the grammar that holds them.
    const PHRASES: u32 = 1;
    const OTHERS: u32 = 2;
    const OURS: u64 = 1;

    pub struct Listener {
        // Let go in this order, and Windows' objects as the last.
        _grammars: [Option<ISpRecoGrammar>; 2],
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
        pub fn new(phrases: &[&str], against: Against, file: Option<&Path>) -> Read<Self> {
            let com = Com::here();
            let recognizer: ISpRecognizer = made(&SpInprocRecognizer)?;
            // SAFETY: every object lives on this thread and is held while it is used; each
            // text ends with a zero and outlives its call.
            unsafe {
                if let Some(file) = file {
                    let stream: ISpStream = made(&SpStream)?;
                    let name = HSTRING::from(file.as_os_str());
                    stream
                        .BindToFile(&name, SPFM_OPEN_READONLY, None, None, 0)
                        .map_err(no)?;
                    recognizer.SetInput(&stream, true).map_err(no)?;
                } else {
                    let all: ISpObjectTokenCategory = made(&SpObjectTokenCategory)?;
                    all.SetId(SPCAT_AUDIOIN, false).map_err(no)?;
                    let usual = all.GetDefaultTokenId().map_err(no)?;
                    let microphone: ISpObjectToken = made(&SpObjectToken)?;
                    let set = microphone.SetId(PCWSTR::null(), PCWSTR(usual.0), false);
                    CoTaskMemFree(Some(usual.0.cast()));
                    set.map_err(no)?;
                    recognizer.SetInput(&microphone, true).map_err(no)?;
                }
                recognizer.SetRecoState(SPRST_INACTIVE).map_err(no)?;
                let context = recognizer.CreateRecoContext().map_err(no)?;
                context.SetNotifyWin32Event().map_err(no)?;
                let wanted = bit(SPEI_RECOGNITION.0) | bit(SPEI_END_SR_STREAM.0);
                context.SetInterest(wanted, wanted).map_err(no)?;
                let grammar = context.CreateGrammar(OURS).map_err(no)?;
                let others = if let Against::Phrases(others) = against {
                    others
                } else {
                    &[]
                };
                let attributes = (SPRAF_TopLevel.0 | SPRAF_Active.0) as u32;
                for (name, rule, phrases) in [(w!("phrases"), PHRASES, phrases), (w!("others"), OTHERS, others)] {
                    if phrases.is_empty() {
                        continue;
                    }
                    let mut begin = SPSTATEHANDLE::default();
                    grammar
                        .GetRule(name, rule, attributes, true, &raw mut begin)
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
                }
                grammar.Commit(0).map_err(no)?;
                grammar.SetRuleIdState(PHRASES, SPRS_ACTIVE).map_err(no)?;
                if !others.is_empty() {
                    grammar.SetRuleIdState(OTHERS, SPRS_ACTIVE).map_err(no)?;
                }
                let every = if matches!(against, Against::Everything) {
                    let every = context.CreateGrammar(OURS + 1).map_err(no)?;
                    every.LoadDictation(PCWSTR::null(), SPLO_STATIC).map_err(no)?;
                    every.SetDictationState(SPRS_ACTIVE).map_err(no)?;
                    Some(every)
                } else {
                    None
                };
                Ok(Self {
                    _grammars: [Some(grammar), every],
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
                // -1, 0 or 1: low, usual, high.
                let what = &(*phrase).Base;
                let words = what.Rule.ulCountOfElements as usize;
                let weakest = if what.pElements.is_null() {
                    -1
                } else {
                    let words = std::slice::from_raw_parts(what.pElements, words);
                    words.iter().map(|word| word.ActualConfidence).min().unwrap_or(-1)
                };
                let came = if what.ullGrammarID == OURS && what.Rule.ulId == PHRASES {
                    Came::Phrase {
                        sure: what.Rule.Confidence >= 0,
                        weakest,
                        engine: what.Rule.SREngineConfidence,
                    }
                } else {
                    Came::Other
                };
                CoTaskMemFree(Some(phrase.cast()));
                Ok(came)
            }
        }
    }
}
