//! A measurement, never merged: what Windows takes for "Jarvis, stop".
#![cfg(windows)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use jarvis_pc::stopword::{Against, Came, Listener};

const PHRASES: [&str; 3] = ["Jarvis stop", "stop Jarvis", "Jarvis be quiet"];
const OTHERS: [&str; 14] = [
    "Jarvis",
    "Jarvis version two is online sir",
    "Jarvis version",
    "Jarvis is",
    "Jarvis the",
    "I am Jarvis",
    "stopped sir",
    "stop",
    "sir",
    "sir the",
    "the",
    "is the",
    "of the",
    "and a",
];
const OWN: [&str; 9] = [
    "JARVIS version 2 is online, sir.",
    "Sir, the Sun is the largest and most massive object in our solar system, located about 93 million miles from Earth with a diameter of roughly 865,000 miles.",
    "Sir, the Moon has a radius of about 1,080 miles and sits at an average distance of roughly a quarter of a million miles from Earth.",
    "I am JARVIS, your virtual assistant, sir! How can I help you today?",
    "Stopped, sir.",
    "I can't close myself by voice, sir. Close my window or press Ctrl+C.",
    "Notepad has been closed, sir.",
    "The bus stop is near the service station, and the garage is just beside it.",
    "It looks like your message got cut off. What would you like me to tell you about, sir?",
];

/// Where the sound begins in a WAV, and how many bytes a second it has.
fn sound(wav: &[u8]) -> (usize, usize) {
    let at = |i: usize| u32::from_le_bytes(wav[i..i + 4].try_into().unwrap()) as usize;
    let (mut i, mut second) = (12, 0);
    loop {
        if &wav[i..i + 4] == b"fmt " {
            assert_eq!(wav[i + 22], 16, "16 bit");
            second = at(i + 16);
        }
        if &wav[i..i + 4] == b"data" {
            return (i + 8, second);
        }
        i += 8 + at(i + 4);
    }
}

/// `order` said into `own`, which is played `loud` times as loud.
fn mixed(own: &[u8], order: &[u8], loud: f32) -> Vec<u8> {
    let ((a, second), (b, _)) = (sound(own), sound(order));
    let start = a + (second * 3 / 2) / 4 * 4;
    let mut all = own.to_vec();
    for i in (a..all.len() - 1).step_by(2) {
        let of = |from: &[u8], i: usize| {
            from.get(i..i + 2)
                .map_or(0.0, |s| f32::from(i16::from_le_bytes([s[0], s[1]])))
        };
        let said = if i >= start { of(order, b + i - start) } else { 0.0 };
        let value = (of(own, i) * loud + said).clamp(-32_768.0, 32_767.0) as i16;
        all[i..i + 2].copy_from_slice(&value.to_le_bytes());
    }
    all
}

/// The best "how sure" of an order in this sound, and its least sure word.
fn best(wav: &[u8], against: Against) -> Option<(f32, i8)> {
    let file = std::env::temp_dir().join(format!("stopword-measure-{}.wav", std::process::id()));
    std::fs::write(&file, wav).unwrap();
    let begun = Instant::now();
    let listener = Listener::new(&PHRASES, against, Some(&file)).unwrap();
    listener.listen(true).unwrap();
    let mut best: Option<(f32, i8)> = None;
    while begun.elapsed() < Duration::from_secs(10) {
        match listener.wait(500).unwrap() {
            Came::Phrase {
                sure: true,
                weakest,
                engine,
            } if best.is_none_or(|(old, _)| engine > old) => best = Some((engine, weakest)),
            Came::End => break,
            _ => {}
        }
    }
    drop(listener);
    let _ = std::fs::remove_file(&file);
    best
}

/// The sound in pieces of `long` ms, one each 300 ms, with silence around each.
fn pieces(wav: &[u8], long: usize) -> Vec<Vec<u8>> {
    let (a, second) = sound(wav);
    let bytes = |ms: usize| second * ms / 1_000 / 4 * 4;
    let end = wav.len();
    let mut all = Vec::new();
    let mut at = a;
    while at < end {
        let part = &wav[at..(at + bytes(long)).min(end)];
        let quiet = vec![0; bytes(300)];
        let data = [&quiet[..], part, &quiet[..]].concat();
        let mut head = wav[..a].to_vec();
        let large = (data.len() as u32).to_le_bytes();
        head[a - 4..a].copy_from_slice(&large);
        head[4..8].copy_from_slice(&((a + data.len() - 8) as u32).to_le_bytes());
        all.push([head, data].concat());
        at += bytes(300);
    }
    all
}

#[test]
fn measure() {
    let mut table = String::new();
    let make = |text: &str| jarvis_pc::speak::make(text).unwrap();
    let order = make(PHRASES[0]);
    let own: Vec<_> = OWN.iter().map(|text| make(text)).collect();
    for (name, against) in [
        ("nothing", Against::Nothing),
        ("others", Against::Phrases(&OTHERS)),
        ("everything", Against::Everything),
    ] {
        for long in [1_200, 1_600] {
            let begun = Instant::now();
            let mut count = 0;
            let mut found = |wav: &[u8]| {
                let pieces = pieces(wav, long);
                count += pieces.len();
                let mut hits: Vec<_> = pieces.iter().filter_map(|piece| best(piece, against)).collect();
                hits.sort_by(|a, b| b.0.total_cmp(&a.0));
                hits.truncate(4);
                format!("{hits:.2?}")
            };
            let _ = writeln!(table, "MEASURE == against {name}, pieces of {long} ms");
            for (text, wav) in OWN.iter().zip(&own) {
                let _ = writeln!(table, "MEASURE own    {text:.30}: {}", found(wav));
            }
            for loud in [0.0, 0.1, 0.3, 0.6, 1.0] {
                for i in [1, 2, 7] {
                    let _ = writeln!(
                        table,
                        "MEASURE mixed  own {i} at {loud}: {}",
                        found(&mixed(&own[i], &order, loud))
                    );
                }
            }
            let ms = begun.elapsed().as_millis() / count.max(1) as u128;
            let _ = writeln!(table, "MEASURE {count} pieces, {ms} ms each");
        }
    }
    panic!("the measurement:\n{table}");
}
