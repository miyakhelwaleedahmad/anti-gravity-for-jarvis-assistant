//! Whisper in Rust on real speech. The model and the sounds are not in the project:
//! `JARVIS_TEST_WHISPER=<folder of the model> JARVIS_TEST_SPEECH=<folder with .wav>
//! cargo test --release -p jarvis-voice --test whisper -- --nocapture`

use std::path::{Path, PathBuf};
use std::time::Instant;

use jarvis_base::settings::Settings;
use jarvis_voice::ears::{Ears, Limits, Understands};
use jarvis_voice::whisper::{RATE, Whisper};

fn samples(file: &Path) -> Vec<i16> {
    jarvis_voice::whisper::samples(&std::fs::read(file).unwrap()).unwrap()
}

#[test]
fn real_speech() {
    let of = |name: &str| std::env::var(name).ok().map(PathBuf::from);
    let (Some(model), Some(speech)) = (of("JARVIS_TEST_WHISPER"), of("JARVIS_TEST_SPEECH")) else {
        println!("no model here: not tried");
        return;
    };
    let settings = Settings::of([("JARVIS_STT_MODEL_DIR", model.to_str().unwrap())]);
    let begin = Instant::now();
    let whisper = Whisper::load(&settings).unwrap();
    println!("# ready after {} ms", begin.elapsed().as_millis());
    let files = std::fs::read_dir(speech).unwrap().map(|one| one.unwrap().path());
    let mut files: Vec<PathBuf> = files
        .filter(|file| file.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    for file in files {
        let sound = samples(&file);
        let begin = Instant::now();
        let (said, why) = whisper.understand_and_say_why(&sound);
        let (name, like_it) = why.fits.unwrap_or((0.0, 0.0));
        println!(
            "{}\t{}\t{}\t{:.2}\t{:.2}\t{}\t{}\t{name:.2}\t{like_it:.2}",
            file.file_name().unwrap().to_string_lossy(),
            sound.len() * 1_000 / RATE,
            begin.elapsed().as_millis(),
            said.sure,
            said.no_speech,
            said.text,
            why.plain.trim(),
        );
    }
}

/// The same speech one after the other in a room with a little noise, through the rules for
/// phrases and for the name: which of them JARVIS would have taken for a call.
#[test]
fn a_whole_evening() {
    let of = |name: &str| std::env::var(name).ok().map(PathBuf::from);
    let (Some(model), Some(speech)) = (of("JARVIS_TEST_WHISPER"), of("JARVIS_TEST_EVENING")) else {
        println!("no model here: not tried");
        return;
    };
    let settings = Settings::of([("JARVIS_STT_MODEL_DIR", model.to_str().unwrap())]);
    let whisper = Whisper::load(&settings).unwrap();
    let mut ears = Ears::new(Limits::of(&settings));
    let mut now = tokio::time::Instant::now();
    let files = std::fs::read_dir(speech).unwrap().map(|one| one.unwrap().path());
    let mut files: Vec<PathBuf> = files
        .filter(|file| file.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    // A little noise, or the sound of a real room.
    let mut noise = 1_u32;
    let room = of("JARVIS_TEST_ROOM").map(|file| samples(&file)).unwrap_or_default();
    let mut room = room.iter().cycle();
    for file in files {
        let quiet = vec![0; RATE * 8];
        let all = [samples(&file), quiet].concat();
        let mut with = |x: &i16| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = (noise >> 25) as i16 - 64;
            x.saturating_add(room.next().copied().unwrap_or(hiss))
        };
        let all: Vec<i16> = all.iter().map(&mut with).collect();
        let mut works = 0;
        let mut told = vec![];
        for part in all.chunks(RATE / 10) {
            now += std::time::Duration::from_millis(100);
            told.extend(ears.sound(part, now));
            while let Some(work) = ears.work() {
                works += 1;
                let text = Understands::understand(&whisper, &work.sound);
                told.extend(ears.written(work.number, text, now));
            }
            told.extend(ears.look(now));
        }
        if !told.is_empty() {
            let resume = serde_json::json!({"type": "command", "payload": {"action": "resume"}});
            ears.ordered(jarvis_voice::line::Role::WakeWord, &resume, now);
        }
        let texts = told.iter().filter_map(|(_, what)| what["payload"]["text"].as_str());
        println!(
            "{}\t{}\t{}\t{works}",
            file.file_name().unwrap().to_string_lossy(),
            told.len(),
            texts.collect::<Vec<_>>().join(" / ")
        );
    }
}
