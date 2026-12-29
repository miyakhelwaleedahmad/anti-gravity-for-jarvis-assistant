//! `control_system` (`control/systemController.ts`, `control/adminController.ts`):
//! the network and the disks, pages of Windows' settings, a line for the shell,
//! and services.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::hits;
use jarvis_base::numbers::trim;
use jarvis_base::text::first;
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};

use super::app::launched;
use super::{Desktop, Done, Start, action, may, no_such, told, word};
use crate::looks::{Pc, ask};
use crate::run::{Line, Shell};

pub struct ControlSystem {
    pub desktop: Arc<dyn Desktop>,
    pub pc: Arc<dyn Pc>,
}

const PAGES: [(&str, &str); 6] = [
    ("display", "display"),
    ("network", "network"),
    ("wifi", "network-wifi"),
    ("bluetooth", "bluetooth"),
    ("apps", "appsfeatures"),
    ("update", "windowsupdate"),
];

/// Not JARVIS's own limit: the one of the call ends it before.
const TO_RUN: Duration = Duration::from_secs(600);

fn service_name(target: &str) -> Result<&str, String> {
    let name = trim(target);
    if hits!(r"^[A-Za-z0-9_.\- ]{1,100}$", name) {
        return Ok(name);
    }
    Err(format!(
        "Service name \"{}\" rejected by policy: only letters, digits, spaces, '.', '_' and '-' are allowed.",
        first(name, 60)
    ))
}

impl ControlSystem {
    async fn read<T: serde::Serialize>(&self, what: impl Fn(jarvis_pc::machine::Machine) -> T) -> Done {
        let now = ask(&self.pc, |pc| pc.machine(0.0))
            .await
            .map_err(|why| why.to_string())?;
        serde_json::to_string_pretty(&what(now)).map_err(|e| e.to_string())
    }

    async fn settings(&self, page: &str) -> Done {
        let wanted = page.trim().to_lowercase();
        let known = PAGES.iter().find(|(said, _)| *said == wanted).map(|(_, page)| *page);
        let what = format!("ms-settings:{}", known.unwrap_or_default());
        launched("the settings", self.desktop.start(Start::Open(&what)).await?)?;
        Ok(match known {
            Some(_) => format!("Opened system settings page: {page}"),
            None if wanted.is_empty() => "Opened the settings of Windows.".into(),
            None => format!(
                "Opened the settings of Windows; I know no page \"{}\".",
                first(page, 40)
            ),
        })
    }

    /// The guard has read the line, and refused what may never run.
    async fn line(&self, work: &Work, by: Shell, line: &str) -> Done {
        let (title, what, called) = match by {
            Shell::Cmd => ("Run Shell Command", format!("Command: {line}"), "The command"),
            Shell::PowerShell => (
                "Run PowerShell Command",
                format!("PowerShell: {line}"),
                "The PowerShell command",
            ),
        };
        if line.trim().is_empty() {
            return Err("There is no command to run.".into());
        }
        if !may(work, title, &what, "Runs the command on this PC.", false).await {
            return Err("Command execution cancelled by user.".into());
        }
        let folder = work.guard().files().folders.jarvis.clone();
        let begun = Instant::now();
        let run = Line {
            line,
            by,
            folder: Path::new(&folder),
            with: &[],
        };
        let told = run.run(TO_RUN, &work.stop).await?;
        let output = format!("Stdout:\n{}\n\nStderr:\n{}", told.out, told.err);
        match told.code {
            Some(0) => Ok(output),
            Some(code) => Err(format!("{called} ended with code {code}.\n{output}")),
            None => Err(format!(
                "{OUTCOME_UNKNOWN}: {called} was stopped after {} s; part of it may already have run.",
                begun.elapsed().as_secs()
            )),
        }
    }

    async fn service(&self, work: &Work, verb: &str, target: &str) -> Done {
        let name = service_name(target)?.to_owned();
        let (title, did) = match verb {
            "start" => ("Start Windows Service", "started"),
            "stop" => ("Stop Windows Service", "stopped"),
            _ => ("Restart Windows Service", "restarted"),
        };
        let effect = "Changes a service of Windows; programs may need it.";
        if !may(work, title, &format!("Service: {name}"), effect, false).await {
            return Err("Action cancelled by user.".into());
        }
        for run in [false, true] {
            // Stopped first, and then started, or only one of them.
            if (verb == "start" && !run) || (verb == "stop" && run) {
                continue;
            }
            let wanted = name.clone();
            let done = ask(&self.desktop, move |desktop| desktop.service(&wanted, run)).await;
            done.map_err(|why| {
                let not = if run { "started" } else { "stopped" };
                format!("Service \"{name}\" was not {not}: {why}")
            })?;
        }
        Ok(format!("Service \"{name}\" {did}."))
    }
}

impl Tool for ControlSystem {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, target, begun) = (action(&work.args), word(&work.args, "target"), Instant::now());
            let (called, about, done) = match action.as_str() {
                "network_status" => ("getNetworkStatus", "network", self.read(|pc| pc.network).await),
                "disk_status" => ("getDiskStatus", "disk", self.read(|pc| pc.disks).await),
                "settings" => ("openSystemSettings", target.as_str(), self.settings(&target).await),
                "shell" => (
                    "runShellCommand",
                    target.as_str(),
                    self.line(&work, Shell::Cmd, &target).await,
                ),
                "powershell" => (
                    "runPowerShell",
                    target.as_str(),
                    self.line(&work, Shell::PowerShell, &target).await,
                ),
                "start_service" => (
                    "startService",
                    target.as_str(),
                    self.service(&work, "start", &target).await,
                ),
                "stop_service" => (
                    "stopService",
                    target.as_str(),
                    self.service(&work, "stop", &target).await,
                ),
                "restart_service" => (
                    "restartService",
                    target.as_str(),
                    self.service(&work, "restart", &target).await,
                ),
                // One program has no parts to start again. Until it is all in one, this is said and nothing else.
                "restart_jarvis" => (
                    "restartJarvisServices",
                    "jarvis",
                    Err("JARVIS cannot start itself again yet. Close it and start it again, sir.".into()),
                ),
                _ => return Err(no_such("system", &action)),
            };
            Ok(told(&work, called, about, begun, &done).pretty())
        })
    }
}
