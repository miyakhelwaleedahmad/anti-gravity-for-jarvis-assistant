//! An orderly end: every part is stopped, one after the other, also when one
//! fails, hangs or breaks. What did not stop well is told, not hidden.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::fault::Fault;

type Work = Pin<Box<dyn Future<Output = Result<(), Fault>> + Send>>;

pub struct Step {
    pub name: &'static str,
    work: Work,
}

impl Step {
    pub fn new(name: &'static str, work: impl Future<Output = Result<(), Fault>> + Send + 'static) -> Self {
        Self {
            name,
            work: Box::pin(work),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotStopped {
    pub name: &'static str,
    pub why: String,
}

/// Runs every step in its order, each for at most `limit`.
pub async fn stop_all(steps: Vec<Step>, limit: Duration) -> Vec<NotStopped> {
    let mut failed = Vec::new();
    for step in steps {
        // As a task of its own: a step that breaks does not break the end.
        let mut task = tokio::spawn(step.work);
        let why = match tokio::time::timeout(limit, &mut task).await {
            Ok(Ok(Ok(()))) => continue,
            Ok(Ok(Err(fault))) => fault.to_string(),
            Ok(Err(_)) => "it broke while stopping".to_owned(),
            Err(_) => {
                task.abort();
                format!("did not stop within {} ms", limit.as_millis())
            }
        };
        tracing::warn!("\"{}\" did not stop cleanly: {why}", step.name);
        failed.push(NotStopped { name: step.name, why });
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::Kind;
    use std::sync::{Arc, Mutex};

    #[tokio::test(start_paused = true)]
    async fn every_step_runs_in_order_whatever_the_others_do() {
        let ran = Arc::new(Mutex::new(Vec::new()));
        let note = |name: &'static str, end: Option<Result<(), Fault>>| {
            let ran = Arc::clone(&ran);
            Step::new(name, async move {
                ran.lock().unwrap().push(name);
                match end {
                    Some(end) => end,
                    None => std::future::pending().await,
                }
            })
        };
        let steps = vec![
            note("goals", Some(Ok(()))),
            note(
                "memory",
                Some(Err(Fault::new(Kind::Broken, "disk full, token=abcdef12"))),
            ),
            Step::new("voice", async { panic!("broken") }),
            note("door", None),
            note("log", Some(Ok(()))),
        ];
        let failed = stop_all(steps, Duration::from_secs(10)).await;
        assert_eq!(*ran.lock().unwrap(), ["goals", "memory", "door", "log"]);
        let failed: Vec<_> = failed.iter().map(|f| (f.name, f.why.as_str())).collect();
        assert_eq!(
            failed,
            [
                ("memory", "disk full, token=[REDACTED:secret]"),
                ("voice", "it broke while stopping"),
                ("door", "did not stop within 10000 ms")
            ]
        );
    }
}
