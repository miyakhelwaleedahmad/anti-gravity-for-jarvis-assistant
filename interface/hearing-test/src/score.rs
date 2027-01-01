//! What was understood of a sentence, and the count at the end.

use std::time::Instant;

use jarvis_voice::name::has_name;
use jarvis_voice::phrases::level;
use jarvis_voice::whisper::{RATE, Said, Whisper, Why};

use crate::sentences::is_call;

pub struct Heard {
    pub woke: bool,
    call: bool,
    lines: Vec<String>,
}

impl Heard {
    /// Nothing for the sound: nobody was heard in the time.
    pub fn of(whisper: &Whisper, sentence: &str, sound: Option<&[i16]>) -> Self {
        let call = is_call(sentence);
        let Some(sound) = sound else {
            return Self {
                woke: false,
                call,
                lines: vec!["heard:       nothing".into()],
            };
        };
        let begun = Instant::now();
        let (said, why) = whisper.understand_and_say_why(sound);
        let took = begun.elapsed().as_secs_f32();
        let mut heard = Self::from(&said, &why, call);
        heard.lines.push(format!(
            "numbers:     loudness {:.0}, sure {:.1}, silence {:.1}, {:.1} s of sound in {took:.1} s",
            level(sound),
            said.sure,
            said.no_speech,
            sound.len() as f32 / RATE as f32,
        ));
        heard
    }

    pub(crate) fn from(said: &Said, why: &Why, call: bool) -> Self {
        let woke = said.is_speech() && has_name(&said.text).is_some();
        let text = if said.is_speech() {
            format!("\"{}\"", said.text)
        } else {
            format!("no speech (\"{}\")", said.text)
        };
        let is = match (woke, call) {
            (true, true) => "YES, and that is right",
            (false, false) => "no, and that is right",
            (false, true) => "NO - MISSED",
            (true, false) => "YES - FALSE WAKE-UP",
        };
        let mut lines = vec![format!("heard:       {text}"), format!("wake word:   {is}")];
        if let Some((name, like_it)) = why.fits {
            lines.push(format!(
                "first text:  \"{}\" (\"Jarvis\" fits {name:.1}, similar names {like_it:.1})",
                why.plain.trim()
            ));
        }
        Self { woke, call, lines }
    }

    pub fn tell(&self) -> &[String] {
        &self.lines
    }
}

/// Every time a sentence was said, with its number from 0.
#[derive(Default)]
pub struct Score(Vec<(usize, bool, bool)>);

impl Score {
    pub fn add(&mut self, sentence: usize, heard: Heard) {
        self.0.push((sentence, heard.call, heard.woke));
    }

    pub fn tell(&self, sentences: &[&str]) -> Vec<String> {
        let of = |call: bool| self.0.iter().filter(move |one| one.1 == call);
        let wrong = |call: bool| of(call).filter(move |one| one.2 != call);
        let mut lines = vec![
            "RESULT".to_owned(),
            format!("   Missed wake words: {} of {}", wrong(true).count(), of(true).count()),
            format!(
                "   False wake-ups:    {} of {}",
                wrong(false).count(),
                of(false).count()
            ),
        ];
        for (sentence, call, _) in wrong(true).chain(wrong(false)) {
            let what = if *call { "missed" } else { "false wake-up" };
            let text = sentences.get(*sentence).copied().unwrap_or_default();
            lines.push(format!("      {what}: {:2}  {text}", sentence + 1));
        }
        lines.push("   These are few sentences. One more or less changes the result a lot.".into());
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(text: &str, no_speech: f32, sentence: &str) -> Heard {
        let said = Said {
            text: text.into(),
            sure: if no_speech > 0.6 { -2.0 } else { -0.2 },
            no_speech,
        };
        let why = Why {
            plain: "There is".into(),
            fits: Some((-5.0, -4.0)),
        };
        Heard::from(&said, &why, is_call(sentence))
    }

    #[test]
    fn misses_and_false_wake_ups_are_counted() {
        let sentences = ["Jarvis.", "Hello."];
        let mut score = Score::default();
        for (at, text, silence) in [
            (0, "Jarvis.", 0.0),
            (0, "There is.", 0.0),
            // The name in what is no speech is none.
            (0, "Jarvis.", 0.9),
            (1, "Hello.", 0.0),
            (1, "Jarvis, hello.", 0.0),
        ] {
            score.add(at, heard(text, silence, sentences[at]));
        }
        score.add(
            0,
            Heard {
                woke: false,
                call: true,
                lines: vec![],
            },
        );
        let all = score.tell(&sentences).join("\n");
        assert!(all.contains("Missed wake words: 3 of 4"), "{all}");
        assert!(all.contains("False wake-ups:    1 of 2"), "{all}");
        assert!(all.contains("false wake-up:  2  Hello."), "{all}");
    }

    #[test]
    fn each_sentence_says_whether_it_is_right() {
        let tell = |text, sentence| heard(text, 0.0, sentence).tell().join("\n");
        assert!(tell("Jarvis.", "Jarvis.").contains("YES, and that is right"));
        assert!(tell("There is.", "Jarvis.").contains("NO - MISSED"));
        assert!(tell("Jarvis, hello.", "Travis, hello.").contains("FALSE WAKE-UP"));
        assert!(tell("Hello.", "Hello.").contains("heard:       \"Hello.\""));
    }
}
