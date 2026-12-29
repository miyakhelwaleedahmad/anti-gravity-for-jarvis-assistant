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

/// What is done with a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// To the front, and back on the screen when it was minimised.
    Focus,
    /// It is asked to close, as with its own cross. It may ask whether to save.
    Close,
    Minimize,
    Maximize,
    /// To another place, as large as it is.
    Move {
        x: i32,
        y: i32,
    },
    /// Larger or smaller, where it is.
    Size {
        width: i32,
        height: i32,
    },
}

/// Does it, and does not look afterwards whether it worked.
///
/// # Errors
/// The window is gone, or Windows did not take it.
pub fn act(handle: u64, act: Act) -> Read<()> {
    here::act(handle, act)
}

#[cfg(not(windows))]
mod here {
    use super::{Act, State, Window};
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

    pub fn act(_: u64, _: Act) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::collections::HashMap;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible, IsZoomed, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync, WM_CLOSE,
    };
    use windows_sys::core::BOOL;

    use super::{Act, State, Window};
    use crate::holders::programs;
    use crate::win::{done, in_true_pixels, text};
    use crate::{NotRead, Read};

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

    /// `to` is the place or the size; `keeps` says which one stays.
    fn place(window: HWND, to: (i32, i32), keeps: u32) -> std::io::Result<()> {
        // SAFETY: each only tells a window something.
        unsafe {
            // One that fills the screen has no place of its own.
            if IsIconic(window) != 0 || IsZoomed(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            let how = keeps | SWP_NOZORDER | SWP_NOACTIVATE;
            let placed = in_true_pixels(|| SetWindowPos(window, null_mut(), to.0, to.1, to.0, to.1, how));
            done(placed, "SetWindowPos")
        }
    }

    pub fn act(handle: u64, act: Act) -> Read<()> {
        let window = handle as HWND;
        // SAFETY: each only tells a window something, and a number that is none is refused.
        unsafe {
            if IsWindow(window) == 0 {
                return Err(NotRead::Refused("The window is gone.".into()));
            }
            match act {
                Act::Focus => {
                    if IsIconic(window) != 0 {
                        ShowWindowAsync(window, SW_RESTORE);
                    }
                    // Windows lets only the program that had the last input bring something to the
                    // front. This is an input that moves nothing.
                    let nothing = INPUT {
                        r#type: INPUT_MOUSE,
                        ..Default::default()
                    };
                    SendInput(1, &raw const nothing, i32::try_from(size_of::<INPUT>()).unwrap_or(0));
                    SetForegroundWindow(window);
                }
                Act::Close => done(PostMessageW(window, WM_CLOSE, 0, 0), "The close message")?,
                Act::Minimize => {
                    ShowWindowAsync(window, SW_MINIMIZE);
                }
                Act::Maximize => {
                    ShowWindowAsync(window, SW_MAXIMIZE);
                }
                Act::Move { x, y } => place(window, (x, y), SWP_NOSIZE)?,
                Act::Size { width, height } => place(window, (width, height), SWP_NOMOVE)?,
            }
        }
        Ok(())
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
