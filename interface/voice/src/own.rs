//! JARVIS speaks itself, with Windows' own voices, when the owner wants that
//! (`JARVIS_TTS_WINDOWS=on`): then `voice/tts.py` is not started. It is one more
//! speaking program on the line, and says and hears there what that one does.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

/// Between two sentences.
const BREATH: Duration = Duration::from_millis(200);
const AGAIN: Duration = Duration::from_millis(500);

/// Who makes the sound and plays it.
pub trait Sounds: Send + Sync {
    /// The sentence as a WAV. It may take a moment.
    ///
    /// # Errors
    /// There is no voice.
    fn make(&self, text: &str) -> Result<Vec<u8>, String>;
    /// Begins to play it, and comes back at once.
    ///
    /// # Errors
    /// There is no loudspeaker.
    fn play(&self, sound: Vec<u8>) -> Result<(), String>;
    fn hush(&self);
}

/// The voices of this PC.
pub struct Windows;

impl Sounds for Windows {
    fn make(&self, text: &str) -> Result<Vec<u8>, String> {
        jarvis_pc::speak::make(text).map_err(|why| why.to_string())
    }

    fn play(&self, sound: Vec<u8>) -> Result<(), String> {
        jarvis_pc::speak::play(sound).map_err(|why| why.to_string())
    }

    fn hush(&self) {
        jarvis_pc::speak::hush();
    }
}

pub fn is_wanted(settings: &Settings) -> bool {
    settings.is_on("JARVIS_TTS_WINDOWS")
}

/// How long a WAV plays.
fn length(sound: &[u8]) -> Option<Duration> {
    let number = |at: usize| Some(u32::from_le_bytes(sound.get(at..at + 4)?.try_into().ok()?));
    if sound.get(..4)? != b"RIFF" || sound.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut a_second) = (12, None);
    loop {
        let size = number(at + 4)?;
        match sound.get(at..at + 4)? {
            b"fmt " => a_second = Some(number(at + 16)?).filter(|n| *n > 0),
            b"data" => {
                // A stream that was not finished claims more than it has.
                let here = u32::try_from(sound.len() - (at + 8)).ok()?;
                return Some(Duration::from_secs_f64(
                    f64::from(size.min(here)) / f64::from(a_second?),
                ));
            }
            _ => {}
        }
        at += 8 + size as usize + size as usize % 2;
    }
}

/// What it is doing.
enum Does {
    Nothing,
    Makes(JoinHandle<Result<Vec<u8>, String>>),
    /// Until then.
    Plays(Instant),
}

/// Its result, or its end; never, while there is nothing to do.
async fn over(does: &mut Does) -> Option<Result<Vec<u8>, String>> {
    match does {
        Does::Nothing => std::future::pending().await,
        Does::Makes(work) => Some(match work.await {
            Ok(made) => made,
            Err(_) => Err("making the sound broke off".into()),
        }),
        Does::Plays(until) => {
            tokio::time::sleep_until(*until).await;
            None
        }
    }
}

struct Sentence {
    text: String,
    id: String,
    /// A sound that is there already.
    file: Option<String>,
}

struct Mouth {
    sounds: Arc<dyn Sounds>,
    does: Does,
    next: VecDeque<Sentence>,
    /// Of what was said since the last end was told.
    ids: Vec<String>,
    /// How it went: a failure is kept.
    outcome: Option<(&'static str, String)>,
    is_told: bool,
}

impl Mouth {
    fn new(sounds: Arc<dyn Sounds>) -> Self {
        Self {
            sounds,
            does: Does::Nothing,
            next: VecDeque::new(),
            ids: Vec::new(),
            outcome: None,
            is_told: false,
        }
    }

    fn went(&mut self, how: &'static str, detail: &str) {
        let failed = |how: &str| how != "played";
        if self.outcome.as_ref().is_none_or(|(before, _)| !failed(before)) {
            self.outcome = Some((how, first(detail, 200).to_owned()));
        }
    }

    /// The next sentence, or the end of all of them.
    fn go_on(&mut self) -> Option<Value> {
        let Some(sentence) = self.next.pop_front() else {
            self.does = Does::Nothing;
            return Some(self.end("queue_empty"));
        };
        if !sentence.id.is_empty() {
            self.ids.push(sentence.id);
        }
        let sounds = Arc::clone(&self.sounds);
        self.does = Does::Makes(tokio::task::spawn_blocking(move || {
            if let Some(file) = sentence.file {
                let sound = std::fs::read(&file);
                let _ = std::fs::remove_file(&file);
                if let Some(sound) = sound.ok().filter(|sound| length(sound).is_some()) {
                    return Ok(sound);
                }
            }
            sounds.make(&sentence.text)
        }));
        None
    }

    fn end(&mut self, why: &str) -> Value {
        // Always with its sentences, also when there were none: an end without them
        // would end a newer sentence that is on its way.
        let mut what = json!({"reason": why, "ids": std::mem::take(&mut self.ids)});
        if let Some((how, detail)) = self.outcome.take() {
            what["outcome"] = how.into();
            if !detail.is_empty() {
                what["detail"] = detail.into();
            }
            if how == "played" {
                what["engine"] = "windows".into();
            }
        }
        self.is_told = false;
        json!({"type": "speaking_end", "payload": what})
    }

    fn heard(&mut self, message: &Value) -> Option<Value> {
        let what = &message["payload"];
        let text = |name: &str| what[name].as_str().unwrap_or_default().to_owned();
        match message["type"].as_str() {
            Some("tts") => {
                self.next.push_back(Sentence {
                    text: text("text"),
                    id: text("id"),
                    file: Some(text("audio")).filter(|file| !file.is_empty()),
                });
                matches!(self.does, Does::Nothing).then(|| self.go_on()).flatten()
            }
            Some("command") if what["action"] == "stop" => Some(self.stop()),
            Some("tts_stop") => Some(self.stop()),
            _ => None,
        }
    }

    fn stop(&mut self) -> Value {
        let was_idle = matches!(self.does, Does::Nothing);
        if let Does::Makes(work) = std::mem::replace(&mut self.does, Does::Nothing) {
            // What is made still comes to its end, and nobody hears it.
            work.abort();
        }
        self.sounds.hush();
        for sentence in self.next.drain(..) {
            if let Some(file) = &sentence.file {
                let _ = std::fs::remove_file(file);
            }
            self.ids.push(sentence.id);
        }
        if was_idle {
            return self.end("stop_without_active_task");
        }
        self.outcome = Some(("interrupted", String::new()));
        self.end("stopped")
    }

    /// A sound is made, or was heard to its end.
    fn came(&mut self, made: Option<Result<Vec<u8>, String>>) -> Option<Value> {
        let sound = match made {
            // The breath after it is over as well.
            None => {
                self.went("played", "");
                return self.go_on();
            }
            Some(Err(why)) => {
                tracing::warn!("Windows' voice gave no sound: {why}");
                self.went("synthesis_failed", &why);
                return self.go_on();
            }
            Some(Ok(sound)) => sound,
        };
        let Some(long) = length(&sound) else {
            self.went("synthesis_failed", "the voice gave something that is no sound");
            return self.go_on();
        };
        if let Err(why) = self.sounds.play(sound) {
            tracing::warn!("JARVIS cannot be heard: {why}");
            self.went("no_audio_device", &why);
            return self.go_on();
        }
        self.does = Does::Plays(Instant::now() + long + BREATH);
        (!std::mem::replace(&mut self.is_told, true))
            .then(|| json!({"type": "speaking_start", "payload": {"reason": "playback_start"}}))
    }
}

/// Speaks for JARVIS until it stops.
pub async fn speak(at: SocketAddr, settings: &Settings, sounds: Arc<dyn Sounds>, stop: Stop) {
    let token = settings.secret("JARVIS_BRIDGE_TOKEN");
    while !stop.is_stopped() {
        let Ok(line) = stop
            .unless(tokio_tungstenite::connect_async(format!("ws://{at}")))
            .await
        else {
            return;
        };
        let Ok((line, _)) = line else {
            if stop.unless(tokio::time::sleep(AGAIN)).await.is_err() {
                return;
            }
            continue;
        };
        let (mut out, mut come) = line.split();
        let hello = json!({"type": "client_ready", "payload": {"role": "tts", "token": token.reveal()}});
        if out.send(Message::text(hello.to_string())).await.is_err() {
            continue;
        }
        let mut mouth = Mouth::new(Arc::clone(&sounds));
        loop {
            let said = tokio::select! {
                () = stop.stopped() => {
                    sounds.hush();
                    return;
                }
                heard = come.next() => match heard {
                    Some(Ok(Message::Text(text))) => {
                        let message: Value = serde_json::from_str(&text).unwrap_or_default();
                        mouth.heard(&message)
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => None,
                },
                made = over(&mut mouth.does) => mouth.came(made),
            };
            if let Some(said) = said
                && out.send(Message::text(said.to_string())).await.is_err()
            {
                break;
            }
        }
        sounds.hush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::with_head;

    #[test]
    fn how_long_a_sound_is() {
        // Half a second of 24,000 a second, 16 bits.
        let mut sound = with_head(&[0; 24_000]);
        assert_eq!(length(&sound), Some(Duration::from_millis(500)));
        // With another part before the sound, as Windows writes it.
        let extra = [b"LIST".as_slice(), &3u32.to_le_bytes(), b"abc\0"].concat();
        sound.splice(36..36, extra);
        assert_eq!(length(&sound), Some(Duration::from_millis(500)));
        for no_sound in [&b""[..], b"RIFF", b"RIFF\0\0\0\0WAVE", &with_head(&[])[..40], &[1; 200]] {
            assert_eq!(length(no_sound), None);
        }
    }
}
