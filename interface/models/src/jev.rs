//! Jev, who answers yes or no, and how sure it is (`core/decisions/jevClient.ts`).
//! Off until the owner switches it on. It never stops JARVIS: whoever asks goes
//! on without it. Only its yes and no are used today, not its choices and marks.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::replaced;
use jarvis_base::secrets::{Secret, redact, redact_value};
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::breaker::Breaker;
use crate::fault::{ModelFault, Why};
use crate::providers::Providers;
use crate::route::{Category, Routes, Source};
use crate::usage::{Record, Usage};
use crate::wire::{Ask, Wire};

const HOUR: Duration = Duration::from_secs(3_600);

/// What Jev is asked.
#[derive(Clone, Debug)]
pub struct YesNo {
    /// All it may go by.
    pub state: Value,
    pub instructions: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
}

#[derive(Default)]
struct Now {
    calls: VecDeque<Instant>,
    /// Not asked again until JARVIS starts anew: the key, the money or the model is wrong.
    paused: Option<String>,
}

pub struct Jev {
    address: String,
    key: Secret,
    model: String,
    limit: Duration,
    /// Only where nothing is kept.
    keeps_nothing: bool,
    an_hour: usize,
    wire: Arc<dyn Wire>,
    usage: Arc<Usage>,
    breaker: Mutex<Breaker>,
    now: Mutex<Now>,
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Jev {
    /// `None`: the owner has not switched it on, or chose a model for reviews.
    pub fn of(settings: &Settings, wire: Arc<dyn Wire>, usage: Arc<Usage>) -> Option<Self> {
        let providers = Providers::of(settings);
        let routes = Routes {
            settings,
            providers: &providers,
        };
        let is_chosen = routes.of(Category::Review, None).source == Source::Config;
        if is_chosen || !settings.is_true("JARVIS_JEV_ENABLED") {
            return None;
        }
        let address = settings
            .text("JARVIS_JEV_BASE_URL")
            .unwrap_or("https://openrouter.ai/api");
        let keeps = settings.text("JARVIS_JEV_ZDR").unwrap_or_default();
        Some(Self {
            address: address.trim_end_matches('/').to_owned(),
            key: settings.secret("JARVIS_JEV_API_KEY"),
            model: settings
                .text("JARVIS_JEV_MODEL")
                .unwrap_or("typesafe/jev-1.13")
                .to_owned(),
            limit: Duration::from_millis(settings.whole("JARVIS_JEV_TIMEOUT_MS", 4_000, 100, 60_000)),
            keeps_nothing: !keeps.eq_ignore_ascii_case("false"),
            an_hour: settings.whole("JARVIS_JEV_MAX_CALLS_PER_HOUR", 120, 1, 100_000) as usize,
            wire,
            usage,
            breaker: Mutex::new(Breaker::new("jev", settings)),
            now: Mutex::default(),
        })
    }

    /// How likely it is a yes, from 0 to 1. `None`: Jev would not say.
    ///
    /// # Errors
    /// Why there is no answer, in a word.
    pub async fn decide(&self, question: &YesNo) -> Result<Option<f64>, &'static str> {
        if self.key.is_empty() {
            return Err("no_key");
        }
        {
            let mut now = lock(&self.now);
            if now.paused.is_some() {
                return Err("paused");
            }
            while now.calls.front().is_some_and(|at| at.elapsed() >= HOUR) {
                now.calls.pop_front();
            }
            if now.calls.len() >= self.an_hour {
                return Err("limit");
            }
        }
        let ticket = lock(&self.breaker).admit(true).map_err(|_| "breaker_open")?;
        lock(&self.now).calls.push_back(Instant::now());

        let begun = Instant::now();
        let mut record = Record {
            category: "unspecified".into(),
            provider: "openrouter-decisions".into(),
            model: self.model.clone(),
            ..Record::default()
        };
        let got = tokio::time::timeout(self.limit, self.ask(question, &mut record)).await;
        let got = got.unwrap_or_else(|_| {
            let limit = self.limit.as_millis();
            Err((
                "timeout",
                ModelFault::of(Why::Timeout, format!("no answer within {limit} ms")),
            ))
        });
        record.latency_ms = u64::try_from(begun.elapsed().as_millis()).unwrap_or(u64::MAX);
        record.ok = got.is_ok();
        let got = match got {
            Ok(yes) => {
                lock(&self.breaker).answered();
                Ok(yes)
            }
            Err((word, fault)) => {
                let why = self.without_key(fault.message());
                lock(&self.breaker).failed(fault.why, ticket);
                if matches!(word, "auth" | "payment" | "not_found") {
                    tracing::warn!("Jev is not asked again before the next start: {word} ({why})");
                    lock(&self.now).paused = Some(word.to_owned());
                }
                tracing::warn!("Jev did not answer: {word} ({why})");
                record.error = Some(first(&format!("{word}: {why}"), 200).to_owned());
                Err(word)
            }
        };
        self.usage.note(record);
        got
    }

    fn without_key(&self, text: &str) -> String {
        let text = redact(&text.replace(self.key.reveal(), "[key]"));
        first(&replaced!(&text, r"\s+", "g", " "), 200).to_owned()
    }

    async fn ask(&self, question: &YesNo, record: &mut Record) -> Result<Option<f64>, (&'static str, ModelFault)> {
        let mut body = json!({
            "model": self.model,
            "state": redact_value(question.state.clone()),
            "questions": {"met": {
                "type": "noul", "instructions": question.instructions,
                "criteria": {"true": question.yes, "false": question.no},
            }},
        });
        if self.keeps_nothing {
            body["provider"] = json!({"zdr": true});
        }
        let ask = Ask {
            url: format!("{}/alpha/decisions", self.address),
            headers: vec![("Authorization", format!("Bearer {}", self.key.reveal()))],
            body: Some(body),
        };
        let answer = self
            .wire
            .send(ask)
            .await
            .map_err(|fault| ("network", ModelFault::from(fault)))?;
        let status = answer.status;
        if !answer.is_good() {
            let data = answer.json().await.unwrap_or_default();
            let message = data["error"]["message"].as_str().unwrap_or("no reason given");
            let fault = ModelFault::new(Some(status), format!("HTTP {status}: {message}"));
            let word = match status {
                401 | 403 => "auth",
                402 => "payment",
                404 => "not_found",
                413 => "too_large",
                429 => "rate_limit",
                503 | 529 => "busy",
                500.. => "server",
                _ => "invalid_request",
            };
            return Err((word, fault));
        }
        let bad = |what: &str| {
            (
                "invalid_answer",
                ModelFault::of(Why::BadResponse, format!("invalid answer: {what}")),
            )
        };
        let data = answer.json().await.map_err(|_| bad("it is not JSON"))?;
        let usage = &data["usage"];
        let count = |name: &str| usage[name].as_f64().map(|n| n as u64);
        let (Some(asked), Some(said)) = (count("input_tokens"), count("output_tokens")) else {
            return Err(bad("no usage token counts"));
        };
        let model = data["model"].as_str().filter(|model| !model.is_empty());
        record.served_model = Some(model.ok_or_else(|| bad("no model"))?.to_owned());
        (record.prompt_tokens, record.completion_tokens) = (Some(asked), Some(said));
        let met = &data["answers"]["met"];
        match met["type"].as_str() {
            Some("refusal") => Ok(None),
            Some("noul") => {
                let yes = met["noul"].as_f64().filter(|yes| (0.0..=1.0).contains(yes));
                yes.map(Some).ok_or_else(|| bad("the answer does not fit its question"))
            }
            _ => Err(bad("the answer does not fit its question")),
        }
    }
}
