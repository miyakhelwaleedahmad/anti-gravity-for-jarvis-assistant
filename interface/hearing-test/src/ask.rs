//! One sentence after the other, and what the owner wants after each.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::kept::Try;
use crate::microphone::Hearing;
use crate::score::{Heard, Score};
use crate::sentences::is_call;

/// So long a sentence is waited for.
const WAITS: Duration = Duration::from_secs(12);

enum Next {
    Sentence,
    Again,
    Misspoke,
    End,
}

pub struct Asks<'a> {
    pub sentences: &'a [&'a str],
    /// What the owner types, line by line.
    pub keys: &'a Receiver<String>,
    pub understand: &'a dyn Fn(&str, Option<&[i16]>) -> Heard,
    pub tell: &'a dyn Fn(&str),
}

impl Asks<'_> {
    pub fn all(&self, hearing: &mut Hearing, own: &mut Try) -> Result<Score, String> {
        let (mut score, mut at) = (Score::default(), 0);
        while let Some(sentence) = self.sentences.get(at) {
            hearing.settle()?;
            (self.tell)("");
            (self.tell)(&format!("{:2} of {}   SAY:   {sentence}", at + 1, self.sentences.len()));
            (self.tell)("   Speak now ...");
            let sound = hearing.sentence(WAITS)?;
            let heard = (self.understand)(sentence, sound.as_deref());
            heard.tell().iter().for_each(|line| (self.tell)(&format!("   {line}")));
            if sound.is_none() && is_call(sentence) {
                (self.tell)("   Did you say it? Then press Enter, and it counts as missed. If not, press W and Enter.");
            }
            let file = sound.map(|sound| own.keep(at, &sound)).transpose()?;
            let next = self.next(hearing)?;
            if matches!(next, Next::Misspoke) {
                file.iter().for_each(|file| own.forget(file));
            } else {
                score.add(at, heard);
            }
            match next {
                Next::Sentence => at += 1,
                Next::Again | Next::Misspoke => {}
                Next::End => break,
            }
        }
        Ok(score)
    }

    /// The sound goes on being thrown away while the owner thinks.
    fn next(&self, hearing: &mut Hearing) -> Result<Next, String> {
        // What was typed before the question is no answer to it.
        while self.keys.try_recv().is_ok() {}
        (self.tell)("   Enter = next.   Or a letter and Enter:");
        (self.tell)("   A = once more, both count.   W = I said it wrong, do not count it.   Q = end.");
        loop {
            hearing.throw_away()?;
            match self.keys.recv_timeout(Duration::from_millis(50)) {
                Ok(key) => match key.as_str() {
                    "" => return Ok(Next::Sentence),
                    "a" => return Ok(Next::Again),
                    "w" => return Ok(Next::Misspoke),
                    "q" => return Ok(Next::End),
                    _ => (self.tell)("   Please only Enter, A, W or Q."),
                },
                Err(RecvTimeoutError::Timeout) => {}
                // Nobody can type: the input is closed.
                Err(RecvTimeoutError::Disconnected) => return Ok(Next::End),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};

    use jarvis_voice::ears::{Opens, Sound};
    use jarvis_voice::whisper::{Said, Why};

    use super::*;
    use crate::kept::Kept;

    /// A room with a little noise, ten times as quick as a real one. Somebody speaks when it is their turn.
    #[derive(Clone, Default)]
    struct Room(Arc<Mutex<(u32, usize)>>);

    impl Opens for Room {
        fn open(&self) -> Result<Box<dyn Sound>, String> {
            Ok(Box::new(self.clone()))
        }
    }

    impl Sound for Room {
        fn hear(&self) -> Result<Vec<i16>, String> {
            std::thread::sleep(Duration::from_millis(10));
            let (seed, speaks) = &mut *self.0.lock().unwrap();
            let loud = if *speaks > 0 { 12 } else { 1 };
            *speaks = speaks.saturating_sub(1);
            let one = |_| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((*seed >> 24) as i16 - 128) * loud
            };
            Ok((0..1_600).map(one).collect())
        }
    }

    #[test]
    fn once_more_said_wrong_and_end() {
        let room = Room::default();
        let mut hearing = Hearing::begin(room.clone()).unwrap();
        hearing.learn_the_room().unwrap();
        let folder = std::env::temp_dir().join(format!("jarvis-hearing-test-{}-ask", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let sentences = ["Jarvis.", "Hello.", "Jarvis, stop.", "Never asked."];
        let mut own = Kept::at(folder.clone()).unwrap().begin(&sentences).unwrap();
        let (to, keys) = channel();
        // Understood as the name each time but the second.
        let (times, told) = (Cell::new(0), RefCell::new(Vec::new()));
        let understand = |sentence: &str, sound: Option<&[i16]>| {
            let sound = sound.expect("somebody spoke");
            assert!((8_000..40_000).contains(&sound.len()), "{} samples", sound.len());
            times.set(times.get() + 1);
            let text = if times.get() == 2 { "There is." } else { "Jarvis." };
            let said = Said {
                text: text.into(),
                sure: -0.1,
                no_speech: 0.0,
            };
            let why = Why {
                plain: text.into(),
                fits: None,
            };
            Heard::from(&said, &why, is_call(sentence))
        };
        // once more; once more; next | said it wrong; something else, next | end
        let answers = RefCell::new(vec!["q", "", "x", "w", "", "a", "a"]);
        let tell = |line: &str| {
            told.borrow_mut().push(line.to_owned());
            if line.contains("Speak now") {
                room.0.lock().unwrap().1 = 10;
            } else if line.contains("Q = end") || line.contains("Please only") {
                to.send(answers.borrow_mut().pop().unwrap().to_owned()).unwrap();
            }
        };
        let asks = Asks {
            sentences: &sentences,
            keys: &keys,
            understand: &understand,
            tell: &tell,
        };
        let score = asks.all(&mut hearing, &mut own).unwrap().tell(&sentences).join("\n");
        assert_eq!(times.get(), 6);
        assert!(score.contains("Missed wake words: 1 of 4"), "{score}");
        assert!(score.contains("False wake-ups:    1 of 1"), "{score}");
        assert!(!told.borrow().iter().any(|line| line.contains("Never asked")));
        let kept: Vec<usize> = own.files().unwrap().into_iter().map(|one| one.0).collect();
        assert_eq!(kept, [0, 0, 0, 1, 2], "what was said wrong is deleted");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
