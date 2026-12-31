//! `jarvis-brain microphone`: tries on this PC whether JARVIS can hear the owner while
//! he speaks himself. No sound is kept, and none leaves the PC.

use std::time::{Duration, Instant};

use jarvis_pc::microphone::{Microphone, RATE, Without, loudness};
use jarvis_pc::stopword::{Found, find};
use jarvis_pc::{Read, speak};
use jarvis_voice::stopword::{Last, PHRASES, is_order};

const SPEECH: &str = "Good evening. This is a try of the microphone. The sun is the largest thing in our solar \
     system. It is about ninety three million miles away, and its light needs eight minutes for the way to us. The \
     moon is much nearer, and light needs only a little more than a second for it.";
const STEP: Duration = Duration::from_millis(300);
/// In so long a time Windows has learned how the room sounds.
const LEARNS: usize = RATE as usize * 2;

/// What was heard while JARVIS said it, and the orders in it with their second.
struct Heard {
    sound: Vec<i16>,
    orders: Vec<(f32, Found)>,
}

fn while_he_speaks(speech: &[u8], seconds: f32, without: Without, tell: &mut dyn FnMut(String)) -> Read<Heard> {
    let microphone = Microphone::open(without)?;
    speak::play(speech.to_vec())?;
    let begun = Instant::now();
    let (mut sound, mut orders, mut last) = (Vec::new(), Vec::new(), Last::default());
    while begun.elapsed().as_secs_f32() < seconds {
        let new = microphone.hear(STEP)?;
        sound.extend_from_slice(&new);
        if without == Without::Noise || new.is_empty() {
            continue;
        }
        if let Some(found) = find(&PHRASES, last.and(&new))? {
            let at = begun.elapsed().as_secs_f32();
            let is = if is_order(Some(found)) {
                "\"Jarvis, stop\""
            } else {
                "not sure"
            };
            tell(format!(
                "   {at:4.1} s: {is} ({:.2}, weakest word {})",
                found.engine, found.weakest
            ));
            orders.push((at, found));
        }
    }
    speak::hush();
    Ok(Heard { sound, orders })
}

/// So long does a WAV of Windows' voice play.
fn seconds(wav: &[u8]) -> f32 {
    let rate = wav
        .get(28..32)
        .and_then(|four| four.try_into().ok())
        .map_or(1, u32::from_le_bytes);
    wav.len() as f32 / rate.max(1) as f32
}

/// What the numbers mean for the owner.
fn verdict(room: f64, plain: f64, clean: f64) -> String {
    if plain < room * 1.5 {
        return "The microphone hardly hears JARVIS. Is the loudspeaker on?".into();
    }
    let times = plain / clean.max(1e-6);
    let word = if times >= 10.0 {
        "good"
    } else if times >= 4.0 {
        "perhaps enough"
    } else {
        "not enough"
    };
    format!("JARVIS's voice is {times:.0} times quieter for him now: {word}.")
}

pub fn hear(tell: &mut dyn FnMut(String)) -> Read<()> {
    let speech = speak::make(SPEECH)?;
    let long = seconds(&speech);
    tell(format!(
        "Set the loudspeaker as loud as always. It takes {:.0} seconds.",
        long * 3.0 + 6.0
    ));
    tell("1. Please be quiet now.".into());
    let quiet = Microphone::open(Without::Noise)?;
    let mut room = Vec::new();
    for _ in 0..7 {
        room.extend(quiet.hear(STEP)?);
    }
    drop(quiet);
    if room.is_empty() {
        tell("   No sound came from the microphone. Windows' settings: Privacy, Microphone.".into());
    }
    let plain = while_he_speaks(&speech, long, Without::Noise, tell)?;
    tell("2. Still quiet, please: the same without JARVIS's voice.".into());
    let clean = while_he_speaks(&speech, long, Without::Echo, tell)?;
    let later = |sound: &[i16]| loudness(sound.get(LEARNS..).unwrap_or_default());
    let numbers = (loudness(&room), later(&plain.sound), later(&clean.sound));
    tell(format!(
        "   room {:.4}, JARVIS as heard {:.4}, taken out {:.4} ({} and {} samples)",
        numbers.0,
        numbers.1,
        numbers.2,
        plain.sound.len(),
        clean.sound.len()
    ));
    tell(format!("   {}", verdict(numbers.0, numbers.1, numbers.2)));
    let wrong = clean.orders.iter().filter(|(_, found)| is_order(Some(*found))).count();
    tell(format!("   He would have stopped himself {wrong} times (right is 0)."));
    tell("3. Now say \"Jarvis, stop\" three times while he speaks, with a pause after each.".into());
    let owner = while_he_speaks(&speech, long, Without::Echo, tell)?;
    let orders = owner.orders.iter().filter(|(_, found)| is_order(Some(*found))).count();
    tell(format!(
        "   Loudness with you {:.4}. \"Jarvis, stop\" was found in {orders} pieces (one order can be in several).",
        later(&owner.sound)
    ));
    tell("Done. No sound was kept.".into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::verdict;

    #[test]
    fn it_says_what_the_numbers_mean() {
        assert!(verdict(0.002, 0.002, 0.002).contains("hardly hears"));
        assert!(verdict(0.002, 0.05, 0.003).ends_with("17 times quieter for him now: good."));
        assert!(verdict(0.002, 0.05, 0.01).ends_with("5 times quieter for him now: perhaps enough."));
        assert!(verdict(0.002, 0.05, 0.04).ends_with("1 times quieter for him now: not enough."));
    }
}
