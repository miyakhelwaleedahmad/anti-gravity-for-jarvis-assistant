//! JARVIS's own voice is taken out of the sound of the microphone. The echo is
//! calculated here: no loudspeaker, no microphone.
#![cfg(windows)]

use std::fmt::Write as _;

use jarvis_pc::microphone::Set::{Number, Yes};
use jarvis_pc::microphone::{RATE, Set, loudness, with_settings};
use jarvis_pc::stopword::{Found, find};
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::core::HSTRING;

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
fn said(text: &str, voice: usize) -> Vec<i16> {
    let speaker = SpeechSynthesizer::new().unwrap();
    let all = SpeechSynthesizer::AllVoices().unwrap();
    speaker.SetVoice(&all.GetAt(voice as u32).unwrap()).unwrap();
    let spoken = speaker
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))
        .unwrap()
        .join()
        .unwrap();
    let size = spoken.Size().unwrap() as u32;
    let read = DataReader::CreateDataReader(&spoken.GetInputStreamAt(0).unwrap()).unwrap();
    read.LoadAsync(size).unwrap().join().unwrap();
    let mut wav = vec![0; size as usize];
    read.ReadBytes(&mut wav).unwrap();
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

/// The best order near this place.
fn order_in(sound: &[i16], at: usize) -> Option<Found> {
    let step = SECOND * 3 / 10;
    let mut best: Option<Found> = None;
    for from in (at.saturating_sub(step * 2)..=at + step).step_by(step / 2) {
        let piece = &sound[from.min(sound.len())..(from + SECOND * 14 / 10).min(sound.len())];
        if let Some(found) = find(&PHRASES, piece).unwrap() {
            let better = |old: Found| (found.weakest, found.engine) > (old.weakest, old.engine);
            if best.is_none_or(better) {
                best = Some(found);
            }
        }
    }
    best
}

#[test]
fn measure() {
    let mut table = String::new();
    let all = SpeechSynthesizer::AllVoices().unwrap();
    let voices = all.Size().unwrap() as usize;
    for voice in 0..voices {
        let _ = writeln!(
            table,
            "MEASURE voice {voice}: {}",
            all.GetAt(voice as u32).unwrap().DisplayName().unwrap()
        );
    }
    // 5 feature mode; 8 noise suppression; 10 echo suppression; 12 center clip; 13 noise fill; 7 length.
    let plain = [(5, Yes(true)), (12, Yes(false)), (13, Yes(false))];
    let ways: [(&str, Vec<(u32, Set)>); 6] = [
        ("usual", vec![]),
        ("no clip", plain.to_vec()),
        ("no clip, no NS", [&plain[..], &[(8, Number(0))]].concat()),
        (
            "no clip, no NS, AES 1",
            [&plain[..], &[(8, Number(0)), (10, Number(1))]].concat(),
        ),
        (
            "no clip, no NS, 128 ms",
            [&plain[..], &[(8, Number(0)), (7, Number(128))]].concat(),
        ),
        (
            "no clip, no NS, 512 ms",
            [&plain[..], &[(8, Number(0)), (7, Number(512))]].concat(),
        ),
    ];
    for other in 0..voices.min(3) {
        let order = said("Jarvis, stop.", other);
        let _ = writeln!(
            table,
            "MEASURE == the order in voice {other}, alone: {:?}",
            order_in(&order, 0)
        );
        for (name, settings) in &ways {
            for loud in [0.3, 1.0, 2.0] {
                let (mut left, mut good, mut count, mut own, mut seen) = (0.0, 0, 0, 0, String::new());
                for text in [OWN[1], OWN[2], OWN[5]] {
                    let played = said(text, 0);
                    let echo = echo(&played, loud);
                    let heard = with(&echo, &[], 0);
                    let clean = with_settings(&heard, &played, settings).unwrap();
                    left += loudness(&heard[SECOND..]) / loudness(&clean[SECOND..]).max(1e-6) / 3.0;
                    for at in [1.0, 1.8, 3.6] {
                        let at = (at * RATE as f32) as usize;
                        let is = |found: Option<Found>| found.is_some_and(|f| f.weakest >= 0 && f.engine >= 0.8);
                        own += usize::from(is(order_in(&clean, at)));
                        let clean = with_settings(&with(&echo, &order, at), &played, settings).unwrap();
                        let found = order_in(&clean, at);
                        count += 1;
                        good += usize::from(is(found));
                        let _ = write!(
                            seen,
                            " {}",
                            found.map_or("-".into(), |f| format!("{:.2}/{}", f.engine, f.weakest))
                        );
                    }
                }
                let _ = writeln!(
                    table,
                    "MEASURE {name:<24} x{loud}: {left:.0} times quieter, understood {good} of {count}, wrong {own}:{seen}"
                );
            }
        }
    }
    panic!("the measurement:\n{table}");
}
