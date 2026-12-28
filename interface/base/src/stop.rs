//! Stopping. One signal goes through all parts: the end of JARVIS stops every
//! request, and stopping a request stops only what belongs to it.

use std::future::Future;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::fault::{Fault, Kind};

#[derive(Clone, Debug)]
pub struct Stop {
    token: CancellationToken,
    /// Why, from the innermost stop to the end of JARVIS.
    why: Vec<Arc<OnceLock<String>>>,
}

impl Default for Stop {
    fn default() -> Self {
        Self::new()
    }
}

impl Stop {
    pub fn new() -> Self {
        Self {
            token: CancellationToken::new(),
            why: vec![Arc::default()],
        }
    }

    /// Stops with this one, and can be stopped alone.
    #[must_use]
    pub fn child(&self) -> Self {
        let mut why = vec![Arc::default()];
        why.extend(self.why.iter().cloned());
        Self {
            token: self.token.child_token(),
            why,
        }
    }

    /// The first reason counts.
    pub fn stop(&self, why: impl Into<String>) {
        if let Some(own) = self.why.first() {
            let _ = own.set(why.into());
        }
        self.token.cancel();
    }

    pub fn is_stopped(&self) -> bool {
        self.token.is_cancelled()
    }

    pub async fn stopped(&self) {
        self.token.cancelled().await;
    }

    pub fn why(&self) -> &str {
        self.why.iter().find_map(|w| w.get()).map_or("stopped", String::as_str)
    }

    pub fn fault(&self) -> Fault {
        Fault::new(Kind::Stopped, self.why())
    }

    /// `work`, unless this stop comes first. Work that is dropped goes no further.
    ///
    /// # Errors
    /// `Stopped`, with the reason.
    pub async fn unless<T>(&self, work: impl Future<Output = T>) -> Result<T, Fault> {
        tokio::select! {
            biased;
            () = self.stopped() => Err(self.fault()),
            done = work => Ok(done),
        }
    }

    /// `work`, unless this stop comes first or it takes longer than `limit`.
    ///
    /// # Errors
    /// `Stopped` or `TooSlow`.
    pub async fn within<T>(&self, limit: Duration, what: &str, work: impl Future<Output = T>) -> Result<T, Fault> {
        match self.unless(tokio::time::timeout(limit, work)).await? {
            Ok(done) => Ok(done),
            Err(_) => Err(Fault::new(
                Kind::TooSlow,
                format!("{what} took longer than {} ms", limit.as_millis()),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::pending;

    #[tokio::test]
    async fn the_end_of_jarvis_stops_a_request_and_not_the_other_way_round() {
        let jarvis = Stop::new();
        let (one, two) = (jarvis.child(), jarvis.child());
        one.stop("the owner said stop");
        assert!(one.is_stopped() && !two.is_stopped() && !jarvis.is_stopped());
        assert_eq!(one.why(), "the owner said stop");

        jarvis.stop("Ctrl+C");
        assert_eq!(two.unless(pending::<()>()).await.unwrap_err().to_string(), "Ctrl+C");
        assert_eq!(one.why(), "the owner said stop", "the first reason stays");
    }

    #[tokio::test]
    async fn what_was_stopped_before_does_not_begin() {
        let stop = Stop::default();
        stop.stop("too late");
        let fault = stop
            .unless(async { assert!(!stop.is_stopped(), "it began") })
            .await
            .unwrap_err();
        assert_eq!((fault.kind, fault.what()), (Kind::Stopped, "too late"));
    }

    #[tokio::test(start_paused = true)]
    async fn too_slow_is_told_apart_from_stopped() {
        let stop = Stop::new();
        let fault = stop
            .within(Duration::from_millis(50), "the plan", pending::<()>())
            .await
            .unwrap_err();
        assert_eq!(
            (fault.kind, fault.what()),
            (Kind::TooSlow, "the plan took longer than 50 ms")
        );
        assert_eq!(stop.within(Duration::from_secs(1), "it", async { 7 }).await.unwrap(), 7);
    }
}
