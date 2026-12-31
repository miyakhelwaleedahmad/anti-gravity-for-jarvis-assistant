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

fn hears(wav: &[u8], against: Against) -> String {
    let file = std::env::temp_dir().join(format!("stopword-measure-{}.wav", std::process::id()));
    std::fs::write(&file, wav).unwrap();
    let begun = Instant::now();
    let listener = match Listener::new(&PHRASES, against, Some(&file)) {
        Ok(listener) => listener,
        Err(why) => return format!("NOT MADE: {why}"),
    };
    listener.listen(true).unwrap();
    let mut told = String::new();
    while begun.elapsed() < Duration::from_secs(20) {
        match listener.wait(500).unwrap() {
            Came::Phrase { sure, weakest, engine } => {
                let _ = write!(told, "ORDER(sure {sure}, weakest {weakest}, {engine:.2}) ");
            }
            Came::Other => told.push_str("other "),
            Came::End => break,
            Came::Nothing => {}
        }
    }
    let _ = write!(told, "[{} ms]", begun.elapsed().as_millis());
    drop(listener);
    let _ = std::fs::remove_file(&file);
    told
}

#[test]
fn measure() {
    let mut table = String::new();
    let make = |text: &str| jarvis_pc::speak::make(text).unwrap();
    let orders: Vec<_> = PHRASES.iter().map(|text| make(text)).collect();
    let own: Vec<_> = OWN.iter().map(|text| make(text)).collect();
    for (name, against) in [
        ("nothing", Against::Nothing),
        ("others", Against::Phrases(&OTHERS)),
        ("everything", Against::Everything),
    ] {
        let _ = writeln!(table, "MEASURE == against {name}");
        for (text, wav) in PHRASES.iter().zip(&orders) {
            let _ = writeln!(table, "MEASURE order  {text}: {}", hears(wav, against));
        }
        for (text, wav) in OWN.iter().zip(&own) {
            let _ = writeln!(table, "MEASURE own    {:.40}: {}", text, hears(wav, against));
        }
        for loud in [0.1, 0.3, 0.6, 1.0] {
            for i in [1, 2] {
                let both = mixed(&own[i], &orders[0], loud);
                let _ = writeln!(table, "MEASURE mixed  own {i} at {loud}: {}", hears(&both, against));
            }
        }
    }
    panic!("the measurement:\n{table}");
}
