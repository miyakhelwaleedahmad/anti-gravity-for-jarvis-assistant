//! The small rules of the voice, held against tests/recordings/voice.jsonl: what
//! is JARVIS's own voice, how long a text takes, and the voice from the internet.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt as _;
use futures_util::stream::once;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_models::talk::Later;
use jarvis_models::usage::Usage;
use jarvis_models::wire::{Answer, Ask, Wire, WireFault};
use jarvis_voice::online::{Model, Online, Wishes, wav};
use jarvis_voice::words::{Last, echo, says_something, time_to_say};
use serde_json::{Value, json};

fn recorded() -> Vec<(Value, Value)> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/voice.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let read = |line: &str| {
        let mut one: Value = serde_json::from_str(line).unwrap();
        (one["in"].take(), one["out"].take())
    };
    text.lines().map(read).collect()
}

#[test]
fn what_is_jarvis_itself() {
    let mut seen = 0;
    for (input, out) in recorded() {
        let Some(heard) = input["heard"].as_str() else { continue };
        seen += 1;
        let ms = |name: &str| input[name].as_u64().map(Duration::from_millis);
        let sent = ms("ago").unwrap();
        let last = Last {
            text: input["said"].as_str().unwrap().into(),
            ago: ms("ended").map_or(sent, |ended| ended.min(sent)),
            began: ms("began"),
        };
        let found = echo(heard, &last, || input["fixed"] == true);
        assert_eq!(json!(found.is_some()), out["echo"], "{input}: {found:?}");
    }
    assert_eq!(seen, 356);
}

#[test]
fn how_long_it_takes_and_what_says_something() {
    let mut seen = 0;
    for (input, out) in recorded() {
        let Some(text) = input["say"].as_str() else { continue };
        seen += 1;
        assert_eq!(json!(time_to_say(text).as_millis() as u64), out["ms"], "{text}");
    }
    assert_eq!(seen, 14);
    for yes in ["stop", "YouTube!", "ok", "blue sky", "what", "hello", "cmd"] {
        assert!(says_something(yes), "{yes}");
    }
    for no in ["", "purple", "...", "hmm", "ہاں"] {
        assert!(!says_something(no), "{no}");
    }
}

fn settings(env: &Value) -> Settings {
    let env = env.as_object().unwrap().iter();
    Settings::of(env.map(|(name, value)| (name.as_str(), value.as_str().unwrap())))
}

#[test]
fn what_the_owner_set() {
    let mut seen = 0;
    for (input, out) in recorded() {
        if input["about"].is_string() || !input["env"].is_object() {
            continue;
        }
        seen += 1;
        let wishes = Wishes::of(&settings(&input["env"]));
        let found = json!({
            "off": wishes.off, "order": wishes.order, "voice": wishes.voice,
            "limit": wishes.limit.as_millis() as u64, "pause": wishes.pause.as_millis() as u64,
            "zdr": wishes.no_keeping, "key": wishes.key_from, "told": wishes.told(),
            "models": {"flash-lite": wishes.model(Model::Lite), "flash": wishes.model(Model::Flash)},
        });
        assert_eq!(found, out, "{input}");
        assert!(!format!("{wishes:?}").contains("k-1"), "the key is never written");
    }
    assert_eq!(seen, 10);
}

/// The sounds of the recorder (tests/record/voice.ts).
fn sound(kind: &str) -> (&'static str, Vec<u8>) {
    let data = vec![0; 48_000];
    let head = |size: u32, name: &[u8; 4]| {
        let mut head = Vec::new();
        head.extend(b"RIFF");
        head.extend((36u32.wrapping_add(size)).to_le_bytes());
        head.extend(b"WAVE");
        head.extend(name);
        head.extend(16u32.to_le_bytes());
        head.extend([1, 0, 1, 0]);
        head.extend(24_000u32.to_le_bytes());
        head.extend(48_000u32.to_le_bytes());
        head.extend([2, 0, 16, 0]);
        head.extend(b"data");
        head.extend(size.to_le_bytes());
        head
    };
    match kind {
        "wav" => ("audio/wav", [head(48_000, b"fmt "), data].concat()),
        "open" => ("audio/wav", [head(u32::MAX, b"fmt "), data].concat()),
        "pcm" => ("audio/pcm;rate=24000", data),
        "empty" => ("audio/wav", head(0, b"fmt ")),
        "text" => ("text/html", "<html>not a sound</html>".repeat(4).into_bytes()),
        "no format" => ("", [head(48_000, b"junk"), data].concat()),
        "odd piece" => {
            let head = head(48_000, b"fmt ");
            let piece = b"LIST\x03\x00\x00\x00\x01\x02\x03\x00";
            ("audio/x-wav", [&head[..36], &piece[..], &head[36..], &data].concat())
        }
        other => panic!("{other}"),
    }
}

/// Answers from the script.
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<Value>>,
    asked: Mutex<Vec<Value>>,
    /// The server says nothing for so long.
    slow: Mutex<Duration>,
}

impl Wire for Script {
    fn send(&self, ask: Ask) -> Later<'_, Result<Answer, WireFault>> {
        Box::pin(async move {
            let key = ask.headers.iter().find(|(name, _)| *name == "authorization").unwrap();
            let asked = json!({"url": ask.url, "key": key.1, "body": ask.body});
            self.asked.lock().unwrap().push(asked);
            let slow = *self.slow.lock().unwrap();
            tokio::time::sleep(slow).await;
            let step = self.answers.lock().unwrap().pop_front();
            let (status, kind, bytes) = match step {
                Some(Value::Number(status)) => {
                    let told = json!({"error": {"message": "scripted"}}).to_string();
                    (status.as_u64().unwrap() as u16, "application/json", told.into_bytes())
                }
                Some(Value::String(kind)) if kind != "gone" => {
                    let (kind, bytes) = sound(&kind);
                    (200, kind, bytes)
                }
                _ => return Err(WireFault("gone".into())),
            };
            Ok(Answer {
                status,
                wait: None,
                try_again: None,
                head: vec![("content-type".into(), kind.into())],
                body: once(async move { Ok(bytes) }).boxed(),
            })
        })
    }
}

fn online(script: &Arc<Script>, env: &Value) -> Online {
    let settings = settings(env);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("voice-{}", std::process::id()));
    let usage = Arc::new(Usage::new(&folder, &settings));
    Online::new(&settings, script.clone(), usage)
}

#[tokio::test(start_paused = true)]
async fn who_speaks_when_one_fails() {
    let mut seen = 0;
    for (input, out) in recorded() {
        if !input["about"].is_string() {
            continue;
        }
        seen += 1;
        let steps = input["steps"].as_array().unwrap();
        let script = Arc::new(Script::default());
        *script.answers.lock().unwrap() = steps.iter().filter(|step| !step.is_object()).cloned().collect();
        let online = online(&script, &input["env"]);
        let asked = || script.asked.lock().unwrap().len();
        let mut spoke = Vec::new();
        for step in steps {
            if let Some(wait) = step["wait"].as_u64() {
                tokio::time::advance(Duration::from_secs(wait)).await;
            } else if script.answers.lock().unwrap().is_empty() {
                continue;
            }
            let before = asked();
            let made = online.make("Good morning, sir.", &Stop::new()).await;
            let mut one = json!({"by": null});
            if let Some(made) = made {
                let (whole, seconds) = wav(made.wav).unwrap();
                one = json!({"by": made.engine, "seconds": seconds as u64, "bytes": whole.len()});
            }
            one["asked"] = (asked() - before).into();
            one["next"] = json!(online.may_take().as_secs() / 8);
            spoke.push(one);
        }
        assert_eq!(json!(spoke), out["spoke"], "{input}");
        assert_eq!(script.asked.lock().unwrap()[0], out["first"], "{input}");
        // The old one said "undefined" for a failure that is over.
        let told = out["told"].as_str().unwrap().replace(", last failure undefined", "");
        assert_eq!(online.told(), told, "{input}");
    }
    assert_eq!(seen, 8);
}

#[tokio::test(start_paused = true)]
async fn too_slow_and_stopped() {
    let env = json!({"JARVIS_TTS_GEMINI": "on", "JARVIS_TTS_API_KEY": "k-1"});
    let script = Arc::new(Script::default());
    *script.slow.lock().unwrap() = Duration::from_secs(60);
    let voice = online(&script, &env);
    let began = tokio::time::Instant::now();
    assert!(voice.make("Hello.", &Stop::new()).await.is_none());
    assert_eq!(
        began.elapsed(),
        Duration::from_secs(16),
        "eight seconds for each of the two"
    );
    assert!(voice.told().contains("last failure timeout"), "{}", voice.told());

    // A stop is no failure of the model.
    let voice = online(&script, &env);
    let stop = Stop::new();
    let (made, ()) = tokio::join!(voice.make("Hello.", &stop), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        stop.stop("the owner spoke");
    });
    assert!(made.is_none());
    assert_eq!(voice.may_take(), Duration::from_secs(16));
    // Off, it takes no time and asks nobody.
    let off = online(&Arc::default(), &json!({}));
    assert!(off.may_take().is_zero());
    assert_eq!(off.told(), "Gemini voice off");
}

/// A server that says the key again, and one that is asked and stopped many times.
#[tokio::test(start_paused = true)]
async fn the_key_stays_here_and_a_stop_is_no_fault() {
    struct Echo;
    impl Wire for Echo {
        fn send(&self, _: Ask) -> Later<'_, Result<Answer, WireFault>> {
            let told = r#"{"error": {"message": "the key k-1-long is wrong"}}"#;
            Box::pin(async move {
                Ok(Answer {
                    status: 401,
                    wait: None,
                    try_again: None,
                    head: Vec::new(),
                    body: once(async move { Ok(told.as_bytes().to_vec()) }).boxed(),
                })
            })
        }
    }
    let env = json!({"JARVIS_TTS_GEMINI": "on", "JARVIS_TTS_API_KEY": "k-1-long", "JARVIS_TTS_ZDR": "off"});
    let settings = settings(&env);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("voice-key-{}", std::process::id()));
    let usage = Arc::new(Usage::new(&folder, &settings));
    let voice = Online::new(&settings, Arc::new(Echo), usage);
    assert!(voice.make("Hello.", &Stop::new()).await.is_none());
    assert!(voice.told().contains("the key [key] is wrong"), "{}", voice.told());

    let script = Arc::new(Script::default());
    let voice = online(&script, &env);
    *script.slow.lock().unwrap() = Duration::from_secs(60);
    for _ in 0..12 {
        let stop = Stop::new();
        let (made, ()) = tokio::join!(voice.make("Hello.", &stop), async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            stop.stop("the owner spoke");
        });
        assert!(made.is_none());
    }
    *script.slow.lock().unwrap() = Duration::ZERO;
    script.answers.lock().unwrap().push_back(json!("wav"));
    let made = voice.make("Hello.", &Stop::new()).await;
    assert_eq!(made.expect("the first one still speaks").engine, "gemini-lite");
    // The owner lets the server keep what it hears, so nothing is asked about that.
    assert!(script.asked.lock().unwrap()[0]["body"]["provider"].is_null());
}

/// The microphone closes when JARVIS begins to speak: what arrives just then was
/// asked before. The old brain threw it away.
#[test]
fn a_question_asked_just_before_jarvis_spoke_is_heard() {
    let last = Last {
        text: "It is 08:09 PM, sir.".into(),
        ago: std::time::Duration::from_millis(900),
        began: Some(std::time::Duration::from_millis(200)),
    };
    let heard = |text: &str| echo(text, &last, || false);
    assert_eq!(heard("how tall is the eiffel tower"), None);
    assert_eq!(heard("tell me about the eiffel tower"), None);
    assert_eq!(heard("and what about tomorrow"), None);
    for own in ["it is 08", "sir", "pm sir"] {
        assert!(heard(own).is_some(), "{own}");
    }
}
