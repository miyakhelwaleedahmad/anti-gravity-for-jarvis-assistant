//! JARVIS's own voice is taken out of the sound of the microphone. The echo is
//! calculated here: no loudspeaker, no microphone.
#![cfg(windows)]

use jarvis_pc::microphone::{RATE, loudness, without_echo};
use jarvis_pc::stopword::find;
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

/// Every sure order in it, with the second its piece began, as the brain looks for it.
fn orders(sound: &[i16]) -> Vec<f32> {
    let mut all = Vec::new();
    for at in (0..sound.len()).step_by(SECOND * 3 / 10) {
        let piece = &sound[at..(at + SECOND * 14 / 10).min(sound.len())];
        if find(&PHRASES, piece).unwrap().is_some_and(|found| found.is_sure()) {
            all.push(at as f32 / RATE as f32);
        }
    }
    all
}

/// The words of a crash, past the test's own keeping of what is printed.
fn loud(text: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "MEASURE {text}");
}

fn words_of_a_crash() {
    std::panic::set_hook(Box::new(|info| {
        loud(&info.to_string().replace('\n', " | "));
        loud(&std::backtrace::Backtrace::force_capture().to_string());
    }));
}

/// One after the other, in one thread, and the recogniser in several threads.
#[test]
fn a_the_parts_alone() {
    words_of_a_crash();
    let (order, played) = (said("Jarvis, stop.", 1), said(OWN[0], 0));
    loud("said");
    for i in 0..3 {
        let clean = without_echo(&with(&echo(&played, 1.0), &[], 0), &played).unwrap();
        loud(&format!("one thread {i}: {} orders", orders(&clean).len()));
    }
    std::thread::scope(|scope| {
        for i in 0..6 {
            let (order, played) = (&order, &played);
            scope.spawn(move || {
                let clean = without_echo(&with(&echo(played, 1.0), &[], 0), played).unwrap();
                loud(&format!("echo in thread {i}: {}", clean.len()));
                loud(&format!("find in thread {i}: {}", orders(order).len()));
            });
        }
    });
    loud("the parts are done");
}

/// One sentence of JARVIS each, at once. The order is said by another voice, as the owner is.
#[test]
fn the_owner_is_heard_while_jarvis_speaks_and_jarvis_is_not() {
    words_of_a_crash();
    let order = said("Jarvis, stop.", 1);
    assert!(!orders(&order).is_empty(), "the order alone");
    let one = |text: &str| {
        let played = said(text, 0);
        loud(&format!("said {text}"));
        let (mut told, mut understood, mut tries) = (Vec::new(), 0, 0);
        for loud in [0.3, 1.0] {
            let echo = echo(&played, loud);
            let heard = with(&echo, &[], 0);
            let clean = without_echo(&heard, &played).unwrap();
            let quieter = loudness(&heard[SECOND..]) / loudness(&clean[SECOND..]);
            let wrong = orders(&clean);
            told.push(format!("x{loud}: {quieter:.1} times quieter, false orders {wrong:?}"));
            self::loud(&format!("{text}: {told:?}"));
            assert!(quieter > 3.0 && wrong.is_empty(), "{text}: {told:?}");
            // After a moment, in which Windows learns the room.
            for at in [1.8, 3.6] {
                let at = (at * RATE as f32) as usize;
                if at + order.len() < played.len() {
                    let clean = without_echo(&with(&echo, &order, at), &played).unwrap();
                    tries += 1;
                    understood += usize::from(!orders(&clean).is_empty());
                }
            }
        }
        (understood, tries, told)
    };
    let all: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = OWN.iter().map(|text| scope.spawn(|| one(text))).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let (understood, tries) = all.iter().fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
    loud(&format!("understood {understood} of {tries}: {all:?}"));
    assert!(
        tries >= 16 && understood * 4 >= tries * 3,
        "understood {understood} of {tries}"
    );
}
