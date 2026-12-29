//! The mouse and the keyboard (`control/win_automate.ps1`). Windows gives them to
//! the window in front. A window of an administrator does not take them.

use crate::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

/// A key by its number in Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(pub u16);

const NAMED: [(&str, u16); 47] = [
    ("backspace", 0x08),
    ("tab", 0x09),
    ("enter", 0x0D),
    ("return", 0x0D),
    ("shift", 0x10),
    ("ctrl", 0x11),
    ("control", 0x11),
    ("alt", 0x12),
    ("pause", 0x13),
    ("capslock", 0x14),
    ("esc", 0x1B),
    ("escape", 0x1B),
    ("space", 0x20),
    ("spacebar", 0x20),
    ("pageup", 0x21),
    ("pgup", 0x21),
    ("pagedown", 0x22),
    ("pgdn", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("left", 0x25),
    ("arrowleft", 0x25),
    ("up", 0x26),
    ("arrowup", 0x26),
    ("right", 0x27),
    ("arrowright", 0x27),
    ("down", 0x28),
    ("arrowdown", 0x28),
    ("printscreen", 0x2C),
    ("insert", 0x2D),
    ("ins", 0x2D),
    ("delete", 0x2E),
    ("del", 0x2E),
    ("win", 0x5B),
    ("windows", 0x5B),
    ("menu", 0x5D),
    ("volumemute", 0xAD),
    ("volumedown", 0xAE),
    ("volumeup", 0xAF),
    ("nexttrack", 0xB0),
    ("previoustrack", 0xB1),
    ("playpause", 0xB3),
    ("plus", 0xBB),
    ("comma", 0xBC),
    ("minus", 0xBD),
    ("period", 0xBE),
    ("dot", 0xBE),
];

impl Key {
    /// "enter", "Page Up", "f5", "w". Other signs need the owner's keyboard: `sign`.
    pub fn named(name: &str) -> Option<Self> {
        let lower = name.trim().to_lowercase();
        let plain: String = lower.chars().filter(|sign| !" _-".contains(*sign)).collect();
        if let Some((_, key)) = NAMED.iter().find(|(known, _)| *known == plain) {
            return Some(Self(*key));
        }
        if let Some(n) = plain.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
            && (1..=24).contains(&n)
        {
            return Some(Self(0x6F + n));
        }
        match lower.as_bytes() {
            [sign] if sign.is_ascii_alphanumeric() => Some(Self(u16::from(sign.to_ascii_uppercase()))),
            _ => None,
        }
    }

    /// Whether it is held while another one is pressed.
    pub fn is_held(self) -> bool {
        matches!(self.0, 0x10..=0x12 | 0x5B)
    }
}

/// A sign as the owner's keyboard makes it: "?" is Shift and another key on most.
pub fn sign(sign: char) -> Option<Vec<Key>> {
    here::sign(sign)
}

/// # Errors
/// Windows did not take it, or there is no such place on a screen.
pub fn go(x: i32, y: i32) -> Read<()> {
    here::go(x, y)
}

/// Where the pointer is now.
///
/// # Errors
/// Windows did not take it.
pub fn click(button: Button) -> Read<()> {
    here::click(button)
}

/// # Errors
/// As with `go`.
pub fn drag(from: (i32, i32), to: (i32, i32)) -> Read<()> {
    here::drag(from, to)
}

/// 120 is one step of the wheel. Less than nothing is down.
///
/// # Errors
/// Windows did not take it.
pub fn wheel(by: i32) -> Read<()> {
    here::wheel(by)
}

/// The last one, while the others are held.
///
/// # Errors
/// Windows did not take it.
pub fn press(keys: &[Key]) -> Read<()> {
    here::press(keys)
}

/// Every sign as it is, whatever keyboard the owner has. A new line is Enter.
///
/// # Errors
/// Windows did not take it.
pub fn write(text: &str) -> Read<()> {
    here::write(text)
}

#[cfg(not(windows))]
mod here {
    use super::{Button, Key};
    use crate::{NotRead, Read};

    pub fn sign(_: char) -> Option<Vec<Key>> {
        None
    }
    pub fn go(_: i32, _: i32) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
    pub fn click(_: Button) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
    pub fn drag(_: (i32, i32), _: (i32, i32)) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
    pub fn wheel(_: i32) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
    pub fn press(_: &[Key]) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
    pub fn write(_: &str) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::thread::sleep;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VkKeyScanW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};

    use super::{Button, Key};
    use crate::win::{done, fault, in_true_pixels};
    use crate::{NotRead, Read};

    fn mouse(what: u32, by: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: what,
                    mouseData: by.cast_unsigned(),
                    ..Default::default()
                },
            },
        }
    }

    fn key(key: u16, sign: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: sign,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    }

    fn send(all: &[INPUT]) -> Read<()> {
        let (n, long) = (u32::try_from(all.len()), i32::try_from(size_of::<INPUT>()));
        // SAFETY: `all` has so many, each so long.
        let taken = unsafe { SendInput(n.unwrap_or(0), all.as_ptr(), long.unwrap_or(0)) };
        if taken as usize == all.len() {
            return Ok(());
        }
        let why = fault("SendInput");
        Err(NotRead::Refused(format!(
            "Windows did not take the input (a window of an administrator may be in front): {why}"
        )))
    }

    pub fn go(x: i32, y: i32) -> Read<()> {
        in_true_pixels(|| {
            let mut at = POINT::default();
            // SAFETY: both only take or give two numbers.
            unsafe {
                done(SetCursorPos(x, y), "SetCursorPos")?;
                done(GetCursorPos(&raw mut at), "GetCursorPos")?;
            }
            // Windows takes the nearest place on a screen: that is not the one that was meant.
            if (at.x - x).abs() > 1 || (at.y - y).abs() > 1 {
                return Err(NotRead::Refused(format!("There is no place {x}, {y} on a screen.")));
            }
            Ok(())
        })
    }

    pub fn click(button: Button) -> Read<()> {
        let (down, up) = match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        };
        send(&[mouse(down, 0)])?;
        sleep(Duration::from_millis(30));
        send(&[mouse(up, 0)])
    }

    pub fn drag(from: (i32, i32), to: (i32, i32)) -> Read<()> {
        go(from.0, from.1)?;
        sleep(Duration::from_millis(100));
        send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0)])?;
        sleep(Duration::from_millis(100));
        let on_the_way = |n: i32| (from.0 + (to.0 - from.0) * n / 10, from.1 + (to.1 - from.1) * n / 10);
        let moved = (1..=10).try_for_each(|n| {
            let (x, y) = on_the_way(n);
            sleep(Duration::from_millis(10));
            go(x, y)
        });
        sleep(Duration::from_millis(100));
        // Also when it went wrong: a button that stays down holds the owner's mouse.
        send(&[mouse(MOUSEEVENTF_LEFTUP, 0)])?;
        moved
    }

    pub fn wheel(by: i32) -> Read<()> {
        send(&[mouse(MOUSEEVENTF_WHEEL, by)])
    }

    /// Those that are not on the number block.
    fn extended(key: Key) -> u32 {
        if matches!(key.0, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0xAD..=0xB3) {
            KEYEVENTF_EXTENDEDKEY
        } else {
            0
        }
    }

    pub fn press(keys: &[Key]) -> Read<()> {
        let down: Vec<INPUT> = keys.iter().map(|one| key(one.0, 0, extended(*one))).collect();
        let up = keys.iter().rev();
        let up: Vec<INPUT> = up.map(|one| key(one.0, 0, extended(*one) | KEYEVENTF_KEYUP)).collect();
        let pressed = send(&down);
        sleep(Duration::from_millis(10));
        // As with the mouse: nothing stays down.
        send(&up).and(pressed)
    }

    pub fn write(text: &str) -> Read<()> {
        let text = text.replace("\r\n", "\n");
        let mut all = Vec::new();
        for sign in text.encode_utf16() {
            let (code, as_sign, how) = match sign {
                0x0A | 0x0D => (0x0D, 0, 0),
                0x09 => (0x09, 0, 0),
                sign => (0, sign, KEYEVENTF_UNICODE),
            };
            all.push(key(code, as_sign, how));
            all.push(key(code, as_sign, how | KEYEVENTF_KEYUP));
        }
        for some in all.chunks(40) {
            send(some)?;
            // A slow program loses signs that come faster than it reads.
            sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    pub fn sign(sign: char) -> Option<Vec<Key>> {
        let mut units = [0; 2];
        let [unit] = sign.encode_utf16(&mut units) else {
            return None;
        };
        // SAFETY: it only looks at the keyboard's table.
        let told = unsafe { VkKeyScanW(*unit) }.cast_unsigned();
        if told == u16::MAX {
            return None;
        }
        let held = [(0x100, 0x10), (0x200, 0x11), (0x400, 0x12)];
        let held = held.iter().filter(|(bit, _)| told & bit != 0).map(|(_, key)| Key(*key));
        Some(held.chain([Key(told & 0xFF)]).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::Key;

    #[test]
    fn a_key_is_known_by_its_name() {
        for (name, key) in [
            ("Enter", 0x0D),
            (" page up ", 0x21),
            ("PgDn", 0x22),
            ("w", 0x57),
            ("5", 0x35),
            ("F4", 0x73),
            ("f24", 0x87),
            ("print_screen", 0x2C),
        ] {
            assert_eq!(Key::named(name), Some(Key(key)), "{name}");
        }
        for not in ["", "f0", "f25", "?", "é", "enterr", "ww"] {
            assert_eq!(Key::named(not), None, "{not}");
        }
        assert!(Key::named("Control").unwrap().is_held() && !Key(0x0D).is_held());
    }
}
