//! Where a phrase begins and ends in the sound of the microphone: by how loud the voice is,
//! held against the room of the last seconds. On the owner's PC the room had a loudness of 90
//! and the owner one of 260 to 680 (2027-01-01), so the limit must go with the room.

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
/// So many times louder than the room is somebody who begins to speak, and who still speaks.
const BEGINS: f64 = 3.0;
const SPEAKS: f64 = 2.1;
/// The room is what was quiet in so many pieces (5 s). Speech has pauses, so it does not count as the room.
const ROOM: usize = 167;
const QUIET_SHARE: f64 = 0.1;
/// Nothing is known of the room before so many.
const KNOWN: usize = 10;
/// The least limits there are: a silent room must not make every breath a phrase. Of 32,768.
const LEAST: f64 = 60.0;
/// Below this pitch rooms and PCs hum, and voices say little.
const HUM: f64 = 200.0;
/// After a cut a phrase begins only after so many quiet pieces, or after so many at all.
const QUIET: usize = 6;
const LONGEST_CUT: usize = 70;

/// Takes the hum away, for looking only: two steps of a filter, as in every mixing desk.
#[derive(Default)]
struct WithoutHum {
    came: [f64; 2],
    went: [f64; 2],
}

impl WithoutHum {
    fn next(&mut self, x: f64) -> f64 {
        let turn = std::f64::consts::TAU * HUM / RATE as f64;
        let (cos, soft) = (turn.cos(), turn.sin() * std::f64::consts::FRAC_1_SQRT_2);
        let first = f64::midpoint(1.0, cos);
        let sum =
            first * (x - 2.0 * self.came[0] + self.came[1]) + 2.0 * cos * self.went[0] - (1.0 - soft) * self.went[1];
        let y = sum / (1.0 + soft);
        (self.came, self.went) = ([x, self.came[0]], [y, self.went[0]]);
        y
    }

    /// How loud a piece is without it.
    fn loudness(&mut self, piece: &[i16]) -> f64 {
        let all: f64 = piece.iter().map(|x| self.next(f64::from(*x)).powi(2)).sum();
        (all / piece.len().max(1) as f64).sqrt()
    }
}

/// What is going on.
enum Goes {
    Quiet,
    /// The sound so far, how loud each piece of the voice was, and how many quiet ones are at the end.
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
    hum: WithoutHum,
    /// How loud the last seconds were.
    room: VecDeque<f64>,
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
            hum: WithoutHum::default(),
            room: VecDeque::new(),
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

    /// How loud the room is.
    pub fn room(&self) -> f64 {
        let mut all: Vec<f64> = self.room.iter().copied().collect();
        all.sort_by(f64::total_cmp);
        all.get((all.len() as f64 * QUIET_SHARE) as usize)
            .copied()
            .unwrap_or_default()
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
        let loud = self.hum.loudness(piece);
        // While JARVIS himself speaks it is not the room that is heard.
        if !matches!(self.goes, Goes::Cut { .. }) {
            self.room.push_back(loud);
            if self.room.len() > ROOM {
                self.room.pop_front();
            }
        }
        let room = self.room();
        let (begins, speaks) = ((room * BEGINS).max(LEAST), (room * SPEAKS).max(LEAST));
        match &mut self.goes {
            Goes::Cut { quiet, all } => {
                *quiet = if loud > speaks { 0 } else { *quiet + 1 };
                *all += 1;
                if *quiet >= QUIET || *all >= LONGEST_CUT {
                    self.goes = Goes::Quiet;
                }
                None
            }
            Goes::Quiet => {
                self.before.push_back(piece.to_vec());
                if loud > begins && self.room.len() > KNOWN {
                    self.goes = Goes::Speaks {
                        sound: self.before.drain(..).flatten().collect(),
                        loud: vec![loud],
                        quiet: 0,
                    };
                } else if self.before.len() > BEFORE {
                    self.before.pop_front();
                }
                None
            }
            Goes::Speaks {
                sound,
                loud: all,
                quiet,
            } => {
                sound.extend_from_slice(piece);
                all.push(loud);
                *quiet = if loud > speaks { 0 } else { *quiet + 1 };
                let is_over = *quiet >= self.pause;
                if !is_over && sound.len() / PIECE < self.longest {
                    return None;
                }
                let (sound, all, quiet) = (std::mem::take(sound), std::mem::take(all), *quiet);
                self.goes = Goes::Quiet;
                // The room is better known now: what began as loud may have been a fan.
                let words = all.iter().filter(|loud| **loud > begins).count();
                let end = sound.len() - quiet.saturating_sub(AFTER) * PIECE;
                (words >= SHORTEST).then(|| sound[..end].to_vec())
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
            .map(|i| if i / 16 % 2 == 0 { loud } else { -loud })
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

    /// As on the owner's PC: a room that goes up and down around 90, and a voice of 300. The
    /// limit of before made phrases of eight seconds out of it.
    #[test]
    fn a_room_that_is_never_quiet() {
        let mut phrases = Phrases::new(MS(1_200), MS(8_000));
        let room = |phrases: &mut Phrases, ms: usize| -> usize {
            let loud = [70, 95, 60, 110, 80, 100, 65, 90];
            (0..ms / 100)
                .map(|i| phrases.take(&sound(loud[i % 8], 100)).len())
                .sum()
        };
        assert_eq!(room(&mut phrases, 20_000), 0);
        for _ in 0..3 {
            phrases.take(&sound(300, 900));
            assert_eq!(room(&mut phrases, 5_000), 1);
        }
    }

    /// A PC that hums below every voice does not hide a soft one.
    #[test]
    fn a_hum_is_not_looked_at() {
        let hum = |ms: usize, voice: i16| -> Vec<i16> {
            let both = sound(voice, ms).into_iter().enumerate();
            both.map(|(i, x)| x + ((i as f64 * std::f64::consts::TAU * 50.0 / RATE as f64).sin() * 800.0) as i16)
                .collect()
        };
        let mut phrases = Phrases::new(MS(1_200), MS(8_000));
        assert!(phrases.take(&hum(6_000, 0)).is_empty());
        assert!(!phrases.is_speaking());
        phrases.take(&hum(700, 400));
        assert_eq!(phrases.take(&hum(1_500, 0)).len(), 1);
    }
}
