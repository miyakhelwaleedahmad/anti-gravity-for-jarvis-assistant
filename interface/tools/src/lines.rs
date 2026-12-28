//! The two logs of what the tools did, in the files and the form of the old
//! brain: `logs/jarvis-actions.jsonl` and `data/logs/tool_audit.log`. A thread
//! of its own writes them, in order. A slow disk never holds a call.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use jarvis_base::chance::{bits, in_36};
use jarvis_base::numbers::trim;
use jarvis_base::secrets::redact_value;
use jarvis_base::text::{first, length};
use jarvis_base::time::{iso, now_ms};
use jarvis_guard::Who;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

/// How long a call waits for its line. After that it goes on without.
const PATIENCE: Duration = Duration::from_secs(2);

enum Job {
    Write {
        file: PathBuf,
        line: Value,
        written: oneshot::Sender<bool>,
    },
    Flush(oneshot::Sender<bool>),
}

#[derive(Clone, Debug)]
pub(crate) struct Lines {
    to: mpsc::Sender<Job>,
    actions: PathBuf,
    audit: PathBuf,
}

/// The call a line is about, as it was when the call began.
#[derive(Clone, Debug)]
pub(crate) struct Origin {
    call: String,
    trace: Option<String>,
    agent: Option<String>,
    /// The owner's words, or the tool.
    words: String,
}

impl Origin {
    pub fn new(tool: &str, who: &Who) -> Self {
        let words = trim(who.request.as_deref().unwrap_or_default());
        Self {
            call: format!("call_{}_{:08x}", in_36(now_ms()), bits() >> 32),
            // The work of an agent is not part of the request the owner is waiting for.
            trace: who.trace.clone().filter(|_| who.agent.is_none()),
            agent: who.agent.clone(),
            words: match words {
                "" => tool.to_owned(),
                long if length(long) > 160 => format!("{}...", first(long, 157)),
                short => short.to_owned(),
            },
        }
    }

    fn fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        fields.insert("callId".into(), self.call.as_str().into());
        if let Some(trace) = &self.trace {
            fields.insert("traceId".into(), trace.as_str().into());
        }
        if let Some(agent) = &self.agent {
            fields.insert("agentPath".into(), agent.as_str().into());
        }
        fields.insert("userCommand".into(), self.words.as_str().into());
        fields
    }
}

/// Another program may hold the file for a moment.
fn append(file: &Path, line: &str) -> std::io::Result<()> {
    let once = || {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?
            .write_all(line.as_bytes())
    };
    once().or_else(|_| {
        std::thread::sleep(Duration::from_millis(100));
        once()
    })
}

impl Lines {
    /// `data`: JARVIS's data folder.
    pub fn new(data: &Path) -> Self {
        let (to, jobs) = mpsc::channel::<Job>();
        let writer = move || {
            for job in jobs {
                match job {
                    Job::Write { file, line, written } => {
                        let result = append(&file, &format!("{}\n", redact_value(line)));
                        if let Err(e) = &result {
                            tracing::warn!("{} cannot be written: {e}", file.display());
                        }
                        let _ = written.send(result.is_ok());
                    }
                    Job::Flush(done) => {
                        let _ = done.send(true);
                    }
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("tool logs".into()).spawn(writer) {
            tracing::error!("What the tools do is not written down: {e}");
        }
        Self {
            to,
            actions: data.parent().unwrap_or(data).join("logs").join("jarvis-actions.jsonl"),
            audit: data.join("logs").join("tool_audit.log"),
        }
    }

    fn write(&self, file: &Path, line: Value) -> oneshot::Receiver<bool> {
        let (written, done) = oneshot::channel();
        let _ = self.to.send(Job::Write {
            file: file.to_owned(),
            line,
            written,
        });
        done
    }

    fn action(&self, kind: &str, origin: &Origin, more: Value) -> oneshot::Receiver<bool> {
        let mut line = Map::from_iter([
            ("timestamp".to_owned(), iso(now_ms()).into()),
            ("type".to_owned(), kind.into()),
        ]);
        line.extend(origin.fields());
        if let Value::Object(more) = more {
            line.extend(more);
        }
        self.write(&self.actions, line.into())
    }

    /// JARVIS stopped waiting for a call that may still finish. Its line is
    /// there before anybody hears of it, unless the disk takes too long.
    pub async fn outcome_unknown(&self, origin: &Origin, tool: &str, waited: Duration, why: &str) {
        let more = json!({"tool": tool, "waitedMs": waited.as_millis() as u64, "reason": why});
        let line = self.action("outcome_unknown", origin, more);
        if !matches!(tokio::time::timeout(PATIENCE, line).await, Ok(Ok(true))) {
            tracing::error!(
                "The action log did not record that JARVIS stopped waiting for \"{tool}\" (call {}). The outcome is still unknown.",
                origin.call
            );
        }
    }

    /// The same call, ended after all.
    pub fn late(&self, origin: &Origin, tool: &str, took: Duration, output: &str) {
        let good = !output.to_lowercase().starts_with("error:");
        self.action(
            "late_result",
            origin,
            json!({
                "tool": tool, "completedAt": iso(now_ms()), "durationMs": took.as_millis() as u64,
                "result": if good { "success" } else { "failure" },
                "detail": first(&jarvis_base::secrets::redact(output), 200),
            }),
        );
    }

    /// Every call of a tool with the highest risk.
    pub fn dangerous(&self, tool: &str, args: &Value, good: bool, took: Duration) {
        // Without its keys before it is cut: half a key no longer looks like one.
        let args = jarvis_base::secrets::redact(&args.to_string());
        let short = first(&args, 200);
        let args = if short.len() < args.len() {
            format!("{short}…")
        } else {
            args
        };
        self.write(
            &self.audit,
            json!({"tool": tool, "risk": "high", "args": args, "success": good, "durationMs": took.as_millis() as u64, "timestamp": iso(now_ms())}),
        );
    }

    /// Until everything up to now is written.
    pub async fn flush(&self) {
        let (done, wait) = oneshot::channel();
        let _ = self.to.send(Job::Flush(done));
        let _ = wait.await;
    }
}
