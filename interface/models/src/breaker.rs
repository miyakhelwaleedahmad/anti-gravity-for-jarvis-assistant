//! One provider's pause after too many requests, its limit for a minute, and
//! how long it counts as slow (`bridge/providerGuard.ts`).
//!
//! Only "too many requests" opens it. When the pause ends, one call goes ahead
//! as a trial: an answer closes it, the next refusal opens it again at once. A
//! trial that never comes back frees its place after one more pause.
//!
//! Slow is something else: after a time-out the next requests go to the backup
//! at once, and nobody waits the full time again.

use std::collections::VecDeque;
use std::time::Duration;

use jarvis_base::replaced;
use jarvis_base::settings::Settings;
use tokio::time::Instant;

use crate::fault::{ModelFault, Why};

/// The owner may have put credit on it by then.
const NO_USE_FOR: Duration = Duration::from_secs(600);
const MINUTE: Duration = Duration::from_secs(60);

/// What was let through. It comes back with what became of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    number: u64,
    trial: bool,
}

#[derive(Debug)]
struct Limits {
    refusals: u32,
    pause: Duration,
    a_minute: Option<usize>,
    slow_after: u32,
    slow_for: Duration,
}

impl Limits {
    fn of(name: &str, settings: &Settings) -> Self {
        let name = replaced!(&name.to_uppercase(), "[^A-Z0-9]+", "g", "_");
        let own = |what: &str| format!("JARVIS_PROVIDER_{name}_{what}");
        let a_minute = settings.whole(&own("RPM"), 0, 1, 100_000);
        Self {
            refusals: settings.whole(&own("BREAKER_429S"), 2, 1, 1_000_000) as u32,
            pause: Duration::from_millis(settings.whole(&own("BREAKER_MS"), 60_000, 1, 24 * 3_600_000)),
            a_minute: (a_minute > 0).then_some(a_minute as usize),
            slow_after: settings.whole("JARVIS_LLM_SLOW_AFTER", 1, 1, 1_000) as u32,
            slow_for: Duration::from_secs(settings.whole("JARVIS_LLM_SLOW_COOLDOWN_S", 180, 0, 24 * 3_600)),
        }
    }
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Closed,
    /// Nothing goes through until then.
    Open(Instant),
    /// The pause is over. Someone may hold the one trial, until then.
    Trying(Option<(u64, Instant)>),
}

#[derive(Debug)]
pub struct Breaker {
    name: String,
    limits: Limits,
    state: State,
    refusals: u32,
    tickets: u64,
    calls: VecDeque<Instant>,
    timeouts: u32,
    slow_until: Option<Instant>,
    no_use_until: Option<Instant>,
}

impl Breaker {
    pub fn new(name: &str, settings: &Settings) -> Self {
        Self {
            name: name.to_owned(),
            limits: Limits::of(name, settings),
            state: State::Closed,
            refusals: 0,
            tickets: 0,
            calls: VecDeque::new(),
            timeouts: 0,
            slow_until: None,
            no_use_until: None,
        }
    }

    fn no(&self, why: &str) -> ModelFault {
        ModelFault::of(
            Why::RateLimit,
            format!("{} rate-limited locally ({why}); not sent", self.name),
        )
    }

    /// Lets a call through, or says why not. `counts` is false for a provider
    /// that counts refusals itself: only the limit for a minute holds then.
    pub fn admit(&mut self, counts: bool) -> Result<Ticket, ModelFault> {
        let now = Instant::now();
        let mut trial = false;
        if counts {
            match self.state {
                State::Closed => {}
                State::Open(until) if now < until => {
                    let left = (until - now).as_millis().div_ceil(1000);
                    return Err(self.no(&format!("circuit open, retrying in {left} s")));
                }
                State::Trying(Some((_, until))) if now < until => {
                    return Err(self.no("a trial call after the open period is still running"));
                }
                State::Open(_) | State::Trying(_) => trial = true,
            }
        }
        if let Some(most) = self.limits.a_minute {
            while self.calls.front().is_some_and(|at| now - *at >= MINUTE) {
                self.calls.pop_front();
            }
            if self.calls.len() >= most {
                return Err(self.no(&format!("{most} requests a minute reached")));
            }
            self.calls.push_back(now);
        }
        self.tickets += 1;
        if trial {
            self.state = State::Trying(Some((self.tickets, now + self.limits.pause)));
        }
        Ok(Ticket {
            number: self.tickets,
            trial,
        })
    }

    /// The trial that is running now, and not one from before.
    fn is_the_trial(&self, ticket: Ticket) -> bool {
        ticket.trial && matches!(self.state, State::Trying(Some((number, _))) if number == ticket.number)
    }

    pub fn answered(&mut self) {
        self.state = State::Closed;
        self.refusals = 0;
        self.timeouts = 0;
        self.slow_until = None;
        self.no_use_until = None;
    }

    /// Stopped by the one who asked. The provider did nothing wrong.
    pub fn cancelled(&mut self, ticket: Ticket) {
        if self.is_the_trial(ticket) {
            self.state = State::Trying(None);
        }
    }

    pub fn failed(&mut self, why: Why, ticket: Ticket) {
        if why == Why::Timeout {
            self.timeouts += 1;
            if !self.limits.slow_for.is_zero() && self.timeouts >= self.limits.slow_after {
                self.slow_until = Some(Instant::now() + self.limits.slow_for);
                tracing::warn!(
                    "{} did not answer in time; a backup answers instead for {} s",
                    self.name,
                    self.limits.slow_for.as_secs()
                );
            }
        }
        if why != Why::RateLimit {
            self.cancelled(ticket);
            return;
        }
        self.refusals += 1;
        if self.is_the_trial(ticket) || self.refusals >= self.limits.refusals {
            self.state = State::Open(Instant::now() + self.limits.pause);
            tracing::warn!(
                "{}: too many requests, {} time(s); not asked for {} s",
                self.name,
                self.refusals,
                self.limits.pause.as_secs()
            );
        }
    }

    /// It takes no question from us: no credit, or a key it does not know. Nobody
    /// may rely on it as a backup then.
    pub fn refused_us(&mut self) {
        tracing::warn!(
            "{} refuses JARVIS (its credit or its key); it is no backup for {} min",
            self.name,
            NO_USE_FOR.as_secs() / 60
        );
        self.no_use_until = Some(Instant::now() + NO_USE_FOR);
    }

    pub fn is_no_use(&self) -> bool {
        self.no_use_until.is_some_and(|until| Instant::now() < until)
    }

    /// How long it still counts as slow.
    pub fn slow_for(&self) -> Option<Duration> {
        self.slow_until?
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn breaker(settings: &[(&str, &str)]) -> Breaker {
        Breaker::new("open-ai", &Settings::of(settings.iter().copied()))
    }

    async fn pass(seconds: u64) {
        tokio::time::advance(Duration::from_secs(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn two_refusals_open_it_and_one_trial_decides() {
        let mut b = breaker(&[]);
        let first = b.admit(true).unwrap();
        b.failed(Why::RateLimit, first);
        let second = b.admit(true).expect("one refusal is not enough");
        b.failed(Why::Server, second);
        b.failed(Why::RateLimit, second);
        let no = b.admit(true).unwrap_err();
        assert_eq!(
            no.message(),
            "open-ai rate-limited locally (circuit open, retrying in 60 s); not sent"
        );
        assert_eq!(no.why, Why::RateLimit);
        assert!(b.admit(false).is_ok(), "a provider that counts itself is not held");

        pass(60).await;
        let trial = b.admit(true).unwrap();
        assert!(
            b.admit(true).unwrap_err().message().contains("trial call"),
            "only one at a time"
        );
        b.cancelled(second);
        assert!(b.admit(true).is_err(), "an old call does not free the trial's place");
        b.cancelled(trial);
        let trial = b.admit(true).expect("a stopped trial frees its place");
        b.failed(Why::RateLimit, trial);
        assert!(b.admit(true).is_err(), "one refusal of the trial opens it again");

        pass(60).await;
        let lost = b.admit(true).unwrap();
        pass(60).await;
        let trial = b
            .admit(true)
            .expect("a trial that never came back does not block for ever");
        assert_ne!(lost, trial);
        b.answered();
        assert!(b.admit(true).is_ok() && b.admit(true).is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn the_owners_limits_hold() {
        let mut b = breaker(&[
            ("JARVIS_PROVIDER_OPEN_AI_RPM", "2"),
            ("JARVIS_PROVIDER_OPEN_AI_BREAKER_429S", "1"),
            ("JARVIS_PROVIDER_OPEN_AI_BREAKER_MS", "5000"),
        ]);
        let first = b.admit(true).unwrap();
        pass(30).await;
        b.admit(true).unwrap();
        assert!(
            b.admit(true)
                .unwrap_err()
                .message()
                .contains("2 requests a minute reached")
        );
        pass(30).await;
        b.admit(true).expect("the first is a minute old");
        b.failed(Why::RateLimit, first);
        pass(4).await;
        assert!(b.admit(true).unwrap_err().message().contains("retrying in 1 s"));
    }

    #[tokio::test(start_paused = true)]
    async fn slow_after_a_time_out_until_an_answer() {
        let mut b = breaker(&[]);
        let ticket = b.admit(true).unwrap();
        b.failed(Why::Network, ticket);
        assert!(b.slow_for().is_none());
        b.failed(Why::Timeout, ticket);
        pass(100).await;
        assert_eq!(b.slow_for(), Some(Duration::from_secs(80)));
        b.answered();
        assert!(b.slow_for().is_none());

        let mut b = breaker(&[("JARVIS_LLM_SLOW_AFTER", "2"), ("JARVIS_LLM_SLOW_COOLDOWN_S", "10")]);
        b.failed(Why::Timeout, ticket);
        assert!(b.slow_for().is_none());
        b.failed(Why::Timeout, ticket);
        assert!(b.slow_for().is_some());
        pass(10).await;
        assert!(b.slow_for().is_none());
        let mut off = breaker(&[("JARVIS_LLM_SLOW_COOLDOWN_S", "0")]);
        off.failed(Why::Timeout, ticket);
        assert!(off.slow_for().is_none());
    }
}
