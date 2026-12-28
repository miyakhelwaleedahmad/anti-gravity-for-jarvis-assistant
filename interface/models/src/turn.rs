//! The owner goes first (`core/foregroundGate.ts`): a question of an agent or a
//! goal waits while the owner talks with JARVIS, because both use the same
//! quota. It waits only so long, then it goes ahead.

use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use tokio::sync::watch;

use crate::fault::{ModelFault, Rule, Why};

#[derive(Debug)]
pub struct Turn {
    talking: watch::Sender<bool>,
    longest: Duration,
}

impl Turn {
    pub fn new(settings: &Settings) -> Self {
        let ms = settings.amount("JARVIS_BACKGROUND_YIELD_MS", 20_000.0).min(120_000.0);
        Self {
            talking: watch::Sender::new(false),
            longest: Duration::from_millis(ms as u64),
        }
    }

    /// The owner's talk with JARVIS begins or ends.
    pub fn talk(&self, on: bool) {
        self.talking.send_replace(on);
    }

    /// Waits for the end of the talk. `limit`: it fails after that, and is sent
    /// to nobody; `setting` and `target` are for the words.
    pub(crate) async fn wait(
        &self,
        background: bool,
        stop: &Stop,
        limit: Option<Duration>,
        setting: &str,
        target: &str,
    ) -> Result<(), ModelFault> {
        if stop.is_stopped() {
            return Err(ModelFault::of(Why::Aborted, stop.why()));
        }
        if !background {
            return Ok(());
        }
        let mut talking = self.talking.subscribe();
        let quiet = talking.wait_for(|on| !on);
        let too_long = async {
            match limit {
                Some(limit) if limit < self.longest => tokio::time::sleep(limit).await,
                _ => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            () = stop.stopped() => Err(ModelFault::of(Why::Aborted, stop.why())),
            _ = quiet => Ok(()),
            () = tokio::time::sleep(self.longest) => Ok(()),
            () = too_long => {
                let ms = limit.unwrap_or_default().as_millis();
                Err(ModelFault::of(Why::Unknown, format!(
                    "{setting}: waited {ms} ms for the owner's conversation (JARVIS_MODEL_QUEUE_WAIT_MS); not sent to \
                     {target}, and not answered by another model"
                )).by(Rule::WaitedTooLong))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn a_background_question_waits_for_the_owner() {
        let turn = Turn::new(&Settings::of([("JARVIS_BACKGROUND_YIELD_MS", "5000")]));
        let stop = Stop::new();
        let start = Instant::now();
        turn.wait(true, &stop, None, "", "").await.unwrap();
        turn.talk(true);
        turn.wait(false, &stop, None, "", "").await.unwrap();
        assert_eq!(start.elapsed(), Duration::ZERO, "the owner never waits");

        turn.wait(true, &stop, None, "", "").await.unwrap();
        assert_eq!(start.elapsed(), Duration::from_secs(5), "not for ever");

        let limit = Some(Duration::from_secs(1));
        let fault = turn
            .wait(true, &stop, limit, "JARVIS_MODEL_PLANNING", "gemini")
            .await
            .unwrap_err();
        assert_eq!(fault.rule, Some(Rule::WaitedTooLong));
        assert!(fault.message().starts_with("JARVIS_MODEL_PLANNING: waited 1000 ms"));

        let ends = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            turn.talk(false);
        };
        let (waited, ()) = tokio::join!(turn.wait(true, &stop, limit, "", ""), ends);
        waited.expect("the talk ended in time");

        turn.talk(true);
        stop.stop("the owner said stop");
        let fault = turn.wait(true, &stop, None, "", "").await.unwrap_err();
        assert_eq!((fault.why, fault.message()), (Why::Aborted, "the owner said stop"));
    }
}
