//! The owner's face: learning it, knowing it again, and forgetting it (camera
//! step 5.5). Only the owner's face is ever kept, only after the owner's yes,
//! and only as numbers: no picture. The file lies in the owner's own Windows
//! folder, locked with their Windows account, and goes nowhere.
//!
//! A photo of the owner looks like the owner. So a known face is said and
//! shown, and it never opens, allows or answers anything.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::capture::{Camera, NoPicture};
use crate::face::{Face, Faces, Look};
use crate::look::{self, DARK};
use crate::picture::Picture;
use crate::things::{Thing, shared};

/// From here on it is the owner. Stricter than the makers' own limit of 0.363:
/// calling somebody else the owner is worse than not being sure.
const YOU: f32 = 0.45;
/// Below this it is somebody else; between the two nobody can say.
const MAYBE: f32 = 0.3;
/// While learning, the makers' limit: the faces of one sitting must be one person.
const ONE_PERSON: f32 = 0.363;
/// So many of the kept faces that are nearest decide, not one lucky one.
const NEAREST: usize = 3;

/// Faces kept, and how few are enough.
const WANTED: usize = 12;
const ENOUGH: usize = 6;
/// Between two of them, so that the head has time to turn.
const GAP: Duration = Duration::from_millis(700);
const LONGEST: Duration = Duration::from_secs(16);
/// A smaller face, in points, says too little about a person.
const TOO_SMALL: f32 = 60.0;
/// Faces looked at in one picture: each one takes time.
const MOST_FACES: usize = 3;

/// The name the owner has in the live view.
pub const OWNER: &str = "you";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum Answer {
    Learned {
        faces: usize,
        /// A face that was known before has been replaced.
        again: bool,
    },
    Forgotten {
        /// Whether there was one.
        had: bool,
    },
    Who {
        dark: bool,
        /// How many faces there are.
        faces: usize,
        owner: Match,
        /// How alike, from 0 to 1, to find the right limit on the owner's PC.
        like: f32,
    },
    Problem {
        kind: &'static str,
        why: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    Yes,
    Unsure,
    No,
}

fn judge(like: f32) -> Match {
    match like {
        l if l >= YOU => Match::Yes,
        l if l >= MAYBE => Match::Unsure,
        _ => Match::No,
    }
}

pub fn problem(kind: &'static str, why: impl Into<String>) -> Answer {
    Answer::Problem { kind, why: why.into() }
}

pub fn line(answer: &Answer) -> String {
    serde_json::to_string(answer).unwrap_or_else(|_| r#"{"answer":"problem","kind":"failed","why":""}"#.into())
}

fn no_picture(e: &NoPicture) -> Answer {
    problem(look::kind(e), e.to_string())
}

/// What the owner looks like, from several sides.
#[derive(Clone, Debug, PartialEq)]
pub struct Owner {
    looks: Vec<Look>,
}

const MARK: &[u8] = b"JARVIS face 1\n";

impl Owner {
    /// How alike this face is to the owner's.
    pub fn like(&self, face: &Look) -> f32 {
        let mut all: Vec<f32> = self.looks.iter().map(|l| l.alike(face)).collect();
        all.sort_by(|a, b| b.total_cmp(a));
        all.truncate(NEAREST);
        all.iter().sum::<f32>() / all.len().max(1) as f32
    }

    /// Of the faces of one sitting, those of one person: the one most others
    /// are like, and these others. `None` when too few remain.
    pub fn of(faces: &[Look]) -> Option<Self> {
        let same = |a: &Look| faces.iter().filter(|b| a.alike(b) >= ONE_PERSON).cloned().collect();
        let looks: Vec<Look> = faces.iter().map(same).max_by_key(Vec::len)?;
        (looks.len() >= ENOUGH).then_some(Self { looks })
    }

    fn bytes(&self) -> Vec<u8> {
        let numbers = self.looks.iter().flat_map(|l| l.0).flat_map(f32::to_le_bytes);
        MARK.iter().copied().chain(numbers).collect()
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let numbers = bytes.strip_prefix(MARK)?;
        let (faces, rest) = numbers.as_chunks::<{ Look::SIZE * 4 }>();
        if faces.is_empty() || !rest.is_empty() {
            return None;
        }
        let looks = faces
            .iter()
            .map(|face| {
                let (numbers, _) = face.as_chunks::<4>();
                Look::new(&numbers.iter().map(|n| f32::from_le_bytes(*n)).collect::<Vec<_>>())
            })
            .collect::<Option<_>>()?;
        Some(Self { looks })
    }

    /// Writes the file whole or not at all: a face known before stays until the new one is there.
    fn keep(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        let written = place::lock(&self.bytes())
            .and_then(|locked| std::fs::write(&new, locked))
            .and_then(|()| std::fs::rename(&new, file));
        if written.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        written
    }

    /// The kept face; `Err` when there is a file but it is not readable here.
    fn load(file: &Path) -> io::Result<Option<Self>> {
        let locked = match std::fs::read(file) {
            Ok(locked) => locked,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        Self::read(&place::unlock(&locked)?)
            .map(Some)
            .ok_or_else(|| io::Error::other("it is damaged"))
    }

    /// The face kept on this PC, if there is one that can be read.
    pub fn known() -> Option<Self> {
        Self::load(&place::file()?).ok().flatten()
    }
}

/// Why a picture is no good for learning. The last one is what is said when it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Useless {
    Dark,
    Nobody,
    Several,
    TooFar,
}

impl Useless {
    fn said(self) -> Answer {
        match self {
            Self::Dark => problem("dark", "the picture is nearly black"),
            Self::Nobody => problem("no_face", "no face was seen clearly"),
            Self::Several => problem("two_faces", "more than one face was there"),
            Self::TooFar => problem("too_far", "the face was too small"),
        }
    }
}

/// The one face to learn in this picture.
pub fn only_face(dark: bool, faces: &[Face]) -> Result<&Face, Useless> {
    match faces {
        _ if dark => Err(Useless::Dark),
        [] => Err(Useless::Nobody),
        [face] if face.width() < TOO_SMALL => Err(Useless::TooFar),
        [face] => Ok(face),
        _ => Err(Useless::Several),
    }
}

/// Takes pictures until there are enough different ones of one face.
/// `see` gives the face in a picture, or why there is none to learn.
pub fn collect(
    mut next: impl FnMut() -> Result<Picture, NoPicture>,
    mut see: impl FnMut(&Picture) -> Result<Result<Look, Useless>, String>,
    gap: Duration,
    longest: Duration,
) -> Result<Owner, Answer> {
    let (on, mut kept) = (Instant::now(), Vec::new());
    let mut last: Option<Instant> = None;
    let mut useless = [0_usize; 4];
    while kept.len() < WANTED && on.elapsed() < longest {
        let picture = next().map_err(|e| no_picture(&e))?;
        if last.is_some_and(|l| l.elapsed() < gap) {
            continue;
        }
        match see(&picture).map_err(|why| problem("failed", why))? {
            Ok(look) => {
                kept.push(look);
                last = Some(Instant::now());
            }
            Err(why) => useless[why as usize] += 1,
        }
    }
    if let Some(owner) = Owner::of(&kept) {
        return Ok(owner);
    }
    // Enough faces, but not of one person.
    if kept.len() >= ENOUGH {
        return Err(problem("not_one_person", "the faces were not alike"));
    }
    let all = [Useless::Dark, Useless::Nobody, Useless::Several, Useless::TooFar];
    let most = all.into_iter().max_by_key(|u| useless[*u as usize]);
    Err(most.unwrap_or(Useless::Nobody).said())
}

/// Learns the face in front of the camera. The camera is on for about ten
/// seconds, and off before anything is written.
pub fn learn() -> Answer {
    let Some(file) = place::file() else {
        return problem("no_folder", "Windows names no folder for it");
    };
    let faces = match Faces::new() {
        Ok(faces) => faces,
        Err(e) => return problem("failed", e.to_string()),
    };
    let learned = {
        let mut camera = match Camera::open(0) {
            Ok(camera) => camera,
            Err(e) => return no_picture(&e),
        };
        let see = |p: &Picture| {
            let found = faces.find(p).map_err(|e| e.to_string())?;
            let face = match only_face(p.brightness() < DARK, &found) {
                Ok(face) => face,
                Err(why) => return Ok(Err(why)),
            };
            let look = faces.look(p, face).map_err(|e| e.to_string())?;
            Ok(look.ok_or(Useless::Nobody))
        };
        collect(|| camera.picture(), see, GAP, LONGEST)
    };
    let owner = match learned {
        Ok(owner) => owner,
        Err(why) => return why,
    };
    let again = file.exists();
    match owner.keep(&file) {
        Ok(()) => Answer::Learned {
            faces: owner.looks.len(),
            again,
        },
        Err(e) => problem("not_saved", e.to_string()),
    }
}

/// Deletes the kept face. The camera stays off.
pub fn forget() -> Answer {
    match place::file() {
        Some(file) => forget_in(&file),
        None => Answer::Forgotten { had: false },
    }
}

fn forget_in(file: &Path) -> Answer {
    let had = file.exists();
    let _ = std::fs::remove_file(file.with_extension("new"));
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => problem("not_deleted", e.to_string()),
        _ => Answer::Forgotten { had },
    }
}

/// Who is in front of the camera: the owner, or not. Nobody else is ever named.
pub fn who() -> Answer {
    let owner = match place::file().map(|file| Owner::load(&file)) {
        None | Some(Ok(None)) => return problem("not_learned", "no face is kept"),
        Some(Ok(Some(owner))) => owner,
        Some(Err(e)) => return problem("unreadable", e.to_string()),
    };
    // The models get ready while the camera does.
    let faces = std::thread::spawn(Faces::new);
    let pictures = match look::take() {
        Ok(pictures) => pictures,
        Err(e) => return no_picture(&e),
    };
    let seen = faces
        .join()
        .map_err(|_| "the models did not start".to_owned())
        .and_then(|f| f.map_err(|e| e.to_string()))
        .and_then(|f| {
            let likes = pictures
                .iter()
                .map(|p| Ok(likes(&f, &owner, p)?.into_iter().map(|(_, l)| l).collect()));
            likes.collect::<Result<Vec<Vec<f32>>, String>>()
        });
    match seen {
        Ok(seen) => {
            let (faces, like) = together(&seen);
            Answer::Who {
                dark: pictures.iter().all(|p| p.brightness() < DARK),
                faces,
                owner: judge(like),
                like,
            }
        }
        Err(why) => problem("failed", why),
    }
}

/// The largest faces in the picture, and how alike each is to the owner's.
fn likes(faces: &Faces, owner: &Owner, p: &Picture) -> Result<Vec<(Face, f32)>, String> {
    let mut found = faces.find(p).map_err(|e| e.to_string())?;
    found.truncate(MOST_FACES);
    let mut all = Vec::new();
    for face in found {
        let look = faces.look(p, &face).map_err(|e| e.to_string())?;
        let like = look.map_or(0.0, |l| owner.like(&l).max(0.0));
        all.push((face, like));
    }
    Ok(all)
}

/// Several pictures of one moment: the middle one decides how many faces there
/// are and how alike the best of them is, so one odd picture does not.
fn together(seen: &[Vec<f32>]) -> (usize, f32) {
    let mut counts: Vec<usize> = seen.iter().map(Vec::len).collect();
    counts.sort_unstable();
    let faces = counts.get(counts.len() / 2).copied().unwrap_or(0);
    if faces == 0 {
        return (0, 0.0);
    }
    let mut best: Vec<f32> = seen
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| l.iter().copied().fold(0.0, f32::max))
        .collect();
    best.sort_by(f32::total_cmp);
    (faces, best.get((best.len() - 1) / 2).copied().unwrap_or(0.0))
}

/// Who a face in the live view is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    /// The owner, with the middle of the face in parts of the picture.
    You(f32, f32),
    /// Only other people.
    Others,
    /// No face to be seen, or not clear enough.
    CannotSay,
}

/// Looks for the owner in one picture of the live view. A face that was
/// forgotten meanwhile is known no more.
pub fn spot(faces: &Faces, owner: &Owner, p: &Picture) -> Result<Seen, String> {
    if !place::file().is_some_and(|f| f.exists()) {
        return Ok(Seen::Others);
    }
    let seen = likes(faces, owner, p)?;
    let best = seen.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    Ok(match best.map(|(face, like)| (face, judge(*like))) {
        Some((face, Match::Yes)) => {
            let (x, y) = face.middle();
            Seen::You(x / p.width as f32, y / p.height as f32)
        }
        Some((_, Match::No)) => Seen::Others,
        _ => Seen::CannotSay,
    })
}

/// Follows the owner in the live view. Comparing faces takes longer than
/// finding things, so it is done now and then; between two times the owner is
/// the person who stayed in the same place.
#[derive(Debug, Default)]
pub struct Following {
    looked: Option<Instant>,
    owner: Option<(Thing, Instant)>,
}

impl Following {
    const AGAIN: Duration = Duration::from_secs(2);
    /// So long without seeing the face, somebody else may sit there.
    const BELIEVED: Duration = Duration::from_secs(12);

    /// Calls the owner "you" among `things`. `spot` is asked only when it is time.
    pub fn name(
        &mut self,
        things: &mut [Thing],
        now: Instant,
        spot: impl FnOnce() -> Result<Seen, String>,
    ) -> Result<(), String> {
        let person = |t: &&mut Thing| t.name == "person";
        let due = self.looked.is_none_or(|l| now.duration_since(l) >= Self::AGAIN);
        if due && things.iter_mut().any(|t| person(&t)) {
            self.looked = Some(now);
            match spot()? {
                Seen::You(x, y) => {
                    let around = |t: &&mut Thing| t.left <= x && x <= t.right && t.top <= y && y <= t.bottom;
                    let size = |t: &Thing| (t.right - t.left) * (t.bottom - t.top);
                    self.owner = things
                        .iter_mut()
                        .filter(|t| person(t) && around(t))
                        .min_by(|a, b| size(a).total_cmp(&size(b)))
                        .map(|t| (t.clone(), now));
                }
                Seen::Others => self.owner = None,
                Seen::CannotSay => {}
            }
        }
        let Some((place, since)) = &mut self.owner else {
            return Ok(());
        };
        let there = things
            .iter_mut()
            .filter(|t| person(t) && shared(t, place) > 0.3)
            .max_by(|a, b| shared(a, place).total_cmp(&shared(b, place)));
        match there {
            Some(t) if now.duration_since(*since) < Self::BELIEVED => {
                *place = t.clone();
                t.name = OWNER;
            }
            _ => self.owner = None,
        }
        Ok(())
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod place {
    use std::io;
    use std::path::PathBuf;

    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    use windows::core::PCWSTR;

    /// In the owner's Windows folder for programs of this PC: not in JARVIS's
    /// own folder, which is shared, and not in one that `OneDrive` copies.
    pub fn file() -> Option<PathBuf> {
        // SAFETY: a fixed folder of the current user; the text is ours and freed once.
        unsafe {
            let text = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None).ok()?;
            let path = text.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(text.0.cast()));
            Some(path?.join("JARVIS").join(super::FILE))
        }
    }

    fn blob(bytes: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(bytes.len()).map_err(io::Error::other)?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }

    /// Windows' answer as our own bytes; Windows' copy is freed.
    fn taken(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: Windows made `cbData` bytes for us, and they are freed once, here.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(out.pbData.cast())));
            bytes
        }
    }

    /// Only this Windows account on this PC can open it again.
    pub fn lock(bytes: &[u8]) -> io::Result<Vec<u8>> {
        let (from, mut out) = (blob(bytes)?, CRYPT_INTEGER_BLOB::default());
        // SAFETY: `from` is only read and lives through the call; `out` is a valid place for the answer.
        unsafe {
            CryptProtectData(
                &raw const from,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out,
            )?;
        }
        Ok(taken(out))
    }

    pub fn unlock(bytes: &[u8]) -> io::Result<Vec<u8>> {
        let (from, mut out) = (blob(bytes)?, CRYPT_INTEGER_BLOB::default());
        // SAFETY: as in `lock`.
        unsafe {
            CryptUnprotectData(
                &raw const from,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out,
            )?;
        }
        Ok(taken(out))
    }
}

/// JARVIS looks for this name too (`core/faceWords.ts`).
#[cfg(windows)]
const FILE: &str = "owner-face.bin";

/// JARVIS runs on Windows. Here the rest can still be built and tested; no face is kept.
#[cfg(not(windows))]
mod place {
    use std::io;
    use std::path::PathBuf;

    pub fn file() -> Option<PathBuf> {
        None
    }

    pub fn lock(bytes: &[u8]) -> io::Result<Vec<u8>> {
        Ok(bytes.to_vec())
    }

    pub fn unlock(bytes: &[u8]) -> io::Result<Vec<u8>> {
        Ok(bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A look that is `alike` to the plain one, turned towards number `to`.
    fn look(alike: f32, to: usize) -> Look {
        let mut n = vec![0.0; Look::SIZE];
        n[0] = alike;
        n[to] = (1.0 - alike * alike).sqrt();
        Look::new(&n).unwrap()
    }

    fn owner() -> Owner {
        let looks: Vec<Look> = (1..=8).map(|n| look(0.9, n)).collect();
        Owner::of(&looks).unwrap()
    }

    fn face(left: f32, wide: f32) -> Face {
        Face {
            sure: 0.9,
            left,
            top: 10.0,
            right: left + wide,
            bottom: 10.0 + wide,
            points: [(0.0, 0.0); 5],
        }
    }

    fn picture() -> Picture {
        Picture {
            width: 1,
            height: 1,
            bgr: vec![99; 3],
        }
    }

    fn file(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("jarvis-face-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder.join("owner-face.bin")
    }

    #[test]
    fn the_nearest_kept_faces_decide_and_not_one_of_them() {
        let o = owner();
        assert!(o.like(&look(1.0, 1)) > 0.89);
        // Like one of the eight exactly, and like the others not at all.
        let mut looks: Vec<Look> = (1..=7).map(|n| look(1.0, n)).collect();
        looks.push(look(0.0, 9));
        let odd = Owner { looks };
        assert!(odd.like(&look(0.0, 9)) < 0.34);
        assert_eq!(
            [0.6, 0.45, 0.44, 0.3, 0.29, f32::NAN].map(judge),
            [
                Match::Yes,
                Match::Yes,
                Match::Unsure,
                Match::Unsure,
                Match::No,
                Match::No
            ]
        );
    }

    #[test]
    fn somebody_who_walked_through_the_picture_is_not_learned() {
        let mut faces: Vec<Look> = (1..=6).map(|n| look(0.9, n)).collect();
        faces.extend([look(0.0, 50), look(0.0, 51)]);
        assert_eq!(Owner::of(&faces).unwrap().looks.len(), 6);
        faces.remove(0);
        assert_eq!(Owner::of(&faces), None, "five are too few");
        assert_eq!(Owner::of(&[]), None);
    }

    #[test]
    fn it_is_kept_whole_read_again_replaced_and_forgotten() {
        let (file, o) = (file("kept"), owner());
        assert!(matches!(Owner::load(&file), Ok(None)));
        o.keep(&file).unwrap();
        let read = Owner::load(&file).unwrap().unwrap();
        assert!(read.looks.len() == 8 && (read.like(&look(1.0, 1)) - o.like(&look(1.0, 1))).abs() < 1e-6);
        let other = Owner {
            looks: vec![look(0.0, 9); 6],
        };
        other.keep(&file).unwrap();
        assert_eq!(Owner::load(&file).unwrap().unwrap().looks.len(), 6);
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(forget_in(&file), Answer::Forgotten { had: true });
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 0);
        assert_eq!(forget_in(&file), Answer::Forgotten { had: false });
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_damaged_file_is_an_error_and_not_a_face() {
        let good = owner().bytes();
        assert!(Owner::read(&good).is_some());
        for bad in [&good[..good.len() - 1], &good[1..], MARK, b"", b"JARVIS face 2\n"] {
            assert_eq!(Owner::read(bad), None);
        }
        let mut none = good.clone();
        none[MARK.len()..][..512].fill(0);
        assert_eq!(Owner::read(&none), None);

        let file = file("damaged");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "something else").unwrap();
        assert!(Owner::load(&file).is_err());
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    /// On Windows this is Windows' own lock.
    #[cfg(windows)]
    #[test]
    fn the_file_does_not_hold_the_numbers_in_the_open() {
        let plain = owner().bytes();
        let locked = place::lock(&plain).unwrap();
        assert!(!locked.windows(MARK.len()).any(|w| w == MARK));
        assert_eq!(place::unlock(&locked).unwrap(), plain);
        assert!(place::unlock(&plain).is_err());
        let file = place::file().unwrap();
        assert!(file.ends_with(r"JARVIS\owner-face.bin"), "{file:?}");
    }

    #[test]
    fn one_clear_face_is_learned_and_nothing_else() {
        assert!(only_face(false, &[face(0.0, 100.0)]).is_ok());
        assert_eq!(only_face(true, &[face(0.0, 100.0)]), Err(Useless::Dark));
        assert_eq!(only_face(false, &[]), Err(Useless::Nobody));
        assert_eq!(only_face(false, &[face(0.0, 40.0)]), Err(Useless::TooFar));
        let two = [face(0.0, 100.0), face(200.0, 90.0)];
        assert_eq!(only_face(false, &two), Err(Useless::Several));
    }

    #[test]
    fn learning_takes_pictures_apart_from_each_other_and_stops_when_it_has_enough() {
        let (mut taken, mut looked) = (0, 0);
        let next = || {
            taken += 1;
            std::thread::sleep(Duration::from_millis(1));
            Ok(picture())
        };
        let see = |_: &Picture| {
            looked += 1;
            Ok(if looked == 3 {
                Err(Useless::Nobody)
            } else {
                Ok(look(0.9, looked))
            })
        };
        let owner = collect(next, see, Duration::from_millis(5), Duration::from_secs(20)).unwrap();
        assert_eq!((owner.looks.len(), looked), (WANTED, WANTED + 1));
        assert!(taken > 2 * looked, "{taken} {looked}");
    }

    #[test]
    fn why_a_face_was_not_learned_is_said() {
        let short = Duration::from_millis(30);
        let kind = |see: &mut dyn FnMut() -> Result<Result<Look, Useless>, String>| {
            let next = || {
                std::thread::sleep(Duration::from_millis(1));
                Ok(picture())
            };
            match collect(next, |_| see(), Duration::ZERO, short) {
                Err(Answer::Problem { kind, .. }) => kind,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(kind(&mut || Ok(Err(Useless::Several))), "two_faces");
        assert_eq!(kind(&mut || Ok(Err(Useless::TooFar))), "too_far");
        assert_eq!(kind(&mut || Ok(Err(Useless::Dark))), "dark");
        assert_eq!(kind(&mut || Ok(Err(Useless::Nobody))), "no_face");
        assert_eq!(kind(&mut || Err("no".into())), "failed");
        let mut n = 0;
        let mut strangers = || {
            n += 1;
            Ok(Ok(look(0.0, n)))
        };
        assert_eq!(kind(&mut strangers), "not_one_person");
        let gone = collect(|| Err(NoPicture::InUse), |_| Ok(Err(Useless::Dark)), short, short);
        assert!(matches!(gone, Err(Answer::Problem { kind: "in_use", .. })));
    }

    #[test]
    fn one_odd_picture_does_not_decide() {
        assert_eq!(together(&[vec![0.7], vec![0.6, 0.1], vec![0.1]]), (1, 0.6));
        assert_eq!(together(&[vec![0.9], vec![0.1], vec![0.2]]), (1, 0.2));
        assert_eq!(together(&[vec![0.7, 0.1], vec![0.1, 0.8], vec![]]), (2, 0.7));
        assert_eq!(together(&[vec![], vec![], vec![0.9]]), (0, 0.0));
        assert_eq!(together(&[]), (0, 0.0));
    }

    fn person(left: f32) -> Thing {
        Thing {
            name: "person",
            sure: 0.9,
            left,
            top: 0.2,
            right: left + 0.3,
            bottom: 1.0,
        }
    }

    #[test]
    fn the_owner_is_followed_between_two_looks_at_the_face() {
        let (mut f, start) = (Following::default(), Instant::now());
        let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let not_now = || panic!("too early for a look at the face");
        let names = |t: &[Thing]| t.iter().map(|t| t.name).collect::<Vec<_>>();

        let mut things = vec![person(0.0), person(0.6)];
        f.name(&mut things, at(0.0), || Ok(Seen::You(0.7, 0.4))).unwrap();
        assert_eq!(names(&things), ["person", "you"]);
        // Moves a little, and the other one too.
        let mut things = vec![person(0.55), person(0.1)];
        f.name(&mut things, at(0.5), not_now).unwrap();
        assert_eq!(names(&things), ["you", "person"]);
        // The face is turned away: still the same person there.
        let mut things = vec![person(0.5)];
        f.name(&mut things, at(3.0), || Ok(Seen::CannotSay)).unwrap();
        assert_eq!(names(&things), ["you"]);
        // Somebody else.
        let mut things = vec![person(0.5)];
        f.name(&mut things, at(6.0), || Ok(Seen::Others)).unwrap();
        assert_eq!(names(&things), ["person"]);
    }

    #[test]
    fn without_the_face_the_owner_is_not_believed_for_long() {
        let (mut f, start) = (Following::default(), Instant::now());
        let mut called = |seconds: u64, mut things: Vec<Thing>, seen: Seen| {
            f.name(&mut things, start + Duration::from_secs(seconds), || Ok(seen))
                .unwrap();
            things.iter().any(|t| t.name == OWNER)
        };
        assert!(called(0, vec![person(0.5)], Seen::You(0.6, 0.4)));
        assert!(called(11, vec![person(0.5)], Seen::CannotSay));
        assert!(!called(13, vec![person(0.5)], Seen::CannotSay));
        assert!(called(20, vec![person(0.5)], Seen::You(0.6, 0.4)));
        assert!(!called(21, vec![], Seen::CannotSay), "gone");
        assert!(!called(22, vec![person(0.5)], Seen::CannotSay), "somebody came back");
        // A face without a person around it is nobody's.
        assert!(!called(30, vec![person(0.0)], Seen::You(0.9, 0.4)));
    }

    #[test]
    fn the_answers_are_one_line_of_json() {
        let who = Answer::Who {
            dark: false,
            faces: 1,
            owner: Match::Unsure,
            like: 0.5,
        };
        assert_eq!(
            line(&who),
            r#"{"answer":"who","dark":false,"faces":1,"owner":"unsure","like":0.5}"#
        );
        let learned = Answer::Learned {
            faces: 12,
            again: false,
        };
        assert_eq!(line(&learned), r#"{"answer":"learned","faces":12,"again":false}"#);
        assert_eq!(
            line(&Answer::Forgotten { had: true }),
            r#"{"answer":"forgotten","had":true}"#
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn without_a_kept_face_the_camera_stays_off() {
        assert!(matches!(
            who(),
            Answer::Problem {
                kind: "not_learned",
                ..
            }
        ));
        assert!(matches!(learn(), Answer::Problem { kind: "no_folder", .. }));
        assert_eq!(forget(), Answer::Forgotten { had: false });
    }
}
