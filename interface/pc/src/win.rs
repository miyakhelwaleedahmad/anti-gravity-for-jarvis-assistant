//! What every call to Windows needs: its texts, its handles, its registry.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::ptr::null_mut;

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Registry::{
    HKEY, KEY_READ, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_QWORD, REG_SZ, RRF_NOEXPAND, RRF_RT_ANY, RegCloseKey,
    RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};

use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Up to the first zero.
pub fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|sign| *sign == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// A text that ends with a zero.
///
/// # Safety
/// `at` is null or points at such a text.
pub unsafe fn text_at(at: *const u16) -> String {
    if at.is_null() {
        return String::new();
    }
    let mut signs = Vec::new();
    // SAFETY: the caller says that a zero comes.
    unsafe {
        while *at.add(signs.len()) != 0 {
            signs.push(*at.add(signs.len()));
        }
    }
    String::from_utf16_lossy(&signs)
}

/// What Windows said to the last call, when it did not do it.
pub fn fault(call: &str) -> io::Error {
    let why = io::Error::last_os_error();
    io::Error::new(why.kind(), format!("{call} failed: {why}"))
}

/// `Err` when a call gave 0.
pub fn done(result: i32, call: &str) -> io::Result<()> {
    if result == 0 { Err(fault(call)) } else { Ok(()) }
}

/// Closed when it is dropped.
#[derive(Debug)]
pub struct Handle(HANDLE);

// SAFETY: a handle is a number of the whole process, not of one thread.
unsafe impl Send for Handle {}
// SAFETY: the same; Windows itself orders the calls.
unsafe impl Sync for Handle {}

impl Handle {
    pub fn of(handle: HANDLE, call: &str) -> io::Result<Self> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            Err(fault(call))
        } else {
            Ok(Self(handle))
        }
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it is open, and nobody uses it after this.
        unsafe { CloseHandle(self.0) };
    }
}

/// While it is there, this thread can use Windows' objects.
pub struct Com(bool);

impl Com {
    pub fn here() -> Self {
        // SAFETY: each good call is answered by one in `drop`, on the same thread.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: as in `here`.
            unsafe { CoUninitialize() };
        }
    }
}

/// Places and sizes as the screen has them, and not as an old program would see them.
pub fn in_true_pixels<T>(work: impl FnOnce() -> T) -> T {
    // SAFETY: it changes only how this thread sees sizes, and changes it back.
    let before = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let done = work();
    if !before.is_null() {
        // SAFETY: as before.
        unsafe { SetThreadDpiAwarenessContext(before) };
    }
    done
}

// ── The registry ─────────────────────────────────────────────────────────────

fn value(root: HKEY, path: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    let (path, name) = (wide(path), wide(name));
    let flags = RRF_RT_ANY | RRF_NOEXPAND;
    let (mut kind, mut size) = (0, 0);
    // SAFETY: both texts end with a zero, and without a place only the size is told.
    let first = unsafe {
        RegGetValueW(
            root,
            path.as_ptr(),
            name.as_ptr(),
            flags,
            &raw mut kind,
            null_mut(),
            &raw mut size,
        )
    };
    if first != ERROR_SUCCESS {
        return None;
    }
    let mut bytes = vec![0_u8; size as usize];
    let place = bytes.as_mut_ptr().cast::<c_void>();
    // SAFETY: `place` has `size` bytes.
    let second = unsafe {
        RegGetValueW(
            root,
            path.as_ptr(),
            name.as_ptr(),
            flags,
            &raw mut kind,
            place,
            &raw mut size,
        )
    };
    bytes.truncate(size as usize);
    (second == ERROR_SUCCESS).then_some((kind, bytes))
}

pub fn text_of(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (kind, bytes) = value(root, path, name)?;
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return None;
    }
    let signs: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|two| u16::from_le_bytes([two[0], two[1]]))
        .collect();
    Some(text(&signs))
}

pub fn number_of(root: HKEY, path: &str, name: &str) -> Option<u64> {
    let (kind, bytes) = value(root, path, name)?;
    if ![REG_DWORD, REG_QWORD, REG_BINARY].contains(&kind) || bytes.len() > 8 {
        return None;
    }
    let mut eight = [0; 8];
    eight[..bytes.len()].copy_from_slice(&bytes);
    Some(u64::from_le_bytes(eight))
}

/// The names of the keys in a key.
pub fn keys_in(root: HKEY, path: &str) -> Vec<String> {
    let path = wide(path);
    let mut key = null_mut();
    let mut names = Vec::new();
    // SAFETY: the key is closed below, and each name gets a place as long as Windows lets one be.
    unsafe {
        if RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &raw mut key) != ERROR_SUCCESS {
            return names;
        }
        for at in 0.. {
            let mut name = [0_u16; 256];
            let mut long = 256;
            let none = null_mut();
            if RegEnumKeyExW(
                key,
                at,
                name.as_mut_ptr(),
                &raw mut long,
                none,
                none.cast(),
                none,
                none.cast(),
            ) != ERROR_SUCCESS
            {
                break;
            }
            names.push(text(&name));
        }
        RegCloseKey(key);
    }
    names
}
