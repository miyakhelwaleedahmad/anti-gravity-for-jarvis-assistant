//! `jarvis-brain listen`: what JARVIS hears without Python, on this PC and with the owner's
//! own voice, and how long it takes. It only writes it here: nothing is done with the words,
//! no sound is kept, and none leaves the PC.

use std::time::{Duration, Instant};

use jarvis_base::settings::Settings;
use jarvis_pc::speak;
use jarvis_voice::ears::{Opens as _, Windows};
use jarvis_voice::name::{command, has_name};
use jarvis_voice::phrases::{Phrases, level};
use jarvis_voice::whisper::{RATE, Whisper, samples};

const TRY: &str = "Jarvis, what time is it?";
const LONG: Duration = Duration::from_secs(90);
/// As long as JARVIS waits himself.
const PAUSE: Duration = Duration::from_millis(1_200);
const LONGEST: Duration = Duration::from_secs(8);

fn one(whisper: &Whisper, sound: &[i16]) -> String {
    let begun = Instant::now();
    let said = whisper.understand(sound);
    let took = begun.elapsed().as_secs_f32();
    let times = format!(
        "{:.1} s of sound in {took:.1} s, loudness {:.0}",
        sound.len() as f32 / RATE as f32,
        level(sound)
    );
    if !said.is_speech() {
        return format!("nothing that is speech ({times})");
    }
    let is = match has_name(&said.text) {
        None => "without \"Jarvis\", so he would do nothing".to_owned(),
        Some(name) => match command(&said.text, name) {
            none if none.is_empty() => "his name alone".to_owned(),
            words => format!("for him: {words}"),
        },
    };
    format!("\"{}\" - {is} ({times})", said.text)
}

/// # Errors
/// The model is not there, or there is no microphone.
pub fn listen(settings: &Settings, tell: &mut dyn FnMut(String)) -> Result<(), String> {
    let begun = Instant::now();
    let whisper = Whisper::load(settings)?;
    tell(format!(
        "Whisper is ready after {:.1} s.",
        begun.elapsed().as_secs_f32()
    ));
    match speak::make(TRY)
        .map_err(|why| why.to_string())
        .and_then(|wav| samples(&wav))
    {
        Ok(sound) => tell(format!("Windows' voice says \"{TRY}\"\n   {}", one(&whisper, &sound))),
        Err(why) => tell(format!("Windows' voice cannot be tried: {why}")),
    }
    let microphone = Windows.open()?;
    tell(format!(
        "Now you. Say \"Jarvis, what time is it?\" and anything else, for {} seconds. Ctrl+C ends it.",
        LONG.as_secs()
    ));
    let mut phrases = Phrases::new(PAUSE, LONGEST);
    let (begun, mut heard) = (Instant::now(), 0);
    while begun.elapsed() < LONG {
        for sound in phrases.take(&microphone.hear()?) {
            heard += 1;
            tell(format!("{heard:2}. {}", one(&whisper, &sound)));
        }
    }
    tell(format!("The end: {heard} times somebody spoke."));
    Ok(())
}
