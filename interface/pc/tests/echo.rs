//! JARVIS's own voice is taken out of the sound of the microphone. The echo is
//! calculated here: no loudspeaker, no microphone.
#![cfg(windows)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use jarvis_pc::microphone::{RATE, loudness, without_echo};
use jarvis_pc::stopword::{Came, Listener, To};

const PHRASES: [&str; 3] = ["Jarvis stop", "stop Jarvis", "Jarvis be quiet"];
const SECOND: usize = RATE as usize;
const OWN: [&str; 6] = [
    "JARVIS version 2 is online, sir.",
    "Sir, the Sun is the largest and most massive object in our solar system, located about 93 million miles from Earth with a diameter of roughly 865,000 miles.",
    "Sir, the Moon has a radius of about 1,080 miles and sits at an average distance of roughly a quarter of a million miles from Earth.",
    "I am JARVIS, your virtual assistant, sir! How can I help you today?",
    "The bus stop is near the service station, and the garage is just beside it.",
    "It looks like your message got cut off. What would you like me to tell you about, sir?",
];

/// Windows' voice says it: the samples, at our rate.
fn said(text: &str) -> Vec<i16> {
    let wav = jarvis_pc::speak::make(text).unwrap();
    let at = |i: usize| u32::from_le_bytes(wav[i..i + 4].try_into().unwrap()) as usize;
    let (mut i, mut rate) = (12, 0);
    while &wav[i..i + 4] != b"data" {
        if &wav[i..i + 4] == b"fmt " {
            assert_eq!((wav[i + 10], wav[i + 22]), (1, 16), "one channel, 16 bit");
            rate = at(i + 12);
        }
        i += 8 + at(i + 4);
    }
    let all: Vec<f32> = wav[i + 8..]
        .chunks_exact(2)
        .map(|two| f32::from(i16::from_le_bytes([two[0], two[1]])))
        .collect();
    // Between two samples on a straight line.
    let count = all.len() * SECOND / rate;
    (0..count)
        .map(|i| {
            let at = i as f32 * rate as f32 / RATE as f32;
            let (a, part) = (at as usize, at.fract());
            let b = all.get(a + 1).copied().unwrap_or(0.0);
            (all[a] * (1.0 - part) + b * part) as i16
        })
        .collect()
}

/// How the microphone hears `played`: later, back from the walls, a little bent by a
/// small loudspeaker, `loud` times as loud, and with the noise of a room.
fn echo(played: &[i16], loud: f32) -> Vec<f32> {
    let bent: Vec<f32> = played
        .iter()
        .map(|one| (f32::from(*one) / 20_000.0).tanh() * 20_000.0)
        .collect();
    let mut seed = 7_u32;
    (0..played.len())
        .map(|i| {
            let back = |ms: usize, much: f32| i.checked_sub(ms * SECOND / 1_000).map_or(0.0, |i| bent[i] * much);
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as f32 / 65_536.0 * 60.0 - 30.0;
            (back(35, 1.0) + back(52, 0.5) + back(71, -0.35) + back(96, 0.2) + back(140, 0.1)) * loud + noise
        })
        .collect()
}

fn with(heard: &[f32], order: &[i16], at: usize) -> Vec<i16> {
    let said = |i: usize| {
        i.checked_sub(at)
            .and_then(|i| order.get(i))
            .map_or(0.0, |one| f32::from(*one))
    };
    heard
        .iter()
        .enumerate()
        .map(|(i, one)| (one + said(i)) as i16)
        .collect()
}

/// The best orders in it: how sure, its least sure word, and the second it began.
fn orders(sound: &[i16]) -> Vec<(f32, i8, f32)> {
    let mut all = Vec::new();
    let quiet = vec![0; SECOND * 3 / 10];
    for at in (0..sound.len()).step_by(SECOND * 3 / 10) {
        let piece = &sound[at..(at + SECOND * 14 / 10).min(sound.len())];
        let piece = [&quiet[..], piece, &quiet[..]].concat();
        let begun = Instant::now();
        let listener = Listener::new(&PHRASES, To::Sound(&piece)).unwrap();
        listener.listen(true).unwrap();
        while begun.elapsed() < Duration::from_secs(10) {
            match listener.wait(500).unwrap() {
                Came::Phrase { weakest, engine, .. } => all.push((engine, weakest, at as f32 / RATE as f32)),
                Came::End => break,
                Came::Nothing => {}
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.truncate(4);
    all
}

#[test]
fn measure() {
    let mut table = String::new();
    let order = said("Jarvis, stop.");
    let _ = writeln!(table, "MEASURE the order alone: {:.2?}", orders(&order));
    for text in OWN {
        let played = said(text);
        for loud in [0.3, 1.0, 2.0] {
            let echo = echo(&played, loud);
            let heard = with(&echo, &[], 0);
            let begun = Instant::now();
            let clean = without_echo(&heard, &played);
            let ms = begun.elapsed().as_millis();
            let Ok(clean) = clean else {
                panic!("MEASURE {:?}\n{table}", clean.err());
            };
            // After the first second, in which it learns the room.
            let later = |sound: &[i16]| loudness(&sound[SECOND.min(sound.len())..]);
            let _ = writeln!(
                table,
                "MEASURE {text:.24} x{loud} alone: {} of {} samples in {ms} ms, loud {:.4} -> {:.4}, orders {:.2?}",
                clean.len(),
                heard.len(),
                later(&heard),
                later(&clean),
                orders(&clean)
            );
            for at in [0.8, 1.6, 4.0] {
                let at = (at * RATE as f32) as usize;
                if at + order.len() > played.len() {
                    continue;
                }
                let heard = with(&echo, &order, at);
                let clean = without_echo(&heard, &played).unwrap();
                let _ = writeln!(
                    table,
                    "MEASURE {text:.24} x{loud} order at {:.1}: as heard {:.2?}, clean {:.2?}",
                    at as f32 / RATE as f32,
                    orders(&heard),
                    orders(&clean)
                );
            }
        }
    }
    panic!("the measurement:\n{table}");
}
