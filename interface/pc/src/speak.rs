//! Windows' own voices, and its loudspeaker. The old brain started a PowerShell
//! for each sentence of them.

use crate::Read;

/// Says it into a WAV, in memory. It takes a moment; not for a thread that others wait for.
///
/// # Errors
/// There is no voice on this PC, or Windows refuses.
pub fn make(text: &str) -> Read<Vec<u8>> {
    here::make(text)
}

/// Begins to play a WAV and comes back at once. What played before ends.
///
/// # Errors
/// There is no loudspeaker, or this is no sound.
pub fn play(sound: Vec<u8>) -> Read<()> {
    here::play(sound)
}

/// Silence, now.
pub fn hush() {
    here::hush();
}

#[cfg(not(windows))]
mod here {
    use crate::{NotRead, Read};

    pub fn make(_: &str) -> Read<Vec<u8>> {
        Err(NotRead::OnlyWindows)
    }

    pub fn play(_: Vec<u8>) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }

    pub fn hush() {}
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::ptr::{null, null_mut};
    use std::sync::{Mutex, PoisonError};

    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    use windows::core::HSTRING;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    use crate::win::Com;
    use crate::{NotRead, Read};

    /// What plays now. Windows reads it from here while it plays.
    static SOUND: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    /// Windows' voice ends the program when it makes two sentences at once.
    static TURN: Mutex<()> = Mutex::new(());

    pub fn make(text: &str) -> Read<Vec<u8>> {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        // Some of them have only a number.
        let no = |e: windows::core::Error| NotRead::Refused(format!("{} {}", e.message(), e.code()).trim().to_owned());
        let _com = Com::here();
        let voice = SpeechSynthesizer::new().map_err(no)?;
        let spoken = voice.SynthesizeTextToStreamAsync(&HSTRING::from(text)).map_err(no)?;
        let spoken = spoken.join().map_err(no)?;
        let size = u32::try_from(spoken.Size().map_err(no)?).unwrap_or_default();
        let read = DataReader::CreateDataReader(&spoken.GetInputStreamAt(0).map_err(no)?).map_err(no)?;
        read.LoadAsync(size).map_err(no)?.join().map_err(no)?;
        let mut sound = vec![0; size as usize];
        read.ReadBytes(&mut sound).map_err(no)?;
        Ok(sound)
    }

    pub fn play(sound: Vec<u8>) -> Read<()> {
        let mut now = SOUND.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a null sound ends what plays; nothing reads the old one afterwards.
        unsafe { PlaySoundW(null(), null_mut(), 0) };
        *now = sound;
        if now.is_empty() {
            return Err(NotRead::Refused("there is no sound in it".into()));
        }
        // SAFETY: with SND_MEMORY the first argument is the WAV itself. It stays in
        // `SOUND`, untouched, until the call above or in `hush` has ended it.
        let begun = unsafe { PlaySoundW(now.as_ptr().cast(), null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
        if begun == 0 {
            return Err(NotRead::Refused(
                "Windows did not play it; is there a loudspeaker?".into(),
            ));
        }
        Ok(())
    }

    pub fn hush() {
        let _now = SOUND.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a null sound ends what plays.
        unsafe { PlaySoundW(null(), null_mut(), 0) };
    }
}
