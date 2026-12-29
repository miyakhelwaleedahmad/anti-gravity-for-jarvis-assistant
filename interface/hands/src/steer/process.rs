//! `control_process` (`control/processController.ts`): the programs that run,
//! and ending one of them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_models::talk::Later;
use jarvis_pc::programs::Program;
use jarvis_tools::{Tool, Work};

use super::{Desktop, Done, Start, action, apps, may, no_such, told, word};
use crate::looks::ask;
use crate::report::{Report, whole};

pub struct ControlProcess(pub Arc<dyn Desktop>);

/// Windows itself, its guard, and what JARVIS may run in.
const KEPT: [&str; 13] = [
    "explorer",
    "lsass",
    "csrss",
    "smss",
    "svchost",
    "wininit",
    "services",
    "winlogon",
    "code",
    "powershell",
    "cmd",
    "windowsterminal",
    "msmpeng",
];

fn listed(all: &[Program]) -> String {
    let one = |one: &Program| {
        Report::default()
            .with("name", one.name.as_str())
            .with("pid", one.process)
            .with("cpu", whole(one.worked))
            .with("workingSet", one.memory)
    };
    let all: Vec<Report> = all.iter().map(one).collect();
    serde_json::to_string_pretty(&all).unwrap_or_default()
}

impl ControlProcess {
    async fn all(&self) -> Result<Vec<Program>, String> {
        let all = ask(&self.0, |desktop| desktop.programs()).await;
        all.map_err(|why| format!("The process list could not be read: {why}"))
    }

    async fn found(&self, target: &str) -> Result<Vec<Program>, String> {
        let wanted = apps::program(target);
        let mut all = self.all().await?;
        all.retain(|one| one.name.to_lowercase().contains(&wanted) || one.process.to_string() == wanted);
        Ok(all)
    }

    /// The one that is meant: with exactly this name or number, or else the first.
    async fn meant(&self, target: &str) -> Result<Option<(Program, bool)>, String> {
        let wanted = apps::program(target);
        let all = self.found(target).await?;
        if wanted.is_empty() {
            return Ok(None);
        }
        let exact = all
            .iter()
            .find(|one| apps::program(&one.name) == wanted)
            .or_else(|| all.iter().find(|one| one.process.to_string() == wanted));
        Ok(exact
            .map(|one| (one.clone(), true))
            .or_else(|| Some((all.first()?.clone(), false))))
    }

    /// Done only when it is gone.
    async fn end(&self, work: &Work, one: &Program, exact: bool) -> Done {
        let (name, process) = (&one.name, one.process);
        let lower = name.to_lowercase();
        if KEPT.iter().any(|kept| lower.contains(kept)) {
            return Err(format!(
                "Execution Blocked: Terminating critical system process \"{name}\" is forbidden."
            ));
        }
        if let Some(browser) = apps::browser(name) {
            return Err(apps::no_browser(browser));
        }
        // With another name than the one that was said, the owner sees it first.
        let what = format!("Kill process: {name} (PID: {process})");
        let effect = "Ends the program; its unsaved work is lost.";
        if !may(work, "Terminate Process", &what, effect, !exact).await {
            return Err(format!("Process termination cancelled by user: {name}"));
        }
        let wanted = name.clone();
        match ask(&self.0, move |desktop| desktop.end(process, &wanted)).await {
            Err(why) => Err(format!("Could not terminate {name} (PID: {process}): {why}")),
            Ok(false) => Err(format!("{name} (PID: {process}) is still running after it was ended.")),
            Ok(true) => Ok(format!(
                "Successfully terminated process: {name} (PID: {process}); it is no longer running."
            )),
        }
    }

    async fn kill(&self, work: &Work, target: &str) -> Done {
        let Some((one, exact)) = self.meant(target).await? else {
            return Err(format!("No process found matching \"{target}\"."));
        };
        self.end(work, &one, exact).await
    }

    async fn restart(&self, work: &Work, target: &str) -> Done {
        let Some((one, exact)) = self.meant(target).await? else {
            return Err(format!("No process found matching \"{target}\" to restart."));
        };
        self.end(work, &one, exact).await?;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let name = &one.name;
        match self.0.start(Start::Program(name)).await {
            Ok(_) => Ok(format!("Restarted process: {name}")),
            Err(why) => Err(format!("Ended {name}, but could not start it again: {why}")),
        }
    }
}

impl Tool for ControlProcess {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, target, begun) = (action(&work.args), word(&work.args, "target"), Instant::now());
            let (called, about, done) = match action.as_str() {
                "list" => ("listProcesses", "processes", self.all().await.map(|all| listed(&all))),
                "find" => (
                    "findProcess",
                    target.as_str(),
                    self.found(&target).await.map(|all| listed(&all)),
                ),
                "kill" => ("killProcess", target.as_str(), self.kill(&work, &target).await),
                "restart" => ("restartProcess", target.as_str(), self.restart(&work, &target).await),
                _ => return Err(no_such("process", &action)),
            };
            Ok(told(&work, called, about, begun, &done).pretty())
        })
    }
}
