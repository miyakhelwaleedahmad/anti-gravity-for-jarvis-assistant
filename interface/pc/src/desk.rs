//! The open windows, asked of Windows at the moment they are needed
//! (`perception/windowsState.ts`, `perception/windowsProbe.ts`).

use crate::Read;

/// A window the owner can see, with its program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub process: u32,
    /// "notepad", without ".exe". Empty when Windows does not say.
    pub program: String,
    pub title: String,
    pub handle: u64,
}

impl Window {
    /// "0x1A2B"
    pub fn name(&self) -> String {
        name(self.handle)
    }
}

pub fn name(handle: u64) -> String {
    format!("0x{handle:X}")
}

/// "0x1A2B", or digits.
pub fn handle(name: &str) -> Option<u64> {
    let name = name.trim();
    let hex = name.strip_prefix("0x").or_else(|| name.strip_prefix("0X"));
    let digits = |text: &str, base: u32| text.chars().all(|sign| sign.is_digit(base));
    match hex {
        Some(hex) if digits(hex, 16) => u64::from_str_radix(hex, 16).ok(),
        None if digits(name, 10) => name.parse().ok(),
        _ => None,
    }
    .filter(|handle| *handle != 0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub exists: bool,
    pub visible: bool,
    pub in_front: bool,
    pub minimized: bool,
    pub maximized: bool,
}

/// Every window with a title that is shown, the one in front first.
///
/// # Errors
/// Windows did not say. That is not "no window is open".
pub fn windows() -> Read<Vec<Window>> {
    here::windows()
}

/// The window in front, also one without a title. `None`: there is none.
///
/// # Errors
/// Windows did not say.
pub fn in_front() -> Read<Option<Window>> {
    here::in_front()
}

/// How one window is now, and not how a list says it was.
///
/// # Errors
/// Only off Windows.
pub fn state(handle: u64) -> Read<State> {
    here::state(handle)
}

#[cfg(not(windows))]
mod here {
    use super::{State, Window};
    use crate::{NotRead, Read};

    pub fn windows() -> Read<Vec<Window>> {
        Err(NotRead::OnlyWindows)
    }

    pub fn in_front() -> Read<Option<Window>> {
        Err(NotRead::OnlyWindows)
    }

    pub fn state(_: u64) -> Read<State> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::collections::HashMap;

    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible, IsZoomed,
    };
    use windows_sys::core::BOOL;

    use super::{State, Window};
    use crate::Read;
    use crate::holders::programs;
    use crate::win::{done, text};

    /// More are not listed.
    const MOST: usize = 80;

    unsafe extern "system" fn keep(window: HWND, all: LPARAM) -> BOOL {
        // SAFETY: `windows` gives its own list, which lives until every window was told.
        unsafe { (*(all as *mut Vec<HWND>)).push(window) };
        1
    }

    /// A closed Store app can leave a window behind that nobody sees.
    fn is_shown(window: HWND) -> bool {
        let mut cloaked = 0_u32;
        // SAFETY: a window that is gone gives a refusal, and the place has four bytes.
        unsafe {
            let told = DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            IsWindowVisible(window) != 0 && !(told == 0 && cloaked != 0)
        }
    }

    fn look(window: HWND, programs: &HashMap<u32, String>) -> Window {
        let mut title = [0_u16; 512];
        let mut process = 0;
        // SAFETY: the title gets at most 512 signs, with the zero.
        unsafe {
            GetWindowTextW(window, title.as_mut_ptr(), 512);
            GetWindowThreadProcessId(window, &raw mut process);
        }
        Window {
            process,
            program: programs.get(&process).cloned().unwrap_or_default(),
            title: text(&title),
            handle: window as u64,
        }
    }

    pub fn windows() -> Read<Vec<Window>> {
        let mut all: Vec<HWND> = Vec::new();
        // SAFETY: `keep` is called only while this call runs.
        done(
            unsafe { EnumWindows(Some(keep), &raw mut all as LPARAM) },
            "EnumWindows",
        )?;
        let programs = programs()?;
        // SAFETY: it only asks. A window of a window is a part of that one.
        let own = |window: &HWND| is_shown(*window) && unsafe { GetWindow(*window, GW_OWNER) }.is_null();
        let shown = all.into_iter().filter(own).map(|window| look(window, &programs));
        Ok(shown
            .filter(|window| !window.title.is_empty() && window.process > 0)
            .take(MOST)
            .collect())
    }

    pub fn in_front() -> Read<Option<Window>> {
        // SAFETY: it only asks.
        let window = unsafe { GetForegroundWindow() };
        if window.is_null() {
            return Ok(None);
        }
        Ok(Some(look(window, &programs()?)))
    }

    pub fn state(handle: u64) -> Read<State> {
        let window = handle as HWND;
        // SAFETY: each only asks, also about a window that is gone.
        unsafe {
            let exists = IsWindow(window) != 0;
            Ok(State {
                exists,
                visible: exists && is_shown(window),
                in_front: exists && GetForegroundWindow() == window,
                minimized: exists && IsIconic(window) != 0,
                maximized: exists && IsZoomed(window) != 0,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_handle_is_read_as_it_is_written() {
        assert_eq!(super::handle("0x1A2b"), Some(0x1A2B));
        assert_eq!(super::handle(" 1311204 "), Some(1_311_204));
        assert_eq!(super::name(1_311_204), "0x1401E4");
        for not in ["", "0x", "0", "1A2B", "-5", "+5", "0x+5", "0x11112222333344445"] {
            assert_eq!(super::handle(not), None, "{not}");
        }
    }
}
