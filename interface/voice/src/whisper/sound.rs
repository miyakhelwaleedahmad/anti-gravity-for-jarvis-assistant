//! A sound as Whisper was taught to see it: how loud 80 bands of pitch are, for every 10 ms.

use std::f64::consts::TAU;

/// Samples a second.
pub const RATE: usize = 16_000;
pub const BANDS: usize = 80;
/// Samples from one look to the next.
pub const STEP: usize = RATE / 100;
/// Samples of one look.
const LOOK: usize = 400;
const PITCHES: usize = LOOK / 2 + 1;

/// The sound in a WAV of whole numbers with 16 bits, one voice, as it is heard here.
///
/// # Errors
/// It is none, or another kind.
pub fn samples(wav: &[u8]) -> Result<Vec<i16>, String> {
    let number = |at: usize| {
        wav.get(at..at + 4)
            .map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]))
    };
    if wav.get(..4) != Some(b"RIFF") || wav.get(8..12) != Some(b"WAVE") {
        return Err("this is no WAV".into());
    }
    let (mut at, mut rate) = (12, None);
    while let Some(size) = number(at + 4) {
        let (from, size) = (at + 8, size as usize);
        match &wav[at..at + 4] {
            b"fmt " => {
                let kind = wav.get(from..from + 16).ok_or("the WAV is cut off")?;
                // Whole numbers, one voice, 16 bits.
                if (kind[0], kind[2], kind[14]) != (1, 1, 16) {
                    return Err("another kind of WAV".into());
                }
                rate = number(from + 4).filter(|rate| (8_000..=96_000).contains(rate));
            }
            b"data" => {
                let rate = rate.ok_or("the WAV does not say how fast it is")? as usize;
                let end = from.saturating_add(size).min(wav.len());
                let sound = wav[from..end]
                    .chunks_exact(2)
                    .map(|two| i16::from_le_bytes([two[0], two[1]]));
                return Ok(as_heard(&sound.collect::<Vec<_>>(), rate));
            }
            _ => {}
        }
        at = from.saturating_add(size).saturating_add(size % 2);
    }
    Err("there is no sound in the WAV".into())
}

/// The same with [`RATE`]: each new sample is the mean of what was in its time.
fn as_heard(sound: &[i16], rate: usize) -> Vec<i16> {
    if rate == RATE || sound.is_empty() {
        return sound.to_vec();
    }
    let step = rate as f64 / RATE as f64;
    let at = |place: f64| {
        let (whole, part) = (place as usize, place.fract());
        let of = |i: usize| f64::from(sound[i.min(sound.len() - 1)]);
        of(whole) * (1.0 - part) + of(whole + 1) * part
    };
    let looks = step.ceil().max(1.0) as usize;
    let long = (sound.len() as f64 / step) as usize;
    let one = |i: usize| {
        let all = (0..looks).map(|look| at((i as f64 + look as f64 / looks as f64) * step));
        (all.sum::<f64>() / looks as f64) as i16
    };
    (0..long).map(one).collect()
}

pub struct Bands {
    bell: Vec<f32>,
    /// One turn in `LOOK` steps.
    turn: Vec<(f32, f32)>,
    /// For each band the first pitch in it, and how much each of its pitches counts.
    bands: Vec<(usize, Vec<f32>)>,
}

/// The pitch at a place of the scale of hearing (Slaney's).
fn hertz(place: f64) -> f64 {
    if place < 15.0 {
        place * 200.0 / 3.0
    } else {
        1_000.0 * (6.4_f64.ln() / 27.0 * (place - 15.0)).exp()
    }
}

impl Default for Bands {
    fn default() -> Self {
        let turn = |i: usize| TAU * i as f64 / LOOK as f64;
        let top = 15.0 + 8.0_f64.ln() / (6.4_f64.ln() / 27.0);
        let edge = |i: usize| hertz(top * i as f64 / (BANDS + 1) as f64);
        let band = |b: usize| {
            let (low, middle, high) = (edge(b), edge(b + 1), edge(b + 2));
            let counts = |pitch: usize| {
                let hz = pitch as f64 * RATE as f64 / LOOK as f64;
                let counts = ((hz - low) / (middle - low)).min((high - hz) / (high - middle));
                (counts.max(0.0) * 2.0 / (high - low)) as f32
            };
            let first = (0..PITCHES).find(|pitch| counts(*pitch) > 0.0).unwrap_or(0);
            let all = (first..PITCHES).map(counts).take_while(|counts| *counts > 0.0);
            (first, all.collect())
        };
        Self {
            bell: (0..LOOK).map(|i| (0.5 - 0.5 * turn(i).cos()) as f32).collect(),
            turn: (0..LOOK)
                .map(|i| (turn(i).cos() as f32, turn(i).sin() as f32))
                .collect(),
            bands: (0..BANDS).map(band).collect(),
        }
    }
}

impl Bands {
    /// How strong each pitch is in one look.
    fn pitches(&self, look: &[f32]) -> Vec<f32> {
        // A real sound: what is equal on both sides of the middle counts for the one part,
        // what is different for the other. That halves the work.
        let half = LOOK / 2;
        let even: Vec<f32> = (1..half).map(|i| look[i] + look[LOOK - i]).collect();
        let odd: Vec<f32> = (1..half).map(|i| look[i] - look[LOOK - i]).collect();
        let pitch = |k: usize| {
            let last = if k.is_multiple_of(2) { look[half] } else { -look[half] };
            let (mut real, mut other, mut at) = (look[0] + last, 0.0, k);
            for (even, odd) in even.iter().zip(&odd) {
                let (cos, sin) = self.turn[at];
                real += even * cos;
                other += odd * sin;
                at += k;
                if at >= LOOK {
                    at -= LOOK;
                }
            }
            real * real + other * other
        };
        (0..PITCHES).map(pitch).collect()
    }

    /// The bands of a sound with so much silence after it that there are `looks` of them.
    pub fn of(&self, sound: &[f32], looks: usize) -> Vec<f32> {
        let long = looks * STEP;
        // Before the beginning it is as in a mirror, and after the end as well.
        let sample = |at: isize| {
            let at = at.unsigned_abs();
            let at = if at > long { 2 * long - at } else { at };
            sound.get(at).copied().unwrap_or(0.0)
        };
        let quiet = 1e-10_f32.log10();
        let mut out = vec![quiet; looks * BANDS];
        for (at, out) in out.chunks_exact_mut(BANDS).enumerate() {
            let begin = (at * STEP).cast_signed() - (LOOK / 2).cast_signed();
            let look: Vec<f32> = (begin..).zip(&self.bell).map(|(i, bell)| sample(i) * bell).collect();
            if look.iter().all(|x| *x == 0.0) {
                continue;
            }
            let pitches = self.pitches(&look);
            for (out, (first, counts)) in out.iter_mut().zip(&self.bands) {
                let sum: f32 = pitches[*first..].iter().zip(counts).map(|(x, y)| x * y).sum();
                *out = sum.max(1e-10).log10();
            }
        }
        let least = out.iter().copied().fold(f32::MIN, f32::max) - 8.0;
        out.iter_mut().for_each(|x| *x = (x.max(least) + 4.0) / 4.0);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone is loudest in the band that holds it, and silence is the same everywhere.
    #[test]
    fn a_tone_is_in_its_band() {
        let bands = Bands::default();
        for hz in [300.0, 1_000.0, 4_000.0_f32] {
            let tone: Vec<f32> = (0..RATE)
                .map(|i| (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin() * 0.5)
                .collect();
            let all = bands.of(&tone, 130);
            assert_eq!(all.len(), 130 * BANDS);
            let look = &all[50 * BANDS..][..BANDS];
            let loudest = (0..BANDS).max_by(|a, b| look[*a].total_cmp(&look[*b])).unwrap();
            let (first, counts) = &bands.bands[loudest];
            let pitch = (hz / 40.0) as usize;
            assert!((*first..first + counts.len()).contains(&pitch), "{hz}: {loudest}");
            // After its end there is nothing.
            assert!(all[115 * BANDS..].iter().all(|x| *x == all[all.len() - 1]));
        }
        let nothing = bands.of(&[], 3);
        assert!(nothing.iter().all(|x| *x == nothing[0]));
    }

    /// The short way gives what the long way gives.
    #[test]
    fn pitches_are_right() {
        let bands = Bands::default();
        let look: Vec<f32> = (0..LOOK).map(|i| ((i * i) as f32 * 0.37).sin()).collect();
        for (k, found) in bands.pitches(&look).iter().enumerate() {
            let (mut real, mut other) = (0.0_f64, 0.0_f64);
            for (i, x) in look.iter().enumerate() {
                let turn = TAU * (i * k) as f64 / LOOK as f64;
                real += f64::from(*x) * turn.cos();
                other += f64::from(*x) * turn.sin();
            }
            let right = real * real + other * other;
            assert!(
                (f64::from(*found) - right).abs() < 1e-3 * (1.0 + right),
                "{k}: {found} and {right}"
            );
        }
    }

    #[test]
    fn a_wav_is_read() {
        let wav = |rate: u32, sound: &[i16]| {
            let bytes: Vec<u8> = sound.iter().flat_map(|x| x.to_le_bytes()).collect();
            let size = u32::try_from(bytes.len()).unwrap();
            let kind = [
                &16_u32.to_le_bytes()[..],
                &[1, 0, 1, 0],
                &rate.to_le_bytes(),
                &(rate * 2).to_le_bytes(),
                &[2, 0, 16, 0],
            ];
            // Windows puts other things between them.
            let more = [&b"LIST"[..], &3_u32.to_le_bytes(), b"abc\0"].concat();
            let all = [
                &b"RIFF\0\0\0\0WAVEfmt "[..],
                &kind.concat(),
                &more,
                b"data",
                &size.to_le_bytes(),
                &bytes,
            ];
            all.concat()
        };
        let tone = |rate: f64| -> Vec<i16> {
            let at = |i: i32| ((f64::from(i) * 440.0 * TAU / rate).sin() * 8_000.0) as i16;
            (0..rate as i32).map(at).collect()
        };
        assert_eq!(samples(&wav(16_000, &[1, -2, 3])).unwrap(), [1, -2, 3]);
        let right = tone(16_000.0);
        for rate in [22_050, 24_000, 48_000, 8_000] {
            let heard = samples(&wav(rate, &tone(f64::from(rate)))).unwrap();
            assert!(heard.len().abs_diff(right.len()) <= 1, "{rate}");
            // A little later or quieter is no harm.
            let loud = |x: &[i16]| x.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / x.len() as f64;
            assert!((loud(&heard) / loud(&right) - 1.0).abs() < 0.1, "{rate}");
        }
        for no in [&b"RIFF"[..], b"", &wav(1, &[1]), &wav(16_000, &[])[..40]] {
            assert!(samples(no).is_err());
        }
    }
}
