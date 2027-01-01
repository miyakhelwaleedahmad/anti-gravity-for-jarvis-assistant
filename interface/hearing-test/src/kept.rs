//! The owner's sounds, on this PC only: in `%LOCALAPPDATA%\JARVIS\voice-try`, outside of the
//! project, one folder for each time.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jarvis_voice::whisper::{RATE, samples};

const TEXTS: &str = "sentences.txt";
const TRY: &str = "try-";

pub struct Kept(PathBuf);

/// One time the owner spoke the sentences.
pub struct Try {
    folder: PathBuf,
    /// How often each sentence was said.
    said: Vec<usize>,
}

fn told(what: &Path) -> impl Fn(std::io::Error) -> String {
    move |why| format!("{}: {why}", what.display())
}

impl Kept {
    pub fn here() -> Result<Self, String> {
        Self::at(crate::usual_folder()?)
    }

    /// # Errors
    /// The folder belongs to a git project: a sound could be uploaded with it.
    pub fn at(folder: PathBuf) -> Result<Self, String> {
        let whole = std::path::absolute(&folder).map_err(told(&folder))?;
        if let Some(project) = whole.ancestors().find(|one| one.join(".git").exists()) {
            return Err(format!(
                "{} is a git project, and your sounds do not belong into one",
                project.display()
            ));
        }
        Ok(Self(whole))
    }

    fn numbers(&self) -> Result<Vec<u32>, String> {
        let all = match std::fs::read_dir(&self.0) {
            Ok(all) => all,
            Err(why) if why.kind() == ErrorKind::NotFound => return Ok(vec![]),
            Err(why) => return Err(told(&self.0)(why)),
        };
        let number = |one: std::fs::DirEntry| one.file_name().to_str()?.strip_prefix(TRY)?.parse().ok();
        let mut all: Vec<u32> = all.filter_map(Result::ok).filter_map(number).collect();
        all.sort_unstable();
        Ok(all)
    }

    /// A new folder. Nothing that is there is touched.
    pub fn begin(&self, sentences: &[&str]) -> Result<Try, String> {
        let number = self.numbers()?.last().map_or(1, |last| last + 1);
        let folder = self.0.join(format!("{TRY}{number}"));
        std::fs::create_dir_all(&folder).map_err(told(&folder))?;
        let texts = folder.join(TEXTS);
        std::fs::write(&texts, sentences.join("\n")).map_err(told(&texts))?;
        let said = vec![0; sentences.len()];
        Ok(Try { folder, said })
    }

    pub fn last(&self) -> Result<Try, String> {
        let number = self.numbers()?.pop();
        let number = number.ok_or("no sounds are kept yet; begin with: jarvis-hearing-test")?;
        Ok(Try {
            folder: self.0.join(format!("{TRY}{number}")),
            said: vec![],
        })
    }
}

impl Try {
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn sentences(&self) -> Result<Vec<String>, String> {
        let file = self.folder.join(TEXTS);
        let text = std::fs::read_to_string(&file).map_err(told(&file))?;
        Ok(text.lines().map(str::to_owned).collect())
    }

    /// Every sound, with the sentence it belongs to (from 0), in their order.
    pub fn files(&self) -> Result<Vec<(usize, PathBuf)>, String> {
        let all = std::fs::read_dir(&self.folder).map_err(told(&self.folder))?;
        let which = |file: PathBuf| {
            let name = file.file_name()?.to_str()?.strip_suffix(".wav")?.to_owned();
            let (sentence, time) = name.split_once('-')?;
            let sentence: usize = sentence.parse().ok()?;
            Some(((sentence.checked_sub(1)?, time.parse::<usize>().ok()?), file))
        };
        let mut all: Vec<_> = all.filter_map(Result::ok).filter_map(|one| which(one.path())).collect();
        all.sort_unstable();
        Ok(all.into_iter().map(|((sentence, _), file)| (sentence, file)).collect())
    }

    pub fn keep(&mut self, sentence: usize, sound: &[i16]) -> Result<PathBuf, String> {
        self.said[sentence] += 1;
        let file = self
            .folder
            .join(format!("{:02}-{}.wav", sentence + 1, self.said[sentence]));
        std::fs::write(&file, wav(sound)).map_err(told(&file))?;
        Ok(file)
    }

    /// Deletes a sound that was just kept, because the owner misspoke.
    pub fn forget(&self, file: &Path) {
        let _ = std::fs::remove_file(file);
    }
}

pub fn read(file: &Path) -> Result<Vec<i16>, String> {
    samples(&std::fs::read(file).map_err(told(file))?)
}

/// One channel, 16 bits.
fn wav(sound: &[i16]) -> Vec<u8> {
    let number = |of: usize| u32::try_from(of).unwrap_or(u32::MAX).to_le_bytes();
    let bytes = sound.len() * 2;
    let mut wav = [&b"RIFF"[..], &number(36 + bytes), b"WAVEfmt ", &number(16)].concat();
    wav.extend([1, 0, 1, 0]);
    wav.extend([number(RATE), number(RATE * 2)].concat());
    wav.extend([2, 0, 16, 0]);
    wav.extend([&b"data"[..], &number(bytes)].concat());
    wav.extend(sound.iter().flat_map(|one| one.to_le_bytes()));
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An own empty folder, outside of every project.
    fn empty(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("jarvis-hearing-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn sounds_are_kept_and_found_again() {
        let folder = empty("kept");
        let kept = Kept::at(folder.join("voice-try")).unwrap();
        assert!(kept.last().is_err(), "nothing is there yet");
        let mut first = kept.begin(&["Jarvis.", "Hello."]).unwrap();
        let sound: Vec<i16> = (0..1_000).map(|i| i * 7 - 3_000).collect();
        first.keep(1, &sound).unwrap();
        let wrong = first.keep(0, &[1, 2, 3]).unwrap();
        first.forget(&wrong);
        first.keep(0, &sound[..500]).unwrap();
        let last = kept.last().unwrap();
        assert_eq!(last.sentences().unwrap(), ["Jarvis.", "Hello."]);
        let files = last.files().unwrap();
        assert_eq!(files.iter().map(|one| one.0).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(read(&files[0].1).unwrap(), sound[..500]);
        assert_eq!(read(&files[1].1).unwrap(), sound);
        // The next time gets its own folder, and the first stays.
        kept.begin(&["Jarvis."]).unwrap();
        assert!(kept.last().unwrap().files().unwrap().is_empty());
        assert_eq!(last.files().unwrap().len(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn never_inside_a_git_project() {
        let folder = empty("git");
        std::fs::create_dir(folder.join(".git")).unwrap();
        let why = Kept::at(folder.join("data").join("voice-try")).err().unwrap();
        assert!(why.contains("git project"), "{why}");
        assert!(!folder.join("data").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
