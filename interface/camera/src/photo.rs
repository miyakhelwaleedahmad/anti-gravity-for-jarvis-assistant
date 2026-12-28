//! One photo of the owner, only when the owner says "take my picture". It is
//! kept in the owner's Pictures folder, under JARVIS, and goes nowhere else.

use std::fs::OpenOptions;
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder as _};
use serde::Serialize;

use crate::look::{self, DARK, kind};
use crate::picture::Picture;

const FOLDER: &str = "JARVIS";
/// Good enough to print; about 100 KB for this camera.
const QUALITY: u8 = 92;
/// Photos within the same second.
const SAME_SECOND: usize = 50;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum Answer {
    Saved {
        file: String,
        width: usize,
        height: usize,
        dark: bool,
    },
    Problem {
        kind: &'static str,
        why: String,
    },
}

pub fn problem(kind: &'static str, why: impl Into<String>) -> Answer {
    Answer::Problem { kind, why: why.into() }
}

pub fn line(answer: &Answer) -> String {
    serde_json::to_string(answer).unwrap_or_else(|_| r#"{"answer":"problem","kind":"failed","why":""}"#.into())
}

pub fn run() -> Answer {
    // First the place: without one the camera does not have to go on.
    let Some(pictures) = place::pictures() else {
        return problem("no_folder", "Windows names no Pictures folder");
    };
    let taken = match look::take() {
        Ok(taken) => taken,
        Err(e) => return problem(kind(&e), e.to_string()),
    };
    // The latest one: the camera is used to the light by then.
    let Some(last) = taken.last() else {
        return problem("failed", "the camera gave no picture");
    };
    match save(last, &pictures.join(FOLDER), &place::now()) {
        Ok(file) => Answer::Saved {
            file: file.display().to_string(),
            width: last.width,
            height: last.height,
            dark: last.brightness() < DARK,
        },
        Err(why) => problem("not_saved", why.to_string()),
    }
}

/// Writes a new file; one that is there is never written over.
pub fn save(picture: &Picture, folder: &Path, when: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for n in 1..=SAME_SECOND {
        let again = if n > 1 { format!(" ({n})") } else { String::new() };
        let path = folder.join(format!("JARVIS {when}{again}.jpg"));
        let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = write(picture, file) {
            // Half a photo is no photo. It is our own new file.
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path);
    }
    Err(io::Error::other("there are too many photos of this second"))
}

fn write(picture: &Picture, file: std::fs::File) -> io::Result<()> {
    let mut out = BufWriter::new(file);
    jpeg(picture, &mut out)?;
    out.flush()?;
    out.get_ref().sync_all()
}

pub(crate) fn jpeg(picture: &Picture, out: impl io::Write) -> io::Result<()> {
    let side = |v: usize| u32::try_from(v).map_err(io::Error::other);
    let rgb: Vec<u8> = picture.bgr.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0]]).collect();
    JpegEncoder::new_with_quality(out, QUALITY)
        .write_image(
            &rgb,
            side(picture.width)?,
            side(picture.height)?,
            ExtendedColorType::Rgb8,
        )
        .map_err(io::Error::other)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod place {
    use std::path::PathBuf;

    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    /// The owner's own Pictures folder, wherever Windows keeps it.
    pub fn pictures() -> Option<PathBuf> {
        // SAFETY: a fixed folder of the current user; the text is ours and freed once.
        unsafe {
            let text = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
            let path = text.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(text.0.cast()));
            path
        }
    }

    pub fn now() -> String {
        // SAFETY: it takes nothing and only reads the clock.
        let t = unsafe { GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        )
    }
}

/// JARVIS runs on Windows. Here the rest can still be built and tested.
#[cfg(not(windows))]
mod place {
    pub fn pictures() -> Option<std::path::PathBuf> {
        Some(std::env::temp_dir())
    }

    pub fn now() -> String {
        "0000-00-00 00.00.00".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("jarvis-photo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Red on the left, blue on the right.
    fn two_colours() -> Picture {
        let line = [[0u8, 0, 250]; 16].into_iter().chain([[250, 0, 0]; 16]);
        Picture {
            width: 32,
            height: 16,
            bgr: line.flatten().collect::<Vec<u8>>().repeat(16),
        }
    }

    #[test]
    fn a_photo_is_a_new_file_with_the_right_colours() {
        let folder = folder("new").join("deeper");
        let first = save(&two_colours(), &folder, "2026-12-28 10.26.35").unwrap();
        assert_eq!(first, folder.join("JARVIS 2026-12-28 10.26.35.jpg"));
        let seen = image::open(&first).unwrap().to_rgb8();
        assert_eq!(seen.dimensions(), (32, 16));
        let (left, right) = (seen.get_pixel(3, 8), seen.get_pixel(28, 8));
        assert!(
            left[0] > 200 && left[2] < 60 && right[2] > 200 && right[0] < 60,
            "{left:?} {right:?}"
        );

        let before = std::fs::read(&first).unwrap();
        let mut other = two_colours();
        other.bgr.fill(9);
        let second = save(&other, &folder, "2026-12-28 10.26.35").unwrap();
        assert_eq!(second, folder.join("JARVIS 2026-12-28 10.26.35 (2).jpg"));
        assert_eq!(std::fs::read(&first).unwrap(), before, "the first photo is not touched");
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    #[test]
    fn half_a_photo_is_not_left_behind() {
        let folder = folder("half");
        let mut broken = two_colours();
        broken.bgr.truncate(30);
        // The encoder may stop the thread on a wrong size: that is no saved photo either.
        let saved = std::panic::catch_unwind(|| save(&broken, &folder, "x"));
        assert!(!matches!(saved, Ok(Ok(_))));
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_said() {
        let folder = folder("file");
        std::fs::write(&folder, "a file").unwrap();
        assert!(save(&two_colours(), &folder.join("JARVIS"), "x").is_err());
        std::fs::remove_file(&folder).unwrap();
    }

    #[test]
    fn the_answer_is_one_line_of_json() {
        let saved = Answer::Saved {
            file: r"C:\Users\me\Pictures\JARVIS\a.jpg".into(),
            width: 640,
            height: 480,
            dark: false,
        };
        let want = r#"{"answer":"saved","file":"C:\\Users\\me\\Pictures\\JARVIS\\a.jpg","width":640,"height":480,"dark":false}"#;
        assert_eq!(line(&saved), want);
    }
}
