//! Asking Windows. Five questions, each answered at once by Windows itself;
//! nothing is installed, hooked or recorded.

#![allow(unsafe_code)]

use std::path::Path;
use std::time::Duration;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_APP, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::eyes::Look;

pub fn look() -> Look {
    let program = in_front();
    let mut state = 0;
    // SAFETY: `state` is a valid place for the answer.
    let known = unsafe { SHQueryUserNotificationState(&raw mut state) } >= 0;
    // Windows 10 shows its lock screen as a program of this name.
    let lock_screen = program.as_deref().is_some_and(|p| p.eq_ignore_ascii_case("LockApp"));
    Look {
        locked: lock_screen || (known && state == QUNS_NOT_PRESENT),
        full_screen: known
            && [
                QUNS_BUSY,
                QUNS_RUNNING_D3D_FULL_SCREEN,
                QUNS_PRESENTATION_MODE,
                QUNS_APP,
            ]
            .contains(&state),
        program,
        idle: idle(),
    }
}

/// The file name of the program whose window is in front.
fn in_front() -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: each call gets a valid place for its answer, `length` is the size
    // of `path`, and the handle is closed once.
    let found = unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, &raw mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &raw mut length);
        CloseHandle(process);
        found != 0
    };
    let path = String::from_utf16_lossy(path.get(..length as usize)?);
    let name = Path::new(&path).file_stem()?.to_string_lossy().into_owned();
    found.then_some(name)
}

/// Since the last key or mouse movement; zero when Windows does not say.
fn idle() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` is valid and holds its own size.
    let (known, now) = unsafe { (GetLastInputInfo(&raw mut last) != 0, GetTickCount()) };
    if !known {
        return Duration::ZERO;
    }
    // Both start again from zero after 49 days.
    Duration::from_millis(u64::from(now.wrapping_sub(last.dwTime)))
}
