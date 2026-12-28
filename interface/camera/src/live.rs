//! The live view, for the JARVIS window: pictures and the things in them, one
//! after the other, on standard output. It ends, and the camera goes off, as
//! soon as nobody listens any more: the window closes standard input when it
//! wants no more, and Windows closes it when the window is gone.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::capture::NoPicture;
use crate::look::steady;
use crate::picture::Picture;
use crate::things::Thing;

/// What a message holds; its length follows in four bytes, the lowest first.
pub const PICTURE: u8 = 1;
pub const THINGS: u8 = 2;
pub const PROBLEM: u8 = 3;

/// A camera that was forgotten goes off.
pub const LONGEST: Duration = Duration::from_secs(10 * 60);
/// Finding things works the processor hard: it rests between two pictures.
const REST: Duration = Duration::from_millis(80);
/// A thing is shown when it was in two of the last three pictures.
const LOOKS: usize = 3;

fn message(out: &mut impl Write, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
    let length: usize = parts.iter().map(|p| p.len()).sum();
    let length = u32::try_from(length).map_err(io::Error::other)?;
    out.write_all(&[kind])?;
    out.write_all(&length.to_le_bytes())?;
    for part in parts {
        out.write_all(part)?;
    }
    out.flush()
}

fn picture(out: &mut impl Write, p: &Picture) -> io::Result<()> {
    let side = |v: usize| u16::try_from(v).map(u16::to_le_bytes).map_err(io::Error::other);
    message(out, PICTURE, &[&side(p.width)?, &side(p.height)?, &p.bgr])
}

fn things(out: &mut impl Write, things: &[Thing]) -> io::Result<()> {
    message(out, THINGS, &[&serde_json::to_vec(things)?])
}

pub fn problem(out: &mut impl Write, why: &str) -> io::Result<()> {
    message(out, PROBLEM, &[why.as_bytes()])
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Sends pictures from `next` until `stop`, and beside them what `find` sees.
/// A slow `find` never holds up the pictures: it always gets the newest one.
pub fn send<W: Write + Send>(
    out: &Mutex<W>,
    stop: &AtomicBool,
    longest: Duration,
    mut next: impl FnMut() -> Result<Picture, NoPicture>,
    mut find: impl FnMut(&Picture) -> Result<Vec<Thing>, String> + Send,
) {
    let newest: Mutex<Option<Picture>> = Mutex::new(None);
    let came = Condvar::new();
    let said = |why: &str| drop(problem(&mut *hold(out), why));
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut looks: Vec<Vec<Thing>> = Vec::new();
            loop {
                let mut place = hold(&newest);
                let picture = loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    match place.take() {
                        Some(p) => break p,
                        None => place = came.wait(place).unwrap_or_else(std::sync::PoisonError::into_inner),
                    }
                };
                drop(place);
                match find(&picture) {
                    Ok(found) => {
                        looks.push(found);
                        if looks.len() > LOOKS {
                            looks.remove(0);
                        }
                    }
                    // The pictures go on; only the names are missing, and that is said.
                    Err(why) => return said(&format!("I cannot name what I see: {why}")),
                }
                if things(&mut *hold(out), &steady(&looks)).is_err() {
                    stop.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(REST);
            }
        });
        let on = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            if on.elapsed() >= longest {
                said("The camera was on for ten minutes, so I turned it off.");
                break;
            }
            match next() {
                Ok(p) => {
                    if picture(&mut *hold(out), &p).is_err() {
                        break; // nobody listens
                    }
                    *hold(&newest) = Some(p);
                    came.notify_one();
                }
                Err(why) => {
                    said(&why.to_string());
                    break;
                }
            }
        }
        // Under the lock, so that the finder cannot miss it between looking and waiting.
        let _place = hold(&newest);
        stop.store(true, Ordering::Relaxed);
        came.notify_one();
    });
}

/// Waits until the window closes our standard input, then asks for the end.
/// A camera that hangs then does not keep this program, and itself, going.
pub fn end_with(mut input: impl Read, stop: &AtomicBool) {
    let mut byte = [0];
    while matches!(input.read(&mut byte), Ok(n) if n > 0) {}
    stop.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cup() -> Thing {
        Thing {
            name: "cup",
            sure: 0.8,
            left: 0.1,
            top: 0.2,
            right: 0.3,
            bottom: 0.4,
        }
    }

    fn small() -> Picture {
        Picture {
            width: 2,
            height: 1,
            bgr: vec![1, 2, 3, 4, 5, 6],
        }
    }

    /// The messages in `bytes`: kind and contents.
    fn read(mut bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
        let mut all = Vec::new();
        while let [kind, a, b, c, d, rest @ ..] = bytes {
            let length = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            all.push((*kind, rest[..length].to_vec()));
            bytes = &rest[length..];
        }
        assert!(bytes.is_empty());
        all
    }

    #[test]
    fn pictures_come_with_the_things_in_them_until_the_camera_stops() {
        let out = Mutex::new(Vec::new());
        let mut left = 40;
        send(
            &out,
            &AtomicBool::new(false),
            LONGEST,
            || {
                left -= 1;
                std::thread::sleep(Duration::from_millis(10));
                if left == 0 { Err(NoPicture::InUse) } else { Ok(small()) }
            },
            |p| {
                assert_eq!(p, &small());
                Ok(vec![cup()])
            },
        );
        let all = read(&out.into_inner().unwrap());
        let of = |kind| {
            all.iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, m)| m)
                .collect::<Vec<_>>()
        };
        assert_eq!(of(PICTURE).len(), 39);
        assert_eq!(of(PICTURE)[0], &[2, 0, 1, 0, 1, 2, 3, 4, 5, 6]);
        assert!(String::from_utf8_lossy(of(THINGS)[0]).starts_with(r#"[{"name":"cup","sure":0.8"#));
        assert!(String::from_utf8_lossy(of(PROBLEM)[0]).contains("Another program"));
    }

    #[test]
    fn a_slow_look_does_not_hold_up_the_pictures() {
        let out = Mutex::new(Vec::new());
        let (stop, seen) = (AtomicBool::new(false), Mutex::new(0));
        let mut sent = 0;
        send(
            &out,
            &stop,
            LONGEST,
            || {
                sent += 1;
                std::thread::sleep(Duration::from_millis(2));
                stop.store(sent == 60, Ordering::Relaxed);
                Ok(small())
            },
            |_| {
                *hold(&seen) += 1;
                std::thread::sleep(Duration::from_millis(50));
                Ok(Vec::new())
            },
        );
        assert_eq!(sent, 60);
        assert!(*hold(&seen) < 10);
    }

    #[test]
    fn it_ends_when_nobody_listens_when_told_to_and_after_ten_minutes() {
        struct Gone;
        impl Write for Gone {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let see = |_: &Picture| Ok(Vec::new());
        let mut taken = 0;
        let next = || {
            taken += 1;
            Ok(small())
        };
        send(&Mutex::new(Gone), &AtomicBool::new(false), LONGEST, next, see);
        assert_eq!(taken, 1);

        let stop = AtomicBool::new(false);
        end_with(&b"anything"[..], &stop);
        assert!(stop.load(Ordering::Relaxed));

        let out = Mutex::new(Vec::new());
        send(&out, &AtomicBool::new(false), Duration::ZERO, || Ok(small()), see);
        let all = read(&out.into_inner().unwrap());
        assert_eq!(all.len(), 1);
        assert!(String::from_utf8_lossy(&all[0].1).contains("ten minutes"));
    }

    #[test]
    fn a_model_that_fails_is_said_and_the_pictures_go_on() {
        let out = Mutex::new(Vec::new());
        let mut left = 30;
        let next = || {
            left -= 1;
            std::thread::sleep(Duration::from_millis(3));
            if left == 0 {
                Err(NoPicture::NoCamera)
            } else {
                Ok(small())
            }
        };
        send(&out, &AtomicBool::new(false), LONGEST, next, |_| Err("no".into()));
        let all = read(&out.into_inner().unwrap());
        assert_eq!(all.iter().filter(|(k, _)| *k == PICTURE).count(), 29);
        assert_eq!(all.iter().filter(|(k, _)| *k == PROBLEM).count(), 2);
    }
}
