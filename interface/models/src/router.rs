//! Who is asked, in which order (`bridge/modelRouter.ts`).
//!
//! Ordinary questions go to the first provider, and to the backup when it
//! fails. Work with a model the owner chose goes there; a strict route (writing
//! and checking code) is answered by that model or by nobody. A key or a
//! password in a question is replaced before anyone gets it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::settings::Settings;
use serde_json::Value;
use tokio::time::Instant;

use crate::backup::Backup;
use crate::breaker::{Breaker, Ticket};
use crate::claude::Claude;
use crate::compatible::Compatible;
use crate::fault::{ModelFault, Rule, Why};
use crate::providers::{Patience, Providers};
use crate::route::{Category, Route, Routes, Source, bare};
use crate::status::Status;
use crate::talk::{Content, Provider, Reply, Request, Tell, Tokens};
use crate::turn::Turn;
use crate::usage::{Record, Usage};
use crate::wire::Wire;

type Asked = Arc<dyn Provider>;

pub struct Router {
    settings: Settings,
    providers: Providers,
    first: String,
    /// In the order they are asked.
    order: Vec<(String, Asked)>,
    /// Asked only when a setting names them: a key in `.env` never moves an
    /// ordinary question to another provider.
    named: HashMap<String, Asked>,
    breakers: Mutex<HashMap<String, Breaker>>,
    pub usage: Arc<Usage>,
    pub status: Status,
    pub turn: Turn,
}

/// What one call has asked so far: nobody is asked twice for the same, and one
/// that failed as a whole is not asked again with another model.
#[derive(Default)]
struct Tried {
    pairs: HashSet<(usize, String)>,
    whole: HashSet<usize>,
    names: Vec<String>,
}

/// One provider is one, whatever name it has.
fn number_of(provider: &Asked) -> usize {
    Arc::as_ptr(provider).cast::<()>() as usize
}

impl Tried {
    /// The backup always sends its own model, so for it every question is the same pair.
    fn pair(provider: &Asked, model: Option<&str>) -> (usize, String) {
        let model = if provider.own_model().is_some() {
            ""
        } else {
            model.unwrap_or("")
        };
        (number_of(provider), model.trim().to_lowercase())
    }

    fn may(&self, provider: &Asked, model: Option<&str>) -> bool {
        !self.whole.contains(&number_of(provider)) && !self.pairs.contains(&Self::pair(provider, model))
    }

    fn mark(&mut self, name: &str, provider: &Asked, model: Option<&str>) {
        self.pairs.insert(Self::pair(provider, model));
        self.names
            .push(model.map_or_else(|| name.to_owned(), |model| format!("{name}:{model}")));
    }

    fn gave_up(&mut self, provider: &Asked) {
        self.whole.insert(number_of(provider));
    }
}

/// The time for the providers' work. It stands still while a call waits for the owner.
struct Limit {
    left: Duration,
    /// Said when it is over.
    what: String,
}

/// A route whose own model did not answer.
struct Lost<'r> {
    route: &'r Route,
    fault: ModelFault,
}

/// How one question goes through the order.
#[derive(Default)]
struct Way<'r> {
    /// Only this provider.
    only: Option<&'r str>,
    lost: Option<&'r Lost<'r>>,
    limit: Option<&'r mut Limit>,
    /// Before each provider, as a route's call does; its setting is for the words.
    waits_as: Option<&'r str>,
    /// The first provider's wait is over already.
    has_waited: bool,
}

/// A call that is under way. Dropped without an outcome, the trial's place is free again.
struct Sent<'r> {
    router: &'r Router,
    name: &'r str,
    ticket: Ticket,
    since: Instant,
    over: bool,
}

impl Sent<'_> {
    fn over(mut self, outcome: Result<(), &ModelFault>) {
        self.over = true;
        match outcome {
            Ok(()) => self.router.breaker(self.name, Breaker::answered),
            Err(fault) if fault.why == Why::Aborted => {
                self.router.breaker(self.name, |b| b.cancelled(self.ticket));
            }
            Err(fault) => self.router.breaker(self.name, |b| b.failed(fault.why, self.ticket)),
        }
    }
}

impl Drop for Sent<'_> {
    fn drop(&mut self) {
        if !self.over {
            self.router.breaker(self.name, |b| b.cancelled(self.ticket));
        }
    }
}

/// What `Router::check` found out about one provider.
#[derive(Clone, Debug)]
pub struct Checked {
    pub title: &'static str,
    pub models: Vec<String>,
    pub result: Result<(), ModelFault>,
}

impl Checked {
    fn new(title: &'static str, models: Vec<String>, result: Result<(), ModelFault>) -> Self {
        Self { title, models, result }
    }
}

/// How a call is written down.
#[derive(Clone, Copy, Default)]
struct Kind {
    streamed: bool,
    by_backup: bool,
}

impl Router {
    /// Asks each provider that has a key whether its address, the key and the
    /// models are right. No model writes anything, so it costs nothing.
    pub async fn check(settings: &Settings, wire: &Arc<dyn Wire>) -> Vec<Checked> {
        let providers = Providers::of(settings);
        let mut all = Vec::new();
        if let Some(models) = &providers.claude {
            let result = Claude::of(settings, Arc::clone(wire)).check(&models.brain).await;
            all.push(Checked::new("Claude", vec![models.brain.clone()], result));
        }
        let title = providers.main.title();
        let models = vec![providers.brain.clone(), providers.fast.clone()];
        let result = if providers.key.is_empty() {
            Err(ModelFault::of(Why::Auth, "no key is set"))
        } else {
            Compatible::new(providers.clone(), Patience::of(settings), Arc::clone(wire))
                .check()
                .await
        };
        all.push(Checked::new(title, models, result));
        let backup = Backup::of(settings, Arc::clone(wire));
        if backup.is_ready() {
            let result = backup.check().await;
            all.push(Checked::new(
                "Backup",
                vec![backup.own_model().unwrap_or_default().to_owned()],
                result,
            ));
        }
        all
    }

    /// The providers of the settings. `data`: the folder of JARVIS's data.
    pub fn new(settings: Settings, wire: &Arc<dyn Wire>, data: &Path) -> Self {
        let providers = Providers::of(&settings);
        let patience = Patience::of(&settings);
        let main: Asked = Arc::new(Compatible::new(providers.clone(), patience, Arc::clone(wire)));
        let claude: Asked = Arc::new(Claude::of(&settings, Arc::clone(wire)));
        let backup: Asked = Arc::new(Backup::of(&settings, Arc::clone(wire)));
        let mut order = Vec::new();
        if providers.claude.is_some() {
            order.push(("anthropic".to_owned(), Arc::clone(&claude)));
        }
        if providers.claude.is_none() || !providers.key.is_empty() {
            order.push((providers.main.name().to_owned(), main));
        }
        order.push(("openai".to_owned(), backup));
        let named = HashMap::from([("anthropic".to_owned(), claude)]);
        Self::with(settings, providers, order, named, data)
    }

    /// With providers of one's own; the first in `order` is asked first.
    pub fn with(
        settings: Settings,
        providers: Providers,
        order: Vec<(String, Asked)>,
        named: HashMap<String, Asked>,
        data: &Path,
    ) -> Self {
        Self {
            first: order.first().map_or_else(String::new, |(name, _)| name.clone()),
            usage: Arc::new(Usage::new(data, &settings)),
            status: Status::new(&providers),
            turn: Turn::new(&settings),
            breakers: Mutex::default(),
            settings,
            providers,
            order,
            named,
        }
    }

    pub fn routes(&self) -> Routes<'_> {
        Routes {
            settings: &self.settings,
            providers: &self.providers,
        }
    }

    fn breaker<T>(&self, name: &str, with: impl FnOnce(&mut Breaker) -> T) -> T {
        let mut all: MutexGuard<'_, _> = self.breakers.lock().unwrap_or_else(PoisonError::into_inner);
        with(
            all.entry(name.to_owned())
                .or_insert_with(|| Breaker::new(name, &self.settings)),
        )
    }

    fn in_order(&self, name: &str) -> Option<&Asked> {
        self.order
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, provider)| provider)
    }

    /// The provider a route names. "default" is the first one.
    fn of_route<'r>(&'r self, route: &'r Route) -> (&'r str, Option<&'r Asked>) {
        let name = if route.is_default() {
            self.first.as_str()
        } else {
            route.provider.as_str()
        };
        (name, self.named.get(&route.provider).or_else(|| self.in_order(name)))
    }

    fn is_named_only(&self, route: &Route) -> bool {
        self.named.contains_key(&route.provider)
    }

    /// The model `name` gets for this route. One only a setting names gets it as it stands.
    fn model_of(&self, route: &Route, name: &str) -> String {
        if self.is_named_only(route) {
            return route.model.clone();
        }
        self.providers.model_for(name, Some(&route.model)).unwrap_or_default()
    }

    /// Whether this provider may be asked this now: what it can take, its
    /// pause, its limit for a minute. A question that is refused is not sent.
    fn admit<'r>(&'r self, name: &'r str, provider: &Asked, request: &Request) -> Result<Sent<'r>, ModelFault> {
        let takes = provider.takes();
        if let Some(takes) = takes {
            let needs = Needs::of(request);
            let no = |what: &str| {
                let what = format!("Provider \"{name}\" cannot take this request: {what}.");
                Err(ModelFault::of(Why::BadRequest, what))
            };
            if needs.image && !takes.images {
                return no("no image input");
            }
            if needs.audio && !takes.audio {
                return no("no audio input");
            }
            if !needs.other.is_empty() {
                let parts: Vec<String> = needs.other.iter().map(|part| format!("\"{part}\"")).collect();
                return no(&format!("its adapter sends no {} part", parts.join(", ")));
            }
            if !request.tools.is_empty() && !takes.tools {
                return no("no tool calling");
            }
        }
        let ticket = self.breaker(name, |b| b.admit(!takes.is_some_and(|t| t.own_breaker)))?;
        Ok(Sent {
            router: self,
            name,
            ticket,
            since: Instant::now(),
            over: false,
        })
    }

    fn write_down(
        &self,
        request: &Request,
        provider: &str,
        since: Instant,
        kind: Kind,
        outcome: Result<(Option<Tokens>, Option<&str>), &ModelFault>,
    ) {
        let (counts, served) = outcome.unwrap_or_default();
        let counts = counts.unwrap_or_default();
        let record = Record {
            category: request.category.map_or("unspecified", Category::name).to_owned(),
            provider: provider.to_owned(),
            model: request.model.clone().unwrap_or_else(|| "(provider default)".into()),
            correlation_id: request.trace.clone(),
            latency_ms: u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX),
            ok: outcome.is_ok(),
            fallback_used: kind.by_backup,
            streamed: kind.streamed,
            agent_role: request.agent.clone(),
            served_model: served.map(str::to_owned),
            prompt_tokens: counts.prompt_tokens,
            completion_tokens: counts.completion_tokens,
            error: outcome.err().map(|fault| fault.short(200).to_owned()),
            at: jarvis_base::time::iso(jarvis_base::time::now_ms()),
            estimated_cost_usd: None,
        };
        let count = |n: Option<u64>| n.map_or("?".into(), |n| n.to_string());
        tracing::info!(
            "[LLM usage] {provider} {}{} {}: {} in / {} out tokens, {} ms{}{}",
            record.model,
            record
                .served_model
                .as_ref()
                .filter(|m| **m != record.model)
                .map(|m| format!(" → {m}"))
                .unwrap_or_default(),
            record.category,
            count(record.prompt_tokens),
            count(record.completion_tokens),
            record.latency_ms,
            if record.ok { "" } else { ", failed" },
            if record.streamed { ", streamed" } else { "" },
        );
        self.usage.note(record);
    }

    /// One provider, one question, with what becomes of it written down.
    async fn send(
        &self,
        name: &str,
        provider: &Asked,
        request: &Request,
        limit: Option<&mut Limit>,
        tried: &mut Tried,
    ) -> Result<Reply, ModelFault> {
        let sent = match self.admit(name, provider, request) {
            Ok(sent) => sent,
            Err(fault) => {
                tried.gave_up(provider);
                return Err(fault);
            }
        };
        tried.mark(name, provider, request.model.as_deref());
        let work = provider.ask(request.clone());
        let result = tokio::select! {
            biased;
            () = request.stop.stopped() => Err(stopped(request)),
            result = within(limit, work) => result,
        };
        self.note_health(name, result.as_ref().map(drop));
        if let Err(fault) = &result
            && !fault.why.is_about_the_model()
            && fault.why != Why::Aborted
        {
            tried.gave_up(provider);
        }
        if let Err(fault) = &result
            && name != self.first
            && matches!(fault.status, Some(401..=403))
        {
            self.breaker(name, Breaker::refused_us);
        }
        // The owner's own limit is no failure of the provider.
        match &result {
            Err(fault) if fault.rule == Some(Rule::TimeLimit) => drop(sent),
            other => sent.over(other.as_ref().map(drop)),
        }
        result
    }

    fn note_health(&self, name: &str, outcome: Result<(), &ModelFault>) {
        match outcome {
            Ok(()) => self.status.answered(name),
            Err(fault) => self.status.failed(name, fault),
        }
    }

    /// The route the owner set for this question. Without one nothing changes.
    fn chosen(&self, request: &Request) -> Option<Route> {
        let (routes, category) = (self.routes(), request.category?);
        let route = routes
            .inherited(category, request.route_as.as_deref())
            .unwrap_or_else(|| routes.of(category, request.agent.as_deref()));
        (route.source == Source::Config).then_some(route)
    }

    /// Asks a model.
    ///
    /// # Errors
    /// Nobody answered, or the one that had to did not.
    pub async fn ask(&self, request: Request) -> Result<Reply, ModelFault> {
        let request = request.redacted();
        match self.chosen(&request) {
            Some(route) => self.by_route(&route, &request, &mut Tried::default()).await,
            None => {
                self.turn.wait(request.background, &request.stop, None, "", "").await?;
                self.in_turn(
                    &request,
                    &mut Tried::default(),
                    Way {
                        has_waited: true,
                        ..Way::default()
                    },
                )
                .await
            }
        }
    }

    /// Asks for one kind of work with that kind's model, time and length, also
    /// when the owner set none of them.
    ///
    /// # Errors
    /// Nobody answered in time, or the one that had to did not.
    pub async fn ask_for(&self, category: Category, request: Request) -> Result<Reply, ModelFault> {
        let route = self.routes().of(category, None);
        let mut request = request.redacted();
        self.wait_for_talk(&route, &request).await?;
        request.model = Some(route.model.clone());
        request.max_tokens = request.max_tokens.or(Some(route.max_tokens));
        request.category = Some(category);
        request.exact |= route.strict;
        let ms = route.timeout_ms;
        let mut limit = Limit {
            left: route.timeout(),
            what: format!("{} call timed out after {ms} ms", category.name()),
        };
        let mut tried = Tried::default();
        let reply = self
            .first_try(&route, &request, &mut tried, Some(&mut limit), !route.strict)
            .await;
        self.strictly(&route, reply)
    }

    /// The route's own provider and model. `others`: a route that names nobody
    /// may be answered by the whole order.
    async fn first_try(
        &self,
        route: &Route,
        request: &Request,
        tried: &mut Tried,
        limit: Option<&mut Limit>,
        others: bool,
    ) -> Result<Reply, ModelFault> {
        self.can_be_exact(route)?;
        let (name, provider) = self.of_route(route);
        let Some(provider) = provider else {
            return Err(ModelFault::of(
                Why::Unknown,
                format!(
                    "The {} setting names provider \"{name}\", which is not configured.",
                    route.key
                ),
            ));
        };
        if self.is_named_only(route) {
            let since = Instant::now();
            let reply = self.send(name, provider, request, limit, tried).await;
            self.write_down(request, name, since, Kind::default(), told(&reply));
            return reply;
        }
        let way = Way {
            only: (!(others && route.is_default())).then_some(name),
            limit,
            waits_as: Some(&route.key),
            has_waited: true,
            ..Way::default()
        };
        self.in_turn(request, tried, way).await
    }

    /// A strict route's reply must come from its model, as the provider says. Its failure says that nobody else was asked.
    fn strictly(&self, route: &Route, reply: Result<Reply, ModelFault>) -> Result<Reply, ModelFault> {
        if !route.strict {
            return reply;
        }
        reply
            .and_then(|reply| self.is_the_one(route, &reply).map(|()| reply))
            .map_err(|fault| strict(route, fault))
    }

    /// The owner's own model for this work. When it fails, those who were not
    /// asked yet answer, unless the route is strict.
    async fn by_route(&self, route: &Route, request: &Request, tried: &mut Tried) -> Result<Reply, ModelFault> {
        self.wait_for_talk(route, request).await?;
        let mut limit = route.explicit_timeout.then(|| Limit {
            left: route.timeout(),
            what: format!("{} call timed out after {} ms", route.key, route.timeout_ms),
        });
        let own = self.for_route(route, request);
        let reply = self.first_try(route, &own, tried, limit.as_mut(), false).await;
        if route.strict {
            return self
                .strictly(route, reply)
                .map_err(|fault| unless_stopped(request, fault));
        }
        let fault = match reply {
            Ok(reply) => return Ok(reply),
            Err(fault) if request.stop.is_stopped() => return Err(fault),
            Err(fault) => fault,
        };
        self.after_the_route(route, &fault, tried);
        let lost = Lost { route, fault };
        let way = Way {
            lost: Some(&lost),
            waits_as: Some(&route.key),
            ..Way::default()
        };
        self.in_turn(request, tried, way).await
    }

    fn for_route(&self, route: &Route, request: &Request) -> Request {
        let mut own = request.clone();
        own.model = Some(route.model.clone());
        own.max_tokens = own.max_tokens.or(route.explicit_max_tokens.then_some(route.max_tokens));
        own.exact |= route.strict;
        own
    }

    fn after_the_route(&self, route: &Route, fault: &ModelFault, tried: &mut Tried) {
        // It did not answer in the owner's time: it is asked nothing more, with any model.
        if fault.rule == Some(Rule::TimeLimit)
            && let (_, Some(provider)) = self.of_route(route)
        {
            tried.gave_up(provider);
        }
        tracing::warn!(
            "{} ({}:{}) failed ({}); answering with the default model",
            route.key,
            route.provider,
            route.model,
            fault.short(120)
        );
    }

    /// The first provider, then the others.
    async fn in_turn(&self, request: &Request, tried: &mut Tried, mut way: Way<'_>) -> Result<Reply, ModelFault> {
        // Someone who asks for one provider is never answered by another one.
        let order: Vec<(&str, &Asked)> = self
            .order
            .iter()
            .map(|(name, provider)| (name.as_str(), provider))
            .filter(|(name, provider)| match way.only {
                Some(only) => *name == only,
                None => *name == self.first || (provider.is_ready() && !self.breaker(name, |b| b.is_no_use())),
            })
            .collect();
        let since = Instant::now();
        let mut last = None;
        let mut asked = 0;
        // Each once. One that was slow just now goes to the end, and is asked there
        // when nobody else could answer.
        let mut turn: VecDeque<(&str, &Asked, bool)> =
            order.iter().map(|&(name, asked)| (name, asked, false)).collect();
        while let Some((name, provider, was_left)) = turn.pop_front() {
            let is_last = turn.is_empty();
            let mut own = request.clone();
            own.model = self.providers.model_for(name, request.model.as_deref());
            if !tried.may(provider, own.model.as_deref()) {
                continue;
            }
            // It did not answer in time just now, and a backup follows: nobody waits again.
            if !is_last
                && !was_left
                && let Some(left) = self.breaker(name, |b| b.slow_for())
            {
                tracing::info!("{name} did not answer recently; skipped for {} s more", left.as_secs());
                last = Some(ModelFault::of(
                    Why::Timeout,
                    format!("{name} skipped: it timed out recently"),
                ));
                turn.push_back((name, provider, true));
                continue;
            }
            if let Some(setting) = way.waits_as
                && !std::mem::take(&mut way.has_waited)
            {
                let limit = self.routes().longest_wait();
                self.turn
                    .wait(request.background, &request.stop, limit, setting, name)
                    .await?;
            }
            own.backup_follows = !is_last;
            let start = Instant::now();
            let before = tried.names.len();
            let reply = self.send(name, provider, &own, way.limit.as_deref_mut(), tried).await;
            let was_sent = tried.names.len() > before;
            asked += usize::from(was_sent);
            let fault = match reply {
                Ok(reply) => {
                    let failed = way
                        .lost
                        .map(|lost| self.of_route(lost.route).0)
                        .or((name != order[0].0).then_some(order[0].0));
                    if let Some(failed) = failed {
                        tracing::warn!("{failed} failed; answered by {name}");
                        self.status.backup_answered(failed, name);
                    }
                    let kind = Kind {
                        by_backup: failed.is_some(),
                        streamed: false,
                    };
                    self.write_down(&own, name, since, kind, Ok((reply.usage, reply.model.as_deref())));
                    return Ok(reply);
                }
                Err(fault) => fault,
            };
            // Stopped, or out of time: nobody else is asked.
            if fault.why == Why::Aborted || fault.rule == Some(Rule::TimeLimit) {
                return Err(fault);
            }
            if !is_last {
                tracing::warn!("{name} failed ({}); trying the next", fault.short(200));
                if was_sent {
                    self.write_down(&own, name, start, Kind::default(), Err(&fault));
                }
            }
            last = Some(fault);
        }

        let by_backup = way.lost.is_some() || order.len() > 1;
        let last_name = order.last().map_or("none", |(name, _)| name);
        let kind = Kind {
            by_backup,
            streamed: false,
        };
        let Some(lost) = way.lost else {
            let fault = last.unwrap_or_else(|| {
                let name = way.only.unwrap_or(&self.first);
                ModelFault::of(
                    Why::Unknown,
                    format!("LLM Provider '{name}' is not registered or supported."),
                )
            });
            self.write_down(request, last_name, since, kind, Err(&fault));
            return Err(fault);
        };
        let fault = if asked > 0 { last } else { None }.unwrap_or_else(|| lost.fault.clone());
        if asked > 0 {
            self.write_down(request, last_name, since, kind, Err(&fault));
        }
        let names = if tried.names.is_empty() {
            "none left".into()
        } else {
            tried.names.join(", ")
        };
        let what = format!(
            "{}: every eligible provider failed ({names}); last error: {fault}",
            lost.route.key
        );
        Err(fault.told(what))
    }

    /// Before a route's call. A provider the owner's talk does not use is not held.
    async fn wait_for_talk(&self, route: &Route, request: &Request) -> Result<(), ModelFault> {
        let talks =
            route.provider == self.first || self.routes().of(Category::Conversation, None).provider == route.provider;
        if self.is_named_only(route) && !talks {
            return Ok(());
        }
        let target = if route.is_default() {
            "the default provider"
        } else {
            &route.provider
        };
        let limit = self.routes().longest_wait();
        self.turn
            .wait(request.background, &request.stop, limit, &route.key, target)
            .await
    }

    /// A strict route must be sent with exactly its model, or not at all.
    fn can_be_exact(&self, route: &Route) -> Result<(), ModelFault> {
        let (name, Some(provider)) = self.of_route(route) else {
            return Ok(());
        };
        if !route.strict {
            return Ok(());
        }
        let wanted = self.model_of(route, name);
        let sends = provider.own_model().unwrap_or(&wanted);
        let what = if provider.own_model().is_some() && bare(sends) != bare(&wanted) {
            format!(
                "{} names {name}:{wanted}, but the OpenAI-compatible provider always sends JARVIS_FALLBACK_MODEL \
                 ({sends}); not sent",
                route.key
            )
        } else if bare(sends) != bare(&route.model) {
            format!(
                "{} names the model {}, but {name} would send {sends} instead; not sent",
                route.key, route.model
            )
        } else {
            return Ok(());
        };
        Err(ModelFault::of(Why::BadRequest, what))
    }

    /// What was asked for is no proof: only what the provider says counts.
    fn is_the_one(&self, route: &Route, reply: &Reply) -> Result<(), ModelFault> {
        let (name, provider) = self.of_route(route);
        let sent = self.model_of(route, name);
        let no = |what: String| {
            Err(ModelFault::of(
                Why::OtherModel,
                format!("model identity not confirmed: {name} {what}"),
            ))
        };
        let Some(served) = &reply.model else {
            return no(format!("did not report which model answered (asked for {sent})"));
        };
        let mut names = provider.map(|p| p.names_of(&sent)).unwrap_or_default();
        names.push(sent.clone());
        if names.iter().any(|name| bare(name) == bare(served)) {
            return Ok(());
        }
        no(format!("answered with {served}, not {sent}"))
    }

    // ── In pieces ────────────────────────────────────────────────────────────

    /// The reply in pieces as they come. When a stream fails before its first
    /// word, the question is answered once more as a whole, by whoever can.
    ///
    /// # Errors
    /// Nobody answered, or the reply broke off after some words: those were
    /// spoken already, so it is not begun again.
    pub async fn stream(&self, request: Request, tell: Tell<'_>) -> Result<(), ModelFault> {
        let request = request.redacted();
        let mut tried = Tried::default();
        let Some(route) = self.chosen(&request) else {
            self.turn.wait(request.background, &request.stop, None, "", "").await?;
            return self.stream_first(&request, &mut tried, None, tell).await;
        };
        let (name, provider) = self.of_route(&route);
        let provider = provider.filter(|p| p.takes().is_none_or(|takes| takes.streaming));
        // A strict answer is shown only when it is certain which model wrote it.
        let Some(provider) = provider.filter(|_| !route.strict) else {
            let reply = self.by_route(&route, &request, &mut tried).await?;
            whole(&reply, tell);
            return Ok(());
        };
        self.wait_for_talk(&route, &request).await?;
        let mut own = self.for_route(&route, &request);
        own.model = Some(self.model_of(&route, name));
        let silence = route.explicit_timeout.then(|| (route.timeout(), route.key.as_str()));
        let mut spoken = false;
        let mut words = |text: &str| {
            spoken = true;
            tell(text);
        };
        let done = self
            .speak(name, provider, &own, &mut tried, silence, false, &mut words)
            .await;
        let Err(fault) = done else { return Ok(()) };
        if spoken || request.stop.is_stopped() {
            return Err(fault);
        }
        self.after_the_route(&route, &fault, &mut tried);
        let lost = Lost { route: &route, fault };
        self.stream_first(&request, &mut tried, Some(&lost), tell).await
    }

    async fn stream_first(
        &self,
        request: &Request,
        tried: &mut Tried,
        lost: Option<&Lost<'_>>,
        tell: Tell<'_>,
    ) -> Result<(), ModelFault> {
        let waits_as = lost.map(|lost| lost.route.key.as_str());
        let way = |has_waited| Way {
            lost,
            waits_as,
            has_waited,
            ..Way::default()
        };
        let mut own = request.clone();
        own.model = self.providers.model_for(&self.first, request.model.as_deref());
        let Some(provider) = self
            .in_order(&self.first)
            .filter(|p| tried.may(p, own.model.as_deref()))
        else {
            whole(&self.in_turn(request, tried, way(false)).await?, tell);
            return Ok(());
        };
        if let Some(setting) = waits_as {
            let limit = self.routes().longest_wait();
            self.turn
                .wait(request.background, &request.stop, limit, setting, &self.first)
                .await?;
        }
        let mut spoken = false;
        let mut words = |text: &str| {
            spoken = true;
            tell(text);
        };
        let done = self
            .speak(&self.first, provider, &own, tried, None, lost.is_some(), &mut words)
            .await;
        match done {
            Ok(()) => {
                if let Some(lost) = lost {
                    self.status.backup_answered(self.of_route(lost.route).0, &self.first);
                }
                Ok(())
            }
            Err(fault) if spoken || request.stop.is_stopped() => Err(fault),
            Err(fault) => {
                tracing::warn!(
                    "the stream from {} failed ({}); answering without it",
                    self.first,
                    fault.short(200)
                );
                if lost.is_none() {
                    // A stream that fails is asked once more as a whole, from the first provider on.
                    *tried = Tried::default();
                }
                whole(&self.in_turn(request, tried, way(true)).await?, tell);
                Ok(())
            }
        }
    }

    /// One provider's stream. `silence`: it ends when nothing comes for so long.
    #[allow(clippy::too_many_arguments, reason = "one place calls it with a route, one without")]
    async fn speak(
        &self,
        name: &str,
        provider: &Asked,
        request: &Request,
        tried: &mut Tried,
        silence: Option<(Duration, &str)>,
        by_backup: bool,
        tell: Tell<'_>,
    ) -> Result<(), ModelFault> {
        let kind = Kind {
            streamed: true,
            by_backup,
        };
        let sent = match self.admit(name, provider, request) {
            Ok(sent) => sent,
            Err(fault) => {
                tried.gave_up(provider);
                self.write_down(request, name, Instant::now(), kind, Err(&fault));
                return Err(fault);
            }
        };
        let since = sent.since;
        tried.mark(name, provider, request.model.as_deref());
        let heard = Mutex::new(since);
        let mut words = |text: &str| {
            *heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
            tell(text);
        };
        let quiet = async {
            let Some((limit, setting)) = silence else {
                return std::future::pending().await;
            };
            loop {
                let last = *heard.lock().unwrap_or_else(PoisonError::into_inner);
                if last.elapsed() >= limit {
                    let ms = limit.as_millis();
                    let what = format!("{setting} stream sent nothing for {ms} ms");
                    return ModelFault::of(Why::Timeout, what).by(Rule::TimeLimit);
                }
                tokio::time::sleep_until(last + limit).await;
            }
        };
        let result = tokio::select! {
            biased;
            () = request.stop.stopped() => Err(stopped(request)),
            result = provider.stream(request.clone(), &mut words) => result,
            fault = quiet => Err(fault),
        };
        self.note_health(name, result.as_ref().map(drop));
        sent.over(result.as_ref().map(drop));
        match result {
            Ok(counts) => {
                self.write_down(request, name, since, kind, Ok((counts, None)));
                Ok(())
            }
            Err(fault) => {
                if !fault.why.is_about_the_model() && fault.why != Why::Aborted {
                    tried.gave_up(provider);
                }
                self.write_down(request, name, since, kind, Err(&fault));
                Err(fault)
            }
        }
    }
}

fn whole(reply: &Reply, tell: Tell<'_>) {
    if !reply.content.is_empty() {
        tell(&reply.content);
    }
}

fn told(reply: &Result<Reply, ModelFault>) -> Result<(Option<Tokens>, Option<&str>), &ModelFault> {
    reply.as_ref().map(|reply| (reply.usage, reply.model.as_deref()))
}

fn stopped(request: &Request) -> ModelFault {
    ModelFault::of(Why::Aborted, request.stop.why())
}

fn unless_stopped(request: &Request, fault: ModelFault) -> ModelFault {
    if request.stop.is_stopped() {
        stopped(request)
    } else {
        fault
    }
}

fn strict(route: &Route, fault: ModelFault) -> ModelFault {
    let target = if route.is_default() {
        "the default provider"
    } else {
        &route.provider
    };
    let what = format!(
        "{} ({target}, model {}) failed; this route is strict, so no other model answered: {fault}",
        route.key, route.model
    );
    fault.told(what).by(Rule::Strict)
}

/// `work` within what is left of the limit.
async fn within<T>(
    limit: Option<&mut Limit>,
    work: impl Future<Output = Result<T, ModelFault>>,
) -> Result<T, ModelFault> {
    let Some(limit) = limit else { return work.await };
    let start = Instant::now();
    let done = tokio::time::timeout(limit.left, work).await;
    limit.left = limit.left.saturating_sub(start.elapsed());
    done.unwrap_or_else(|_| Err(ModelFault::of(Why::Timeout, &limit.what).by(Rule::TimeLimit)))
}

/// What a question needs besides text. A part nobody sends is named, and not
/// left out without a word.
#[derive(Default)]
struct Needs {
    image: bool,
    audio: bool,
    other: Vec<String>,
}

impl Needs {
    fn of(request: &Request) -> Self {
        let mut needs = Self::default();
        for message in &request.messages {
            let Content::Parts(parts) = &message.content else {
                continue;
            };
            for part in parts.iter().filter(|part| !part.is_null()) {
                match part["type"].as_str().filter(|kind| !kind.is_empty()) {
                    Some("text" | "input_text") => {}
                    Some("image" | "image_url" | "input_image") => needs.image = true,
                    Some("input_audio" | "audio") => needs.audio = true,
                    kind => {
                        let kind = kind.unwrap_or(if part.is_object() { "(untyped)" } else { "(no object)" });
                        if !needs.other.iter().any(|known| known == kind) {
                            needs.other.push(kind.to_owned());
                        }
                    }
                }
            }
        }
        needs
    }
}

/// So that a router can be shown in a log without its keys.
impl std::fmt::Debug for Router {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let order: Vec<Value> = self.order.iter().map(|(name, _)| name.as_str().into()).collect();
        write!(f, "Router({})", Value::Array(order))
    }
}
