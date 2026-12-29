//! The text on the clipboard (`control/desktop.ps1`).

use crate::Read;

/// `None`: there is no text on it.
///
/// # Errors
/// Another program holds it, or Windows did not give it.
pub fn read() -> Read<Option<String>> {
    here::read()
}

/// # Errors
/// As with `read`.
pub fn write(text: &str) -> Read<()> {
    here::write(text)
}

#[cfg(not(windows))]
mod here {
    use crate::{NotRead, Read};

    pub fn read() -> Read<Option<String>> {
        Err(NotRead::OnlyWindows)
    }
    pub fn write(_: &str) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::ptr::null_mut;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    use crate::Read;
    use crate::win::{done, fault, text, wide};

    const TEXT: u32 = CF_UNICODETEXT as u32;

    /// While it is held, no other program can use the clipboard.
    struct Held;

    impl Held {
        fn new() -> Read<Self> {
            for _ in 0..10 {
                // SAFETY: it is closed with `Held`.
                if unsafe { OpenClipboard(null_mut()) } != 0 {
                    return Ok(Self);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(fault("OpenClipboard").into())
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: this one opened it.
            unsafe { CloseClipboard() };
        }
    }

    pub fn read() -> Read<Option<String>> {
        // SAFETY: the text is read while the clipboard is held, and only as long as Windows says it is.
        unsafe {
            if IsClipboardFormatAvailable(TEXT) == 0 {
                return Ok(None);
            }
            let _held = Held::new()?;
            let data = GetClipboardData(TEXT);
            if data.is_null() {
                return Err(fault("GetClipboardData").into());
            }
            let at = GlobalLock(data).cast::<u16>();
            if at.is_null() {
                return Err(fault("GlobalLock").into());
            }
            let said = text(std::slice::from_raw_parts(at, GlobalSize(data) / 2));
            GlobalUnlock(data);
            Ok(Some(said))
        }
    }

    pub fn write(new: &str) -> Read<()> {
        let signs = wide(new);
        // SAFETY: the place has room for all signs with their zero. Windows owns it once it was
        // taken, and until then it is freed here.
        unsafe {
            let place = GlobalAlloc(GMEM_MOVEABLE, signs.len() * 2);
            if place.is_null() {
                return Err(fault("GlobalAlloc").into());
            }
            let at = GlobalLock(place).cast::<u16>();
            if at.is_null() {
                let why = fault("GlobalLock");
                GlobalFree(place);
                return Err(why.into());
            }
            at.copy_from_nonoverlapping(signs.as_ptr(), signs.len());
            GlobalUnlock(place);
            let put = (|| {
                let _held = Held::new()?;
                done(EmptyClipboard(), "EmptyClipboard")?;
                if SetClipboardData(TEXT, place).is_null() {
                    return Err(fault("SetClipboardData").into());
                }
                Ok(())
            })();
            if put.is_err() {
                GlobalFree(place);
            }
            put
        }
    }
}
