//! Gemini or Groq, the main provider (`bridge/groqProvider.ts`). Both speak
//! the same language.
//!
//! - Tried again: a server's own failure, a broken connection, our time limit.
//!   A refused key or request fails at once: on five requests a minute every
//!   wasted try is a real one.
//! - "Too many requests" goes to the fast model once: it has its own quota.
//! - The same question within a minute has the same answer, and two at once
//!   are asked once.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt, Shared, WeakShared};
use jarvis_base::text::first;
use jarvis_base::{found, replaced};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::fault::{ModelFault, Why};
use crate::providers::{Patience, Providers, TRIES};
use crate::talk::{Choice, Later, Provider, Reply, Request, Takes, Tell, Tokens, served_model, tool_calls};
use crate::wire::{Answer, Ask, Lines, Wire};

const TEMPERATURE: f64 = 0.7;
const LONGEST: u64 = 1_500;
/// A plan is given fewer: they wait in the provider's queue.
const LONGEST_WHOLE: u64 = 1_024;
const BEFORE_AGAIN: Duration = Duration::from_millis(100);
const REMEMBERED_FOR: Duration = Duration::from_secs(60);
const REMEMBERED: usize = 64;
/// After two refusals in a row nobody asks for this long.
const PAUSE: Duration = Duration::from_secs(60);
/// A stream may be silent for this long at least.
const LEAST_SILENCE: Duration = Duration::from_secs(60);

type Answered = Result<Reply, ModelFault>;
type Flight = Shared<BoxFuture<'static, Answered>>;

#[derive(Default)]
struct State {
    paused_until: Option<Instant>,
    refusals: u32,
    /// Models without quota for longer than a minute, by the provider's own word.
    resting: HashMap<String, Instant>,
    replies: VecDeque<(u64, Instant, Reply)>,
    flights: HashMap<u64, WeakShared<BoxFuture<'static, Answered>>>,
}

struct Inner {
    settings: Providers,
    patience: Patience,
    wire: Arc<dyn Wire>,
    state: Mutex<State>,
}

pub struct Compatible(Arc<Inner>);

impl Compatible {
    pub fn new(settings: Providers, patience: Patience, wire: Arc<dyn Wire>) -> Self {
        Self(Arc::new(Inner {
            settings,
            patience,
            wire,
            state: Mutex::default(),
        }))
    }

    /// Whether the address, the key and both models are right. Nothing is
    /// written by a model, so it costs nothing.
    ///
    /// # Errors
    /// What is wrong.
    pub async fn check(&self) -> Result<(), ModelFault> {
        let me = &self.0;
        let title = me.settings.main.title();
        let answer = me.post("/models", None, me.patience.usual).await?;
        if !answer.is_good() {
            let status = answer.status;
            let detail = reason(answer).await;
            return Err(ModelFault::new(
                Some(status),
                format!("{title} /models returned {status}: {detail}"),
            ));
        }
        let list = answer.json().await?;
        let Some(models) = list["data"].as_array() else {
            return Err(ModelFault::of(
                Why::BadResponse,
                format!("{title} /models answered without a model list (unexpected JSON)."),
            ));
        };
        for (model, setting) in [
            (&me.settings.brain, "JARVIS_BRAIN_MODEL"),
            (&me.settings.fast, "JARVIS_FAST_MODEL"),
        ] {
            // Gemini lists "models/gemini-3.5-flash".
            let offered = models.iter().filter_map(|m| m["id"].as_str());
            if !offered
                .into_iter()
                .any(|id| id == model || id.strip_suffix(model.as_str()).is_some_and(|b| b.ends_with('/')))
            {
                return Err(ModelFault::of(
                    Why::Model,
                    format!("{title} does not offer the model \"{model}\" ({setting}). Check the name."),
                ));
            }
        }
        Ok(())
    }
}

/// The provider's own words, short. Never the question: it has the key in its head.
async fn reason(answer: Answer) -> String {
    let bytes = answer.whole().await.unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let parsed: Value = serde_json::from_str(&text).unwrap_or_default();
    let body = if parsed.is_array() { &parsed[0] } else { &parsed };
    let said = body["error"]["message"].as_str().filter(|m| !m.is_empty());
    let flat = replaced!(said.unwrap_or(&text), r"\s+", "g", " ");
    if said.is_some() {
        // Gemini begins with fixed words; which quota it is, and when to come back, stand behind them.
        let retry = found!(r"Please retry in [\dhm.]+s", &flat).map(|hit| hit.all().to_owned());
        if let Some(quota) = found!(r"Quota exceeded for metric:[^*]*?(?=\* |$)", &flat) {
            let quota = quota.all().trim();
            let both = match retry {
                Some(retry) if !quota.contains(&retry) => format!("{quota} {retry}"),
                _ => quota.to_owned(),
            };
            return first(&both, 300).to_owned();
        }
    }
    first(&flat, 300).to_owned()
}

/// "Please retry in 16h37m57.5s".
fn wait_told(text: &str) -> Option<Duration> {
    let hit = found!(r"retry in (?:(\d+)h)?(?:(\d+)m(?!s))?(?:([\d.]+)s)?", "i", text)?;
    let part = |n: usize| hit.group(n).map(|digits| digits.parse::<f64>().unwrap_or(0.0));
    let (h, m, s) = (part(1), part(2), part(3));
    h.or(m).or(s)?;
    let seconds = (h.unwrap_or(0.0) * 60.0 + m.unwrap_or(0.0)) * 60.0 + s.unwrap_or(0.0);
    Duration::try_from_secs_f64(seconds).ok()
}

fn after_all_tries(what: &str, last: Option<ModelFault>) -> ModelFault {
    let last = last.unwrap_or_else(|| ModelFault::of(Why::Unknown, "unknown"));
    let message = format!("{what}. Last error: {last}");
    last.told(message)
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tag(&self) -> String {
        format!("[LLM:{}]", self.settings.main.name())
    }

    fn fault(&self, answer: u16, what: &str, detail: &str) -> ModelFault {
        ModelFault::new(Some(answer), format!("{} {what}: {detail}", self.settings.main.title()))
    }

    /// Not while the pause after too many requests lasts.
    fn is_open(&self) -> Result<(), ModelFault> {
        let mut state = self.state();
        let Some(until) = state.paused_until else { return Ok(()) };
        let Some(left) = until
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        else {
            state.paused_until = None;
            state.refusals = 0;
            return Ok(());
        };
        let seconds = left.as_millis().div_ceil(1000);
        Err(ModelFault::of(
            Why::RateLimit,
            format!(
                "{} API rate-limited (circuit broken, retrying in {seconds}s)",
                self.settings.main.title()
            ),
        ))
    }

    /// "Too many requests" for `model`.
    fn refused(&self, model: &str, detail: &str) {
        let mut state = self.state();
        state.refusals += 1;
        if state.refusals >= 2 {
            state.paused_until = Some(Instant::now() + PAUSE);
            tracing::warn!("{} too many requests; not asked for {} s", self.tag(), PAUSE.as_secs());
        }
        if let Some(wait) = wait_told(detail).filter(|wait| *wait > Duration::from_secs(60)) {
            state.resting.insert(model.to_owned(), Instant::now() + wait);
            tracing::warn!("{} {model} has no quota for {} min", self.tag(), wait.as_secs() / 60);
        }
    }

    fn accepted(&self) {
        let mut state = self.state();
        state.refusals = 0;
        state.paused_until = None;
    }

    fn is_resting(&self, model: &str) -> bool {
        self.state()
            .resting
            .get(model)
            .is_some_and(|until| Instant::now() < *until)
    }

    fn first_model(&self, request: &Request) -> String {
        let wanted = request.model.as_deref().map(str::trim).filter(|m| !m.is_empty());
        let wanted = wanted.unwrap_or(&self.settings.brain);
        let fast = &self.settings.fast;
        if !request.exact && self.is_resting(wanted) && !self.is_resting(fast) {
            fast
        } else {
            wanted
        }
        .to_owned()
    }

    fn body(&self, request: &Request, model: &str, longest: u64) -> Value {
        let mut body = json!({
            "model": model,
            "messages": request.messages,
            "temperature": request.temperature.unwrap_or(TEMPERATURE),
            "max_tokens": request.max_tokens.unwrap_or(longest),
        });
        if let Some(effort) = &self.settings.effort {
            body["reasoning_effort"] = effort.as_str().into();
        }
        body
    }

    /// The head of the answer within `limit`.
    async fn post(&self, path: &str, body: Option<Value>, limit: Duration) -> Result<Answer, ModelFault> {
        let ask = Ask {
            url: format!("{}{path}", self.settings.address),
            headers: vec![("Authorization", format!("Bearer {}", self.settings.key.reveal()))],
            body,
        };
        match tokio::time::timeout(limit, self.wire.send(ask)).await {
            Ok(answer) => Ok(answer?),
            Err(_) => Err(too_slow(limit)),
        }
    }

    async fn fetch(self: Arc<Self>, request: Request) -> Answered {
        let fast = &self.settings.fast;
        let mut model = self.first_model(&request);
        let mut moved = false;
        let mut last = None;
        let limit = if request.backup_follows {
            self.patience.before_backup
        } else {
            self.patience.usual
        };

        for attempt in 1..=TRIES {
            let mut body = self.body(&request, &model, LONGEST_WHOLE);
            if !request.tools.is_empty() {
                body["tools"] = json!(request.tools);
                body["tool_choice"] = json!(request.tool_choice.unwrap_or(Choice::Auto));
            }
            let answer = async {
                let answer = self.post("/chat/completions", Some(body), limit).await?;
                let status = answer.status;
                if answer.is_good() {
                    Ok((status, Ok(answer.json().await?)))
                } else {
                    Ok((status, Err(reason(answer).await)))
                }
            };
            // The limit holds for the whole answer: a server that stops in the middle is one that does not answer.
            let answer = tokio::time::timeout(limit, answer)
                .await
                .unwrap_or_else(|_| Err(too_slow(limit)));
            let (status, answer) = match answer {
                Ok(answer) => answer,
                Err(fault) if request.backup_follows && fault.why == Why::Timeout => {
                    let what = format!(
                        "{} Timed out (attempt {attempt} of {TRIES}; not retried, a fallback provider follows)",
                        self.tag()
                    );
                    return Err(after_all_tries(&what, Some(fault)));
                }
                Err(fault) => {
                    tracing::warn!("{} try {attempt} failed: {fault}", self.tag());
                    last = Some(fault);
                    continue;
                }
            };
            let answer = match answer {
                Ok(answer) => answer,
                Err(detail) if status == 429 => {
                    self.refused(&model, &detail);
                    let fault = self.fault(429, "rate-limited (429)", &detail);
                    if request.exact || moved || model == *fast {
                        return Err(fault);
                    }
                    tracing::warn!("{} {fault}; trying the fast model {fast} once", self.tag());
                    model.clone_from(fast);
                    moved = true;
                    last = Some(fault);
                    continue;
                }
                Err(detail) if status >= 500 => {
                    let fault = self.fault(status, &format!("server error {status}"), &detail);
                    tracing::warn!("{} try {attempt} failed: {fault}", self.tag());
                    last = Some(fault);
                    // Too much demand is for one model: the last try asks the fast one (owner's PC, 2026-12-27).
                    if attempt == TRIES - 1 && !request.exact && !self.is_resting(fast) {
                        model.clone_from(fast);
                    }
                    if attempt < TRIES {
                        tokio::time::sleep(BEFORE_AGAIN).await;
                    }
                    continue;
                }
                Err(detail) => return Err(self.fault(status, &format!("API error {status}"), &detail)),
            };
            match self.read(&answer, request.max_tokens.unwrap_or(LONGEST_WHOLE)) {
                Read::Reply(reply) => return Ok(reply),
                Read::Final(fault) => return Err(fault),
                Read::Again(fault) => last = Some(fault),
            }
        }
        Err(after_all_tries(
            &format!("{} All {TRIES} attempts failed", self.tag()),
            last,
        ))
    }

    fn read(&self, answer: &Value, longest: u64) -> Read {
        let title = self.settings.main.title();
        let choice = &answer["choices"][0];
        if choice.is_null() {
            let shown = answer.to_string();
            let what = format!("{title} returned no choices: {}", first(&shown, 300));
            return Read::Again(ModelFault::of(Why::BadResponse, what));
        }
        self.accepted();
        let ended = choice["finish_reason"].as_str().unwrap_or("");
        let calls = tool_calls(&choice["message"]);
        let content = choice["message"]["content"].as_str().unwrap_or("");
        if ended != "tool_calls" && calls.is_empty() && content.is_empty() && ended != "stop" {
            // A model that thinks first spends the limit on thinking. Asking again changes nothing.
            return if ended == "length" {
                Read::Final(ModelFault::of(
                    Why::BadResponse,
                    format!(
                        "{title} used the whole max_tokens budget ({longest}) before answering. Raise the limit, or lower \
                         thinking with JARVIS_LLM_REASONING_EFFORT=minimal."
                    ),
                ))
            } else {
                let ended = if ended.is_empty() { "none" } else { ended };
                Read::Again(ModelFault::of(
                    Why::BadResponse,
                    format!("{title} returned empty content (finish_reason={ended})."),
                ))
            };
        }
        let calls_a_tool = ended == "tool_calls" || !calls.is_empty();
        Read::Reply(Reply {
            content: if calls_a_tool {
                String::new()
            } else {
                content.to_owned()
            },
            tool_calls: calls,
            usage: Some(Tokens::read(&answer["usage"])),
            model: served_model(answer),
        })
    }

    async fn speak(&self, request: &Request, tell: Tell<'_>) -> Result<Option<Tokens>, ModelFault> {
        self.is_open()?;
        let mut lines = self.begin(request).await?;
        let silence = self.patience.usual.max(LEAST_SILENCE);
        // Gemini tells the counts so far with every piece, Groq once at the end: the last ones count.
        let mut counts = None;
        while let Some(piece) = lines.next(silence).await? {
            let told = if piece["x_groq"]["usage"].is_object() {
                &piece["x_groq"]["usage"]
            } else {
                &piece["usage"]
            };
            if told.is_object() {
                counts = Some(Tokens::read(told));
            }
            if let Some(text) = piece["choices"][0]["delta"]["content"]
                .as_str()
                .filter(|text| !text.is_empty())
            {
                tell(text);
            }
        }
        Ok(counts)
    }

    /// A stream that has begun.
    async fn begin(&self, request: &Request) -> Result<Lines, ModelFault> {
        let fast = &self.settings.fast;
        let mut model = self.first_model(request);
        let (mut moved, mut counted) = (false, true);
        let mut last = None;
        let mut attempt = 1;
        while attempt <= TRIES {
            let mut body = self.body(request, &model, LONGEST);
            body["stream"] = true.into();
            if counted {
                body["stream_options"] = json!({ "include_usage": true });
            }
            attempt += 1;
            let answer = match self.post("/chat/completions", Some(body), self.patience.usual).await {
                Ok(answer) => answer,
                Err(fault) => {
                    tracing::warn!("{} a stream did not begin: {fault}", self.tag());
                    last = Some(fault);
                    tokio::time::sleep(BEFORE_AGAIN).await;
                    continue;
                }
            };
            let status = answer.status;
            if answer.is_good() {
                self.accepted();
                return Ok(Lines::new(answer));
            }
            let detail = reason(answer).await;
            if status == 429 {
                self.refused(&model, &detail);
                let fault = self.fault(429, "rate-limited (429)", &detail);
                if request.exact || moved || model == *fast {
                    return Err(fault);
                }
                model.clone_from(fast);
                moved = true;
                last = Some(fault);
            } else if status >= 500 {
                last = Some(self.fault(status, &format!("server error {status}"), &detail));
                tokio::time::sleep(BEFORE_AGAIN).await;
            } else if counted && status == 400 && jarvis_base::hits!("stream_options|include_usage", "i", &detail) {
                // A server that does not know the option is asked without it: no failed try.
                counted = false;
                attempt -= 1;
            } else {
                return Err(self.fault(status, &format!("streaming error {status}"), &detail));
            }
        }
        Err(after_all_tries(
            &format!("{} All {TRIES} stream attempts failed", self.tag()),
            last,
        ))
    }
}

fn too_slow(limit: Duration) -> ModelFault {
    ModelFault::of(Why::Timeout, format!("LLM_TIMEOUT after {}ms", limit.as_millis()))
}

enum Read {
    Reply(Reply),
    /// Asking again may help.
    Again(ModelFault),
    Final(ModelFault),
}

/// The same for two questions that must have the same answer.
fn number_of(request: &Request) -> u64 {
    let mut hasher = DefaultHasher::new();
    request.model.hash(&mut hasher);
    request.exact.hash(&mut hasher);
    request.max_tokens.hash(&mut hasher);
    request.temperature.map(f64::to_bits).hash(&mut hasher);
    json!([request.messages, request.tools, request.tool_choice])
        .to_string()
        .hash(&mut hasher);
    hasher.finish()
}

impl Provider for Compatible {
    fn takes(&self) -> Option<Takes> {
        Some(Takes {
            streaming: true,
            tools: true,
            images: false,
            audio: false,
            own_breaker: true,
        })
    }

    fn ask(&self, request: Request) -> Later<'_, Answered> {
        Box::pin(async move {
            let me = &self.0;
            me.is_open()?;
            let number = number_of(&request);
            // One that gives up early for a backup is not shared with one that tries three times.
            let place = if request.backup_follows { number ^ 1 } else { number };
            let flight: Flight = {
                let mut state = me.state();
                state.replies.retain(|(_, at, _)| at.elapsed() < REMEMBERED_FOR);
                if let Some((_, _, reply)) = state.replies.iter().find(|(known, ..)| *known == number) {
                    return Ok(reply.clone());
                }
                state.flights.retain(|_, flight| flight.upgrade().is_some());
                if let Some(flight) = state.flights.get(&place).and_then(WeakShared::upgrade) {
                    flight
                } else {
                    // It goes on while anybody waits for it, and ends with the last one.
                    let flight = Arc::clone(me).fetch(request).boxed().shared();
                    if let Some(weak) = flight.downgrade() {
                        state.flights.insert(place, weak);
                    }
                    flight
                }
            };
            let reply = flight.await?;
            // A call of a tool has its own number: it is not given twice.
            if !reply.content.is_empty() && reply.tool_calls.is_empty() {
                let mut state = me.state();
                if !state.replies.iter().any(|(known, ..)| *known == number) {
                    state.replies.push_back((number, Instant::now(), reply.clone()));
                    if state.replies.len() > REMEMBERED {
                        state.replies.pop_front();
                    }
                }
            }
            Ok(reply)
        })
    }

    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<Option<Tokens>, ModelFault>> {
        Box::pin(async move { self.0.speak(&request, tell).await })
    }
}
