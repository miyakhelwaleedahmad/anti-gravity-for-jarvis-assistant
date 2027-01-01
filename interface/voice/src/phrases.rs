//! Where a phrase begins and ends in the sound of the microphone: by how loud it is, held
//! against the quiet of the room, as Python's `SpeechRecognition` does it.

use std::collections::VecDeque;
use std::time::Duration;

use crate::whisper::RATE;

/// 30 ms: so long is one look.
pub const PIECE: usize = RATE * 30 / 1_000;
const LOOK: Duration = Duration::from_millis(30);
/// Kept from before the first loud piece: a word begins softly.
const BEFORE: usize = 16;
/// And from the quiet after the last one.
const AFTER: usize = 10;
/// A click is shorter than any word.
const SHORTEST: usize = 4;
/// Louder than the room by so much is somebody.
const LOUDER: f64 = 1.5;
/// How much of the old limit is left after a second of another room.
const KEEPS: f64 = 0.15;
/// The limit before the room is known, and the least there is: a silent room must not make
/// every breath a phrase. Of 32,768.
const USUAL: f64 = 300.0;
const LEAST: f64 = 60.0;
/// After a cut a phrase begins only after so many quiet pieces, or after so many at all.
const QUIET: usize = 6;
const LONGEST_CUT: usize = 70;

/// What is going on.
enum Goes {
    Quiet,
    /// The sound so far, how loud each loud piece was, and how many quiet ones are at the end.
    Speaks {
        sound: Vec<i16>,
        loud: Vec<f64>,
        quiet: usize,
    },
    /// Somebody spoke who is not meant: how many quiet pieces there were, and how many at all.
    Cut {
        quiet: usize,
        all: usize,
    },
}

pub struct Phrases {
    limit: f64,
    goes: Goes,
    before: VecDeque<Vec<i16>>,
    /// Less than one piece.
    rest: Vec<i16>,
    /// So much quiet ends a phrase.
    pause: usize,
    longest: usize,
}

/// How loud a piece is.
fn loudness(piece: &[i16]) -> f64 {
    let all: f64 = piece.iter().map(|x| f64::from(*x).powi(2)).sum();
    (all / piece.len().max(1) as f64).sqrt()
}

fn looks(time: Duration) -> usize {
    (time.as_millis() / LOOK.as_millis()) as usize
}

impl Phrases {
    pub fn new(pause: Duration, longest: Duration) -> Self {
        Self {
            limit: USUAL,
            goes: Goes::Quiet,
            before: VecDeque::new(),
            rest: Vec::new(),
            pause: looks(pause),
            longest: looks(longest),
        }
    }

    /// From now on a phrase ends after this quiet, and is at most so long.
    pub fn listen_for(&mut self, pause: Duration, longest: Duration) {
        (self.pause, self.longest) = (looks(pause), looks(longest));
    }

    /// Somebody is speaking right now.
    pub fn is_speaking(&self) -> bool {
        matches!(self.goes, Goes::Speaks { .. })
    }

    /// What was heard until now does not count, and neither does who is still speaking.
    pub fn cut(&mut self) {
        self.goes = Goes::Cut { quiet: 0, all: 0 };
        self.before.clear();
        self.rest.clear();
    }

    /// Takes more sound, and gives the phrases that came to an end in it.
    pub fn take(&mut self, sound: &[i16]) -> Vec<Vec<i16>> {
        self.rest.extend_from_slice(sound);
        let all = std::mem::take(&mut self.rest);
        let pieces = all.chunks_exact(PIECE);
        self.rest = pieces.remainder().to_vec();
        pieces.filter_map(|piece| self.look(piece)).collect()
    }

    fn look(&mut self, piece: &[i16]) -> Option<Vec<i16>> {
        let loud = loudness(piece);
        let is_loud = loud > self.limit;
        match &mut self.goes {
            Goes::Cut { quiet, all } => {
                *quiet = if is_loud { 0 } else { *quiet + 1 };
                *all += 1;
                if *quiet >= QUIET || *all >= LONGEST_CUT {
                    self.goes = Goes::Quiet;
                }
                None
            }
            Goes::Quiet => {
                self.before.push_back(piece.to_vec());
                if is_loud {
                    let sound = self.before.drain(..).flatten().collect();
                    self.goes = Goes::Speaks {
                        sound,
                        loud: vec![loud],
                        quiet: 0,
                    };
                } else {
                    if self.before.len() > BEFORE {
                        self.before.pop_front();
                    }
                    let keeps = KEEPS.powf(LOOK.as_secs_f64());
                    self.limit = (self.limit * keeps + loud * LOUDER * (1.0 - keeps)).max(LEAST);
                }
                None
            }
            Goes::Speaks {
                sound,
                loud: all,
                quiet,
            } => {
                sound.extend_from_slice(piece);
                if is_loud {
                    *quiet = 0;
                    all.push(loud);
                } else {
                    *quiet += 1;
                }
                let is_over = *quiet >= self.pause;
                if !is_over && sound.len() / PIECE < self.longest {
                    return None;
                }
                let sound = std::mem::take(sound);
                let (mut all, quiet) = (std::mem::take(all), *quiet);
                self.goes = Goes::Quiet;
                // Speech has pauses between its words. What is as loud all the time is a fan.
                let pieces = sound.len() / PIECE;
                if !is_over && all.len() * 10 >= pieces * 9 {
                    all.sort_by(f64::total_cmp);
                    self.limit = all[all.len() * 9 / 10] * LOUDER;
                    tracing::debug!("a steady noise; louder than {:.0} is speech now", self.limit);
                    return None;
                }
                let end = sound.len() - quiet.saturating_sub(AFTER) * PIECE;
                (all.len() >= SHORTEST).then(|| sound[..end].to_vec())
            }
        }
    }
}

/// How loud somebody spoke: the mean of the loudest quarter, so pauses do not count.
pub fn level(sound: &[i16]) -> f64 {
    let mut all: Vec<f64> = sound.chunks_exact(RATE / 50).map(loudness).collect();
    all.sort_by(|a, b| b.total_cmp(a));
    let top = &all[..all.len().div_ceil(4)];
    top.iter().sum::<f64>() / top.len().max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// So loud a sound for so long.
    fn sound(loud: i16, ms: usize) -> Vec<i16> {
        (0..RATE * ms / 1_000)
            .map(|i| if i % 2 == 0 { loud } else { -loud })
            .collect()
    }

    fn room() -> Phrases {
        let mut phrases = Phrases::new(MS(1_200), MS(8_000));
        assert!(phrases.take(&sound(40, 2_000)).is_empty());
        phrases
    }

    fn ms(sound: &[i16]) -> usize {
        sound.len() * 1_000 / RATE
    }

    #[test]
    fn a_phrase_with_a_pause_in_it_is_one() {
        let mut phrases = room();
        for part in [sound(2_000, 600), sound(40, 900), sound(2_000, 500)] {
            assert!(phrases.take(&part).is_empty());
        }
        assert!(phrases.is_speaking());
        let all = phrases.take(&sound(40, 1_500));
        assert_eq!(all.len(), 1);
        // The words and their pause, half a second before and a third of one after.
        assert!((2_600..2_900).contains(&ms(&all[0])), "{}", ms(&all[0]));
        assert!(!phrases.is_speaking());
    }

    #[test]
    fn two_sentences_are_two_and_a_click_is_none() {
        let mut phrases = room();
        let parts = [
            sound(2_000, 400),
            sound(40, 1_300),
            sound(9_000, 60),
            sound(40, 1_300),
            sound(800, 300),
            sound(40, 1_300),
        ];
        // In pieces of any size, as the microphone gives them.
        let all: Vec<i16> = parts.concat();
        let found: Vec<_> = all.chunks(777).flat_map(|part| phrases.take(part)).collect();
        assert_eq!(found.len(), 2);
        assert!(level(&found[0]) > 1_500.0 && level(&found[1]) < 900.0);
    }

    #[test]
    fn who_speaks_at_a_cut_is_not_heard_and_who_comes_after_it_is() {
        let mut phrases = room();
        phrases.take(&sound(3_000, 500));
        phrases.cut();
        assert!(phrases.take(&sound(3_000, 700)).is_empty());
        assert!(phrases.take(&sound(40, 300)).is_empty());
        phrases.take(&sound(2_000, 600));
        let all = phrases.take(&sound(40, 1_500));
        assert_eq!(all.len(), 1);
        assert!(ms(&all[0]) < 1_300, "{}", ms(&all[0]));
    }

    #[test]
    fn a_fan_is_learned_and_a_speech_over_it_is_heard() {
        let mut phrases = room();
        let found: usize = (0..20).map(|_| phrases.take(&sound(900, 1_000)).len()).sum();
        assert_eq!(found, 0);
        assert!(!phrases.is_speaking());
        phrases.take(&sound(4_000, 800));
        assert_eq!(phrases.take(&sound(900, 1_500)).len(), 1);
    }

    #[test]
    fn a_long_speech_comes_in_parts() {
        let mut phrases = room();
        let word = [sound(2_000, 400), sound(40, 150)].concat();
        let found: Vec<_> = (0..40).flat_map(|_| phrases.take(&word)).collect();
        assert!(found.len() >= 2);
        assert!(
            found.iter().all(|one| ms(one) <= 8_500),
            "{:?}",
            found.iter().map(|x| ms(x)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_silent_room_does_not_make_a_breath_a_phrase() {
        let mut phrases = Phrases::new(MS(800), MS(8_000));
        phrases.take(&vec![0; RATE * 20]);
        phrases.take(&sound(50, 500));
        assert!(phrases.take(&vec![0; RATE]).is_empty());
        phrases.take(&sound(200, 500));
        assert_eq!(phrases.take(&vec![0; RATE]).len(), 1);
    }
}
