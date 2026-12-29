//! The good voice from the internet, when the owner switched it on
//! (`config/ttsConfig.ts`, `core/tts/`): Gemini through OpenRouter, the first
//! model and then the second. It costs money, so it is off by default. When
//! neither gives a sound, the speaking program says the sentence itself.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::secrets::{Secret, redact};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_models::breaker::Breaker;
use jarvis_models::fault::Why;
use jarvis_models::usage::{Record, Usage};
use jarvis_models::wire::{Ask, Wire};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::time::Instant;

const VOICES: [&str; 30] = [
    "Zephyr",
    "Puck",
    "Charon",
    "Kore",
    "Fenrir",
    "Leda",
    "Orus",
    "Aoede",
    "Callirrhoe",
    "Autonoe",
    "Enceladus",
    "Iapetus",
    "Umbriel",
    "Algieba",
    "Despina",
    "Erinome",
    "Algenib",
    "Rasalgethi",
    "Laomedeia",
    "Achernar",
    "Alnilam",
    "Schedar",
    "Gacrux",
    "Pulcherrima",
    "Achird",
    "Zubenelgenubi",
    "Vindemiatrix",
    "Sadachbia",
    "Sadaltager",
    "Sulafat",
];
const USUAL_VOICE: &str = "Charon";
const STYLE: &str = "Speak as JARVIS, a calm, clear and polite assistant, at a natural pace.";
/// Of sound without a head: 24,000 a second, one channel, 16 bits.
const RATE: u32 = 24_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Model {
    #[serde(rename = "flash-lite")]
    Lite,
    #[serde(rename = "flash")]
    Flash,
}

impl Model {
    /// As the speaking program reports it.
    pub fn engine(self) -> &'static str {
        match self {
            Self::Lite => "gemini-lite",
            Self::Flash => "gemini-flash",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Lite => "Gemini Flash-Lite",
            Self::Flash => "Gemini Flash",
        }
    }
}

/// What the owner set.
#[derive(Clone, Debug)]
pub struct Wishes {
    /// Why it does not speak, when it does not.
    pub off: Option<&'static str>,
    /// Better sound first, and not the cheaper one.
    pub is_quality: bool,
    pub order: Vec<Model>,
    lite: String,
    flash: String,
    key: Secret,
    pub key_from: &'static str,
    base: String,
    pub voice: &'static str,
    style: String,
    pub no_keeping: bool,
    pub limit: Duration,
    pub pause: Duration,
}

impl Wishes {
    pub fn of(settings: &Settings) -> Self {
        let is_quality = settings
            .text("JARVIS_TTS_MODE")
            .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("quality"));
        let mut order = if is_quality {
            vec![Model::Flash, Model::Lite]
        } else {
            vec![Model::Lite, Model::Flash]
        };
        order.retain(|model| {
            settings.not_off(match model {
                Model::Lite => "JARVIS_TTS_GEMINI_FLASH_LITE",
                Model::Flash => "JARVIS_TTS_GEMINI_FLASH",
            })
        });
        if !settings.not_off("JARVIS_TTS_FAILOVER") {
            order.truncate(1);
        }
        let (key_from, key) = ["JARVIS_TTS_API_KEY", "OPENROUTER_API_KEY", "JARVIS_JEV_API_KEY"]
            .into_iter()
            .map(|name| (name, settings.secret(name)))
            .find(|(_, key)| !key.is_empty())
            .unwrap_or(("none", Secret::default()));
        let is_on = settings
            .text("JARVIS_TTS_GEMINI")
            .is_some_and(|text| hits!("^(?:on|true|1|yes)$", "i", text.trim()));
        let off = if !is_on {
            Some("JARVIS_TTS_GEMINI is not \"on\"")
        } else if key.is_empty() {
            Some("no OpenRouter key (JARVIS_TTS_API_KEY, OPENROUTER_API_KEY or JARVIS_JEV_API_KEY)")
        } else if order.is_empty() {
            Some("both Gemini models are turned off")
        } else {
            None
        };
        let text = |name: &str, usual: &str| settings.text(name).unwrap_or(usual).trim().to_owned();
        let asked = settings.text("JARVIS_TTS_GEMINI_VOICE").unwrap_or(USUAL_VOICE).trim();
        let voice = VOICES.into_iter().find(|voice| voice.eq_ignore_ascii_case(asked));
        if voice.is_none() {
            tracing::warn!("\"{}\" is not a Gemini voice; using {USUAL_VOICE}", first(asked, 40));
        }
        Self {
            off,
            is_quality,
            order,
            lite: text("JARVIS_TTS_FLASH_LITE_MODEL", "google/gemini-3.8-flash-lite-tts"),
            flash: text("JARVIS_TTS_FLASH_MODEL", "google/gemini-3.8-flash-tts"),
            key,
            key_from,
            base: text("JARVIS_TTS_BASE_URL", "https://openrouter.ai/api")
                .trim_end_matches('/')
                .to_owned(),
            voice: voice.unwrap_or(USUAL_VOICE),
            style: text("JARVIS_TTS_GEMINI_STYLE", STYLE),
            no_keeping: settings.not_off("JARVIS_TTS_ZDR"),
            limit: Duration::from_millis(settings.whole("JARVIS_TTS_GEMINI_TIMEOUT_MS", 8_000, 1_000, 60_000)),
            pause: Duration::from_secs(settings.whole("JARVIS_TTS_RECOVERY_S", 300, 0, 86_400)),
        }
    }

    pub fn model(&self, model: Model) -> &str {
        match model {
            Model::Lite => &self.lite,
            Model::Flash => &self.flash,
        }
    }

    /// One line for the owner. Never the key.
    pub fn told(&self) -> String {
        if let Some(off) = self.off {
            return format!("Gemini TTS off ({off}); edge-tts, then the offline voice.");
        }
        let mut names: Vec<&str> = self.order.iter().map(|model| model.title()).collect();
        names.extend(["edge-tts", "offline voice"]);
        format!(
            "{} mode: {}; voice {}{}; key from {}.",
            if self.is_quality { "quality" } else { "economy" },
            names.join(" → "),
            self.voice,
            if self.no_keeping { ", ZDR only" } else { "" },
            self.key_from
        )
    }
}

/// Why there is no sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum No {
    Timeout,
    Network,
    Aborted,
    BreakerOpen,
    Auth,
    Payment,
    NotFound,
    InvalidRequest,
    TooLarge,
    RateLimit,
    Busy,
    Server,
    BadAudio,
}

impl No {
    pub fn of(status: u16) -> Self {
        match status {
            401 | 403 => Self::Auth,
            402 => Self::Payment,
            404 => Self::NotFound,
            413 => Self::TooLarge,
            429 => Self::RateLimit,
            503 | 529 => Self::Busy,
            500.. => Self::Server,
            _ => Self::InvalidRequest,
        }
    }

    /// The other model has the same key, so it is not asked.
    fn is_about_the_key(self) -> bool {
        matches!(self, Self::Auth | Self::Payment)
    }

    fn word(self) -> String {
        json!(self).as_str().unwrap_or_default().to_owned()
    }
}

/// A sound as a player reads it, and how many seconds it is.
///
/// # Errors
/// Why it is none.
pub fn wav(mut bytes: Vec<u8>) -> Result<(Vec<u8>, f64), String> {
    let word =
        |bytes: &[u8], at: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
    let half =
        |bytes: &[u8], at: usize| -> Option<u16> { Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?)) };
    if bytes.len() < 44 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("not a WAV file ({} bytes)", bytes.len()));
    }
    let (mut rate, mut channels, mut bits) = (0, 0, 0);
    let mut at = 12;
    while let Some(size) = word(&bytes, at + 4) {
        let name = &bytes[at..at + 4];
        if name == b"fmt "
            && let (Some(c), Some(r), Some(b)) = (half(&bytes, at + 10), word(&bytes, at + 12), half(&bytes, at + 22))
        {
            (channels, rate, bits) = (c, r, b);
        }
        if name == b"data" {
            let start = at + 8;
            let there = bytes.len() - start;
            // Sent as it was made: the head could not know how long it gets.
            let is_open = size == 0 || size as usize > there;
            let length = if is_open { there } else { size as usize };
            if rate == 0 || channels == 0 || bits == 0 {
                return Err("WAV without a usable format chunk".into());
            }
            if length == 0 {
                return Err("WAV with no audio".into());
            }
            if is_open {
                bytes[at + 4..start].copy_from_slice(&(length as u32).to_le_bytes());
                bytes[4..8].copy_from_slice(&((at + length) as u32).to_le_bytes());
            }
            let a_second = f64::from(rate) * f64::from(channels) * f64::from(bits) / 8.0;
            return Ok((bytes, length as f64 / a_second));
        }
        if size == u32::MAX {
            break;
        }
        at += 8 + size as usize + size as usize % 2;
    }
    Err("WAV without a data chunk".into())
}

/// The head that raw sound does not have.
pub fn with_head(sound: &[u8]) -> Vec<u8> {
    let length = sound.len() as u32;
    let mut whole = Vec::with_capacity(44 + sound.len());
    whole.extend(b"RIFF");
    whole.extend((36 + length).to_le_bytes());
    whole.extend(b"WAVEfmt ");
    whole.extend(16u32.to_le_bytes());
    whole.extend(1u16.to_le_bytes());
    whole.extend(1u16.to_le_bytes());
    whole.extend(RATE.to_le_bytes());
    whole.extend((RATE * 2).to_le_bytes());
    whole.extend(2u16.to_le_bytes());
    whole.extend(16u16.to_le_bytes());
    whole.extend(b"data");
    whole.extend(length.to_le_bytes());
    whole.extend(sound);
    whole
}

struct Made {
    watch: Breaker,
    tries: u64,
    good: u64,
    bad: u64,
    /// Not asked again before.
    after: Option<Instant>,
    last: Option<No>,
}

struct State {
    models: Vec<(Model, Made)>,
    /// The key is refused or has no credit: not asked again in this run.
    paused: Option<String>,
    fell_back: u64,
    handed_on: u64,
}

pub struct Online {
    wishes: Wishes,
    wire: Arc<dyn Wire>,
    usage: Arc<Usage>,
    state: Mutex<State>,
}

/// A sentence as sound.
pub struct Sound {
    pub wav: Vec<u8>,
    pub engine: &'static str,
}

impl Online {
    pub fn new(settings: &Settings, wire: Arc<dyn Wire>, usage: Arc<Usage>) -> Self {
        let wishes = Wishes::of(settings);
        let made = |model: Model| {
            let name = match model {
                Model::Lite => "tts_flash-lite",
                Model::Flash => "tts_flash",
            };
            let made = Made {
                watch: Breaker::new(name, settings),
                tries: 0,
                good: 0,
                bad: 0,
                after: None,
                last: None,
            };
            (model, made)
        };
        let models = wishes.order.iter().copied().map(made).collect();
        Self {
            wishes,
            wire,
            usage,
            state: Mutex::new(State {
                models,
                paused: None,
                fell_back: 0,
                handed_on: 0,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How long the next sentence may take to be made. Zero: it does not speak now.
    pub fn may_take(&self) -> Duration {
        self.wishes.limit * self.ready().len() as u32
    }

    /// The models that are asked for the next sentence.
    fn ready(&self) -> Vec<Model> {
        let state = self.lock();
        if self.wishes.off.is_some() || state.paused.is_some() {
            return Vec::new();
        }
        let now = Instant::now();
        let ready = state
            .models
            .iter()
            .filter(|(_, made)| made.after.is_none_or(|after| after <= now));
        ready.map(|(model, _)| *model).collect()
    }

    /// The sentence as sound, or `None`: then the speaking program says it.
    pub async fn make(&self, text: &str, stop: &Stop) -> Option<Sound> {
        for model in self.ready() {
            if stop.is_stopped() {
                return None;
            }
            let start = Instant::now();
            let made = self.ask(model, text, stop).await;
            let took = start.elapsed().as_millis() as u64;
            if !matches!(made, Err((No::Aborted, _))) {
                self.usage.note(Record {
                    category: "unspecified".into(),
                    provider: "openrouter-tts".into(),
                    model: self.wishes.model(model).to_owned(),
                    latency_ms: took,
                    ok: made.is_ok(),
                    error: made.as_ref().err().map(|(no, why)| format!("{}: {why}", no.word())),
                    ..Record::default()
                });
            }
            let mut state = self.lock();
            let is_first = state.models.first().is_some_and(|(first, _)| *first == model);
            let Some((_, of)) = state.models.iter_mut().find(|(known, _)| *known == model) else {
                continue;
            };
            of.tries += 1;
            match made {
                Ok(wav) => {
                    (of.good, of.after, of.last) = (of.good + 1, None, None);
                    state.fell_back += u64::from(!is_first);
                    let engine = model.engine();
                    return Some(Sound { wav, engine });
                }
                Err((No::Aborted, _)) => return None,
                Err((no, why)) => {
                    (of.bad, of.last) = (of.bad + 1, Some(no));
                    if no.is_about_the_key() {
                        tracing::warn!(
                            "the online voice is off for this run: {} ({why}). The usual voice speaks.",
                            no.word()
                        );
                        state.paused = Some(format!("{} ({why})", no.word()));
                        break;
                    }
                    of.after = Some(Instant::now() + self.wishes.pause);
                    tracing::warn!(
                        "{} failed ({}: {why}); not asked for {} s",
                        model.title(),
                        no.word(),
                        self.wishes.pause.as_secs()
                    );
                }
            }
        }
        self.lock().handed_on += 1;
        None
    }

    async fn ask(&self, model: Model, text: &str, stop: &Stop) -> Result<Vec<u8>, (No, String)> {
        let wishes = &self.wishes;
        let mut body = json!({
            "model": wishes.model(model),
            "input": text,
            "voice": wishes.voice,
            "instructions": wishes.style,
            "response_format": "wav",
        });
        if wishes.no_keeping {
            body["provider"] = json!({"zdr": true});
        }
        let ask = Ask {
            url: format!("{}/v1/audio/speech", wishes.base),
            headers: vec![("authorization", format!("Bearer {}", wishes.key.reveal()))],
            body: Some(body),
        };
        let safe = |why: &str| {
            let why = why.replace(wishes.key.reveal(), "[key]");
            first(&redact(&why).split_whitespace().collect::<Vec<_>>().join(" "), 200).to_owned()
        };
        let ticket = {
            let mut state = self.lock();
            let made = state.models.iter_mut().find(|(known, _)| *known == model);
            let Some((_, made)) = made else {
                return Err((No::InvalidRequest, "no such model".into()));
            };
            made.watch
                .admit(true)
                .map_err(|fault| (No::BreakerOpen, safe(&fault.to_string())))?
        };
        let work = async {
            let answer = self
                .wire
                .send(ask)
                .await
                .map_err(|fault| (No::Network, safe(&fault.to_string())))?;
            let (status, is_good) = (answer.status, answer.is_good());
            let kind = answer.head("content-type").unwrap_or_default().to_lowercase();
            let bytes = answer
                .whole()
                .await
                .map_err(|fault| (No::Network, safe(&fault.to_string())))?;
            if !is_good {
                let told = serde_json::from_slice::<Value>(&bytes).ok();
                let told = told.and_then(|told| told["error"]["message"].as_str().map(str::to_owned));
                let told = told.unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
                return Err((No::of(status), safe(&format!("HTTP {status}: {told}"))));
            }
            let sound = if kind.starts_with("audio/pcm") {
                with_head(&bytes)
            } else {
                bytes
            };
            wav(sound)
                .map(|(wav, _)| wav)
                .map_err(|why| (No::BadAudio, format!("{why}; content-type {}", first(&kind, 60))))
        };
        let made = match stop.unless(tokio::time::timeout(wishes.limit, work)).await {
            Err(_) => Err((No::Aborted, "cancelled".into())),
            Ok(Err(_)) => Err((No::Timeout, format!("no audio within {} ms", wishes.limit.as_millis()))),
            Ok(Ok(made)) => made,
        };
        let mut state = self.lock();
        if let Some((_, of)) = state.models.iter_mut().find(|(known, _)| *known == model) {
            match &made {
                Ok(_) => of.watch.answered(),
                Err((No::Aborted, _)) => of.watch.cancelled(ticket),
                Err((no, _)) => {
                    let why = match no {
                        No::RateLimit => Why::RateLimit,
                        No::Timeout => Why::Timeout,
                        _ => Why::Server,
                    };
                    of.watch.failed(why, ticket);
                }
            }
        }
        made
    }

    /// One line for the health report. No text, no key.
    pub fn told(&self) -> String {
        if self.wishes.off.is_some() {
            return "Gemini voice off".into();
        }
        let state = self.lock();
        if let Some(why) = &state.paused {
            return format!("Gemini voice paused ({}); edge-tts speaks", first(why, 80));
        }
        let now = Instant::now();
        let short = |model: Model| model.title().trim_start_matches("Gemini ");
        let left = |made: &Made| made.after.map_or(0, |after| (after - now).as_secs_f64().ceil() as u64);
        let next = state.models.iter().find(|(_, made)| left(made) == 0);
        let next = next.map_or("every model cooling down".into(), |(model, _)| {
            format!("next {}", short(*model))
        });
        let each = state.models.iter().map(|(model, made)| {
            let mut text = format!("{} {}/{}", short(*model), made.good, made.tries);
            if let Some(last) = made.last {
                text += &format!(", last failure {}", last.word());
            }
            if left(made) > 0 {
                text += &format!(", skipped {} s more", left(made));
            }
            text
        });
        format!(
            "Gemini voice {}, {next}; {}; {} fallback{}, {} handed to edge-tts",
            if self.wishes.is_quality { "quality" } else { "economy" },
            each.collect::<Vec<_>>().join("; "),
            state.fell_back,
            if state.fell_back == 1 { "" } else { "s" },
            state.handed_on
        )
    }
}
