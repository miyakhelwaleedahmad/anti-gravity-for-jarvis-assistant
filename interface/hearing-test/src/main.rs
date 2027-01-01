//! Tries JARVIS's hearing in Rust with the owner's own voice.
//!
//! ```text
//! jarvis-hearing-test            20 sentences, one at a time
//! jarvis-hearing-test again      the same sounds once more, without speaking
//! jarvis-hearing-test listen 5   whether ordinary talk wakes JARVIS, for 5 minutes
//! ```
//!
//! It is a program of its own. It does not start JARVIS or talk to him, it opens nothing, and
//! it does not read `.env`. There is no code for the internet in what it calls. The microphone
//! is on only while it runs.

mod ask;
mod kept;
mod microphone;
mod score;
mod sentences;

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use jarvis_base::settings::Settings;
use jarvis_voice::ears::Windows;
use jarvis_voice::whisper::Whisper;

use kept::{Kept, Try};
use microphone::Hearing;
use score::{Heard, Score};
use sentences::SENTENCES;

/// Whoever closed the window reads no more.
macro_rules! say {
    ($($what:tt)*) => {{
        let mut out = std::io::stdout();
        let _ = writeln!(out, $($what)*).and_then(|()| out.flush());
    }};
}

const MOST_MINUTES: u64 = 60;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let done = match words[..] {
        [] => twenty(),
        ["again"] => again(),
        ["listen"] => ordinary_talk(5),
        ["listen", minutes] if minutes.parse().is_ok_and(|n| (1..=MOST_MINUTES).contains(&n)) => {
            ordinary_talk(minutes.parse().unwrap_or(1))
        }
        _ => {
            say!("jarvis-hearing-test            20 sentences, one at a time");
            say!("jarvis-hearing-test again      the same sounds once more, without speaking");
            say!(
                "jarvis-hearing-test listen 5   whether ordinary talk wakes JARVIS, for 5 minutes (1 to {MOST_MINUTES})"
            );
            return ExitCode::FAILURE;
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            say!("It does not work on this PC: {why}");
            ExitCode::FAILURE
        }
    }
}

fn whisper() -> Result<Whisper, String> {
    let begun = Instant::now();
    let model = std::env::var("JARVIS_STT_MODEL_DIR").unwrap_or_default();
    let whisper = Whisper::load(&Settings::of([("JARVIS_STT_MODEL_DIR", model)]))?;
    say!("Whisper is ready after {:.1} s.", begun.elapsed().as_secs_f32());
    Ok(whisper)
}

/// What the owner types, line by line.
fn keys() -> Receiver<String> {
    let (to, keys) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            if line.map_or(true, |line| to.send(line.trim().to_lowercase()).is_err()) {
                return;
            }
        }
    });
    keys
}

fn twenty() -> Result<(), String> {
    let kept = Kept::here()?;
    let whisper = whisper()?;
    let mut hearing = Hearing::begin(Windows)?;
    let keys = keys();
    say!("Please be quiet for three seconds.");
    hearing.learn_the_room()?;
    say!("The room has a loudness of {:.0}.", hearing.room());
    let mut own = kept.begin(&SENTENCES)?;
    say!(
        "{} sentences come, one at a time. Speak as you always speak to JARVIS.",
        SENTENCES.len()
    );
    say!("The sounds stay on this PC, in {}", own.folder().display());
    let understand = |sentence: &str, sound: Option<&[i16]>| Heard::of(&whisper, sentence, sound);
    let asked = ask::Asks {
        sentences: &SENTENCES,
        keys: &keys,
        understand: &understand,
        tell: &|line| say!("{line}"),
    };
    let score = asked.all(&mut hearing, &mut own)?;
    drop(hearing);
    say!("");
    say!("The microphone is off.");
    score.tell(&SENTENCES).iter().for_each(|line| say!("{line}"));
    Ok(())
}

fn again() -> Result<(), String> {
    let own: Try = Kept::here()?.last()?;
    let whisper = whisper()?;
    say!("The sounds in {}", own.folder().display());
    let mut score = Score::default();
    let sentences = own.sentences()?;
    for (at, file) in own.files()? {
        let Some(sentence) = sentences.get(at) else { continue };
        let heard = Heard::of(&whisper, sentence, Some(&kept::read(&file)?));
        say!("{:2}   {sentence}", at + 1);
        heard.tell().iter().for_each(|line| say!("   {line}"));
        score.add(at, heard);
    }
    let sentences: Vec<&str> = sentences.iter().map(String::as_str).collect();
    score.tell(&sentences).iter().for_each(|line| say!("{line}"));
    Ok(())
}

/// Nobody calls JARVIS in this time, so every time he wakes is a wrong one. No sound is kept,
/// and only the words that woke him are shown.
fn ordinary_talk(minutes: u64) -> Result<(), String> {
    let whisper = whisper()?;
    let mut hearing = Hearing::begin(Windows)?;
    say!("Please be quiet for three seconds.");
    hearing.learn_the_room()?;
    say!("Now talk as always for {minutes} minutes, or let the TV run. Do NOT say \"Jarvis\". Ctrl+C ends it.");
    say!("No sound is kept. Words are shown only when they wake him.");
    let (begun, mut phrases, mut wrong) = (Instant::now(), 0, 0);
    let end = Duration::from_secs(minutes * 60);
    while let Some(left) = end.checked_sub(begun.elapsed()).filter(|left| !left.is_zero()) {
        let Some(sound) = hearing.sentence(left)? else { continue };
        let heard = Heard::of(&whisper, "", Some(&sound));
        phrases += 1;
        if heard.woke {
            wrong += 1;
            heard.tell().iter().for_each(|line| say!("   {line}"));
        }
    }
    drop(hearing);
    say!("The microphone is off. {phrases} times somebody spoke, and {wrong} times it woke JARVIS by mistake.");
    Ok(())
}

/// `%LOCALAPPDATA%\JARVIS\voice-try`.
fn usual_folder() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA").filter(|folder| !folder.is_empty());
    let local = local.ok_or("Windows does not say where its LOCALAPPDATA folder is")?;
    Ok(PathBuf::from(local).join("JARVIS").join("voice-try"))
}
