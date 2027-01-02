//! The small Whisper in Rust: what was said, as text, on this PC and without the
//! internet. It reads the model that Python's hearing program uses today.

mod file;
mod hub;
mod net;
mod sound;

use jarvis_base::settings::Settings;

use file::Words;
use net::{Heard, Net};
use sound::{Bands, STEP};

pub use sound::{RATE, samples};

use crate::name::has_name;

/// What was understood.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub text: String,
    /// How sure it is of its words: 0 for quite sure, and less below.
    pub sure: f32,
    /// How likely it was no speech at all, from 0 to 1.
    pub no_speech: f32,
}

/// Why the name was found in a sound, or not.
#[derive(Clone, Debug)]
pub struct Why {
    /// What Whisper wrote by itself.
    pub plain: String,
    /// How well the name fits the beginning, and how well what sounds like it. Nothing when
    /// the name was in the text at once.
    pub fits: Option<(f32, f32)>,
}

impl Said {
    /// Whether anything was said. Of silence and noise Whisper likes to make a sentence:
    /// it is believed when it is sure of the words, or sure that somebody spoke (the two
    /// limits of `faster-whisper`).
    pub fn is_speech(&self) -> bool {
        !self.text.is_empty() && (self.no_speech <= 0.6 || self.sure >= -1.0)
    }
}

/// Whisper's own signs.
struct Signs {
    /// What every text begins with.
    begin: Vec<usize>,
    calls: Vec<Vec<usize>>,
    like_it: Vec<Vec<usize>>,
    end: usize,
    /// "0.00 seconds"; each one after it is 20 ms later.
    times: usize,
    no_speech: Option<usize>,
    /// Pieces that are never written: signs, music and brackets ("[Music]").
    never: Vec<usize>,
    /// Not as the first one.
    not_first: Vec<usize>,
}

/// The small model writes "Travis" or "Chavez" for the name in half of all cases. So when the
/// name is not in the text, Whisper is asked how well these fit the beginning of the sound …
const CALLS: [&str; 4] = [" Jarvis", " Hey Jarvis", " Hello Jarvis", " Hey, Jarvis"];
/// … and these, which sound like it.
const LIKE_IT: [&str; 4] = [" Travis", " Chavez", " Java", " Service"];
/// The logarithm of its share: so well the name must fit, and so much worse than one of the
/// others it may be. Chosen and tried in `ai_workflows/runs/2027-01-01_rust-ears`.
/// An easier limit for what goes on as a command ("There is open YouTube") was tried and taken
/// out again: "Javascript can open files" woke him.
const FITS: f32 = -7.0;
const FITS_BESIDE: f32 = -1.5;

/// Whisper writes them for what is no speech.
const NO_WORDS: [&str; 53] = [
    "\"",
    "#",
    "(",
    ")",
    "*",
    "+",
    "/",
    ":",
    ";",
    "<",
    "=",
    ">",
    "@",
    "[",
    "\\",
    "]",
    "^",
    "_",
    "`",
    "{",
    "|",
    "}",
    "~",
    "「",
    "」",
    "『",
    "』",
    "<<",
    ">>",
    "<<<",
    ">>>",
    "--",
    "---",
    "-(",
    "-[",
    "('",
    "(\"",
    "((",
    "))",
    "(((",
    ")))",
    "[[",
    "]]",
    "{{",
    "}}",
    "♪♪",
    "♪♪♪",
    "♩",
    "♪",
    "♫",
    "♬",
    "♭",
    "♮",
];

/// Whether the name was said, by how well it fits and how well what sounds like it does.
fn is_the_name(name: f32, like_it: f32) -> bool {
    name > FITS && name - like_it > FITS_BESIDE
}

impl Signs {
    fn of(words: &Words) -> Result<Self, String> {
        let sign = |name: &str| words.sign(name).ok_or_else(|| format!("the model has no {name}"));
        let (begin, end) = (sign("<|startoftranscript|>")?, sign("<|endoftext|>")?);
        let times = sign("<|notimestamps|>")? + 1;
        if times >= words.pieces.len() {
            return Err("the model does not tell the time of its words".into());
        }
        let all = |names: [&str; 4]| names.map(|name| words.pieces_of(name.as_bytes())).to_vec();
        // A model for English only knows the other signs as well, and was not taught them.
        let is_english = words.pieces.len() < 51_865;
        let language = if is_english {
            vec![]
        } else {
            vec![sign("<|en|>")?, sign("<|transcribe|>")?]
        };
        let is = |piece: &[u8], text: &str| {
            let piece = piece.strip_prefix(b" ").unwrap_or(piece);
            // Notes are written in two pieces; this is the first.
            piece == text.as_bytes() || (piece == &"♪".as_bytes()[..2])
        };
        let words_only = words.pieces.iter().enumerate().take(end);
        let never = words_only.filter(|(_, piece)| NO_WORDS.iter().any(|no| is(piece, no)));
        let space = words.pieces.iter().position(|piece| piece == b" ");
        // A dash or a stroke alone at the beginning is no word either.
        let strokes = words.pieces.iter().enumerate();
        let strokes = strokes.filter(|(_, piece)| [b" -", b" '"].contains(&&piece[..].try_into().unwrap_or(*b"  ")));
        Ok(Self {
            never: never.map(|(at, _)| at).chain(end + 1..times).collect(),
            not_first: strokes.map(|(at, _)| at).chain(space).chain([end]).collect(),
            no_speech: words.sign("<|nospeech|>").or_else(|| words.sign("<|nocaptions|>")),
            begin: [vec![begin], language, vec![times]].concat(),
            calls: all(CALLS),
            like_it: all(LIKE_IT),
            end,
            times,
        })
    }
}

pub struct Whisper {
    bands: Bands,
    net: Net,
    words: Words,
    signs: Signs,
}

/// Silence after the words: with too little of it the small model does not come to an end.
const SILENCE: usize = 3 * RATE;
const MORE_SILENCE: usize = 10 * RATE;

/// Whether the same pieces come again and again, and how many of them to keep.
fn repeats(text: &[usize]) -> Option<usize> {
    (1..=text.len() / 2).find_map(|long| {
        // "No, no, no" is a sentence, and "Play Jingle bells, jingle bells" one as well. A whole
        // sentence that comes twice is the model's, or needs to be heard only once.
        let times = match long {
            1 | 2 => 5,
            3..=5 => 3,
            _ => 2,
        };
        let begin = text.len().checked_sub(long * times)?;
        let last = &text[text.len() - long..];
        let is_same = text[begin..].chunks_exact(long).all(|part| part == last);
        is_same.then_some(begin + long)
    })
}

impl Whisper {
    /// The model of this PC.
    ///
    /// # Errors
    /// It is not here, or it is another one.
    pub fn load(settings: &Settings) -> Result<Self, String> {
        let (parts, words) = file::read(&file::folder(settings)?)?;
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
        // The last one is for the rest of the PC.
        Self::new(Net::new(parts, threads.saturating_sub(1).clamp(1, 4))?, words)
    }

    fn new(net: Net, words: Words) -> Result<Self, String> {
        let signs = Signs::of(&words)?;
        if net.words() != words.pieces.len() || net.most() <= signs.begin.len() {
            return Err("the words of the model do not fit it".into());
        }
        Ok(Self {
            bands: Bands::default(),
            net,
            words,
            signs,
        })
    }

    /// What was said in a sound with [`RATE`]. The longest it takes is half a minute.
    pub fn understand(&self, sound: &[i16]) -> Said {
        self.understand_and_say_why(sound).0
    }

    /// The same, for a try: with what led to it.
    pub fn understand_and_say_why(&self, sound: &[i16]) -> (Said, Why) {
        let sound: Vec<f32> = sound.iter().map(|x| f32::from(*x) / 32_768.0).collect();
        let (mut heard, mut written) = self.listen(&sound, SILENCE);
        if !written.is_right {
            tracing::debug!("Whisper did not come to an end; once more with more silence");
            (heard, written) = self.listen(&sound, MORE_SILENCE);
        }
        let plain = self.text(&written.pieces);
        let mut why = Why { plain, fits: None };
        if has_name(&why.plain).is_none() {
            let (call, name, like_it) = self.call(&heard);
            why.fits = Some((name, like_it));
            tracing::debug!("the name fits by {name:.1}, and what sounds like it by {like_it:.1}");
            if is_the_name(name, like_it) {
                written = Written {
                    no_speech: written.no_speech,
                    ..self.write_down(&heard, call, seconds(&sound))
                };
            }
        }
        let said = Said {
            text: self.text(&written.pieces).trim().to_owned(),
            sure: written.sure,
            no_speech: written.no_speech,
        };
        (said, why)
    }

    fn listen(&self, sound: &[f32], silence: usize) -> (Heard, Written) {
        let looks = ((sound.len() + silence) / STEP).min(self.net.longest());
        let heard = self.net.hear(&self.bands.of(sound, looks));
        let written = self.write_down(&heard, &[], seconds(sound));
        (heard, written)
    }

    fn text(&self, pieces: &[usize]) -> String {
        let bytes = pieces
            .iter()
            .flat_map(|piece| self.words.pieces[*piece].iter().copied());
        String::from_utf8_lossy(&bytes.collect::<Vec<u8>>()).into_owned()
    }

    /// The call that fits the beginning best, how well, and how well what sounds like it does.
    fn call(&self, heard: &Heard) -> (&[usize], f32, f32) {
        let best = |names: &'_ [Vec<usize>]| {
            let fits = names.iter().enumerate().map(|(i, name)| (i, self.fits(heard, name)));
            fits.max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, f32::MIN))
        };
        let (call, fits) = best(&self.signs.calls);
        (&self.signs.calls[call], fits, best(&self.signs.like_it).1)
    }

    /// How well a text fits the beginning of the sound (the logarithm of its share).
    fn fits(&self, heard: &Heard, text: &[usize]) -> f32 {
        let all = [&self.signs.begin[..], text].concat();
        let before: Vec<usize> = (self.signs.begin.len() - 1..all.len() - 1).collect();
        let fits = self.net.begin(heard).after(&all, &before);
        let fit = |(mut fit, piece): (Vec<f32>, &usize)| {
            self.without(&mut fit, false);
            share(&fit, *piece).max(1e-12).ln()
        };
        fits.into_iter().zip(text).map(fit).sum()
    }

    /// Takes away what is never written.
    fn without(&self, fit: &mut [f32], is_first: bool) {
        self.signs.never.iter().for_each(|no| fit[*no] = f32::MIN);
        if is_first {
            self.signs.not_first.iter().for_each(|no| fit[*no] = f32::MIN);
            fit[self.signs.times..].fill(f32::MIN);
        }
    }

    /// `text`: how it begins, when that is known.
    fn write_down(&self, heard: &Heard, text: &[usize], seconds: f32) -> Written {
        /// So much earlier than the sound a text may end.
        const END: f32 = 1.0;
        let signs = &self.signs;
        let begin = [&signs.begin[..], text].concat();
        let mut writing = self.net.begin(heard);
        // Nobody says more than eight pieces a second.
        let most = (10 + (seconds * 8.0) as usize).min(self.net.most() - begin.len());
        // Whether anybody speaks is asked where a text begins.
        let mut fits = writing.after(&begin, &[0, begin.len() - 1]);
        let (mut fit, first) = (fits.pop().unwrap_or_default(), fits.pop().unwrap_or_default());
        let (mut pieces, mut sure, mut is_right) = (text.to_vec(), 0.0, false);
        // A sign for the time may come between them, and takes two places.
        for _ in 0..most / 2 * 2 {
            if writing.places() + 2 > self.net.most() {
                break;
            }
            self.without(&mut fit, pieces.is_empty());
            let (best, is_time, one) = next(&fit, signs.times);
            sure += one.max(1e-10).ln();
            let ends = best.saturating_sub(signs.times) as f32 * 0.02;
            if best == signs.end || (is_time && ends + END >= seconds) {
                is_right = true;
                break;
            }
            if is_time {
                // A pause between two sentences: the next one begins.
                fit = writing.after(&[best, best], &[1]).pop().unwrap_or_default();
                fit[signs.times..].fill(f32::MIN);
                continue;
            }
            pieces.push(best);
            if let Some(keep) = repeats(&pieces) {
                pieces.truncate(keep);
                is_right = true;
                break;
            }
            fit = writing.after(&[best], &[0]).pop().unwrap_or_default();
        }
        Written {
            sure: sure / (pieces.len() + 1) as f32,
            no_speech: signs.no_speech.map_or(0.0, |sign| share(&first, sign)),
            pieces,
            is_right,
        }
    }
}

/// A text as it came.
struct Written {
    pieces: Vec<usize>,
    sure: f32,
    no_speech: f32,
    /// It came to an end by itself.
    is_right: bool,
}

fn seconds(sound: &[f32]) -> f32 {
    sound.len() as f32 / RATE as f32
}

/// What comes next, whether it is a time, and its share of all. The times count together:
/// Whisper often knows that a sentence is over, and not to the last 20 ms when.
fn next(fit: &[f32], times: usize) -> (usize, bool, f32) {
    let mut shares = fit.to_vec();
    let top = fit.iter().copied().fold(f32::MIN, f32::max);
    shares.iter_mut().for_each(|x| *x = (*x - top).exp());
    let all: f32 = shares.iter().sum();
    let best = |from: std::ops::Range<usize>| from.max_by(|a, b| shares[*a].total_cmp(&shares[*b])).unwrap_or(0);
    let (word, time) = (best(0..times), best(times..shares.len()));
    let together: f32 = shares[times..].iter().sum();
    if together > shares[word] {
        (time, true, together / all)
    } else {
        (word, false, shares[word] / all)
    }
}

/// Of all that could come, the share of one.
fn share(fit: &[f32], of: usize) -> f32 {
    let top = fit.iter().copied().fold(f32::MIN, f32::max);
    (fit[of] - top).exp() / fit.iter().map(|x| (x - top).exp()).sum::<f32>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_again_is_kept_once() {
        for (text, keep) in [
            (&[1, 2, 3][..], None),
            (&[7, 7, 7, 7], None),
            (&[7, 7, 7, 7, 7], Some(1)),
            (&[9, 1, 2, 3, 1, 2, 3], None),
            (&[9, 1, 2, 3, 1, 2, 3, 1, 2, 3], Some(4)),
            (&[1, 2, 3, 4, 5, 6, 1, 2, 3, 4, 5, 6], Some(6)),
            (&[1, 2, 3, 4, 5, 6, 1, 2, 3, 4, 5, 7], None),
        ] {
            assert_eq!(repeats(text), keep, "{text:?}");
        }
    }

    /// The numbers are of real recordings, and "Javascript can open files" of a computer voice.
    #[test]
    fn what_is_taken_for_the_name() {
        assert!(is_the_name(-3.7, -3.5), "a call that was written as \"Chavez\"");
        assert!(is_the_name(-6.4, -7.5), "a call like nothing else");
        assert!(!is_the_name(-13.4, -11.6), "the closest of 810 ordinary recordings");
        assert!(!is_the_name(-4.0, -0.7), "\"Travis\" fits much better");
        assert!(!is_the_name(-7.5, -9.0), "nothing fits");
    }

    /// A time counts when all of them together are likelier than the best word.
    #[test]
    fn a_time_or_a_word() {
        let ln = |x: f32| x.ln();
        assert!(next(&[ln(0.3), ln(0.3), ln(0.2), ln(0.2)], 2).1);
        let (at, is_time, share) = next(&[ln(0.1), ln(0.6), ln(0.2), ln(0.1)], 2);
        assert!((at, is_time) == (1, false) && (share - 0.6).abs() < 1e-5);
    }

    #[test]
    fn silence_is_no_speech() {
        let said = |text: &str, sure, no_speech| Said {
            text: text.into(),
            sure,
            no_speech,
        };
        assert!(said("Hello.", -0.3, 0.9).is_speech());
        assert!(said("Hello.", -1.5, 0.1).is_speech());
        assert!(!said("Thank you.", -1.5, 0.9).is_speech());
        assert!(!said("", 0.0, 0.0).is_speech());
    }
}
