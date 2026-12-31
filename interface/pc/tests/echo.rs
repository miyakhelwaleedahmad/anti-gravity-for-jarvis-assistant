//! JARVIS's own voice is taken out of the sound of the microphone. The echo is
//! calculated here: no loudspeaker, no microphone.
#![cfg(windows)]
#![allow(dead_code, dropping_copy_types)]

use jarvis_pc::microphone::{RATE, without_echo};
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

/// One part, begun by `which_part_breaks` in a program of its own.
#[test]
#[ignore = "only as a child"]
fn child() {
    let many = |work: &(dyn Fn(usize) + Sync)| {
        std::thread::scope(|scope| {
            for i in 0..6 {
                scope.spawn(move || work(i));
            }
        });
    };
    let short: Vec<i16> = (0..SECOND * 2)
        .map(|i| ((i as f32 * 0.2).sin() * 6_000.0) as i16)
        .collect();
    let speak = |i: usize| drop(said(OWN[i], 0));
    let clean = |_: usize| drop(without_echo(&short, &short).unwrap());
    let look = |_: usize| drop(find(&PHRASES, &short).unwrap());
    match std::env::var("PART").unwrap().as_str() {
        "speak" => many(&speak),
        "main spoke, then speak" => {
            speak(0);
            many(&speak);
        }
        "clean" => many(&clean),
        "look" => many(&look),
        "speak, then clean" => many(&|i| {
            speak(i);
            clean(i);
        }),
        "speak, then look" => many(&|i| {
            speak(i);
            look(i);
        }),
        "as the test" => {
            speak(0);
            look(0);
            many(&|i| {
                speak(i);
                clean(i);
                look(i);
            });
        }
        // As in JARVIS: one thread speaks, another one listens.
        "as jarvis" => std::thread::scope(|scope| {
            scope.spawn(|| (0..6).for_each(speak));
            scope.spawn(|| {
                for i in 0..4 {
                    clean(i);
                    look(i);
                }
            });
        }),
        other => panic!("{other}"),
    }
}

#[test]
fn which_part_breaks() {
    let me = std::env::current_exe().unwrap();
    let parts = [
        "speak",
        "main spoke, then speak",
        "clean",
        "look",
        "speak, then clean",
        "speak, then look",
        "as the test",
        "as jarvis",
    ];
    std::thread::scope(|scope| {
        for some in parts.chunks(4) {
            let me = &me;
            scope.spawn(move || {
                for part in some {
                    let mut ends = std::collections::BTreeMap::<String, usize>::new();
                    let mut words = String::new();
                    for _ in 0..30 {
                        let out = std::process::Command::new(me)
                            .args(["child", "--exact", "--ignored", "--nocapture"])
                            .env("PART", part)
                            .output()
                            .unwrap();
                        let end = out.status.code().unwrap_or_default().cast_unsigned();
                        *ends.entry(format!("{end:#x}")).or_default() += 1;
                        if end != 0 && words.is_empty() {
                            words = String::from_utf8_lossy(&out.stderr).replace(['\r', '\n'], " ");
                        }
                    }
                    println!(
                        "MEASURE {part}: {ends:?} {}",
                        words.chars().take(500).collect::<String>()
                    );
                }
            });
        }
    });
    std::thread::sleep(std::time::Duration::from_secs(3));
    let ask = "Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Error'} -MaxEvents 8 | ForEach-Object { 'MEASURE event: ' + ($_.Message -replace '\\s+',' ') }";
    let told = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", ask])
        .output()
        .unwrap();
    println!(
        "{}{}",
        String::from_utf8_lossy(&told.stdout),
        String::from_utf8_lossy(&told.stderr)
    );
    panic!("only to be read");
}
