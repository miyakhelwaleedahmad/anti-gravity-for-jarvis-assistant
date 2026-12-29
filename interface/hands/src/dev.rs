//! `dev`: the scripts of a project (`tools/devTools.ts`). The guard has looked at
//! the project and the script before; here both are looked at again, as they are
//! when the script begins. Nothing typed gets into the shell: the name of the
//! script is one of package.json's own.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::numbers::trim;
use jarvis_base::paths::HERE;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_guard::projects::script_text;
use jarvis_guard::risk::{Args, word};
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use crate::report::{Report, check, looked};
use crate::run::{Line, Shell};
use crate::servers::{Servers, manager, scripts, tail};

const MOST_SCRIPTS: usize = 60;

pub struct Dev {
    pub servers: Arc<Servers>,
    to_run: Duration,
}

impl Dev {
    pub fn new(servers: Arc<Servers>, settings: &Settings) -> Self {
        let to_run = settings.amount("JARVIS_DEV_RUN_TIMEOUT_MS", 600_000.0);
        Self {
            servers,
            to_run: Duration::from_millis(to_run as u64),
        }
    }

    fn list(project: &str) -> Report {
        let all = scripts(project);
        let what = |name: &str| {
            if jarvis_guard::projects::is_run(name) {
                "runs it"
            } else if jarvis_guard::projects::is_server(name) {
                "starts it as a server"
            } else {
                "does not run it"
            }
        };
        let all: Vec<Value> = all
            .keys()
            .take(MOST_SCRIPTS)
            .map(|name| {
                let text = redact(&script_text(&all, name));
                json!({"name": name, "command": first(&text, 160), "jarvis": what(name)})
            })
            .collect();
        Report::default().with("project", project).with("scripts", all)
    }

    async fn run_script(&self, project: &str, script: &str, work: &Work) -> Result<Report, String> {
        let line = format!("{} run {script}", manager(project));
        let ci = std::env::var("CI").unwrap_or_else(|_| "1".into());
        let line = Line {
            line: &line,
            by: Shell::Cmd,
            folder: Path::new(project),
            with: &[("CI", &ci), ("FORCE_COLOR", "0")],
        };
        let begun = Instant::now();
        let told = line.run(self.to_run, &work.stop).await?;
        let seconds = (begun.elapsed().as_secs_f64() * 10.0).round() / 10.0;
        let is_stopped = told.code.is_none();
        let evidence = match told.code {
            Some(0) => format!("the script ran for {seconds} s and exited with code 0"),
            Some(code) => {
                format!("the script ran for {seconds} s and exited with code {code} (it reported a failure)")
            }
            None => format!(
                "the script was stopped after {} seconds",
                begun.elapsed().as_secs_f64().round()
            ),
        };
        Ok(Report::default()
            .with("project", project)
            .with("script", script)
            .with("exitCode", told.code)
            .with("seconds", seconds)
            .with("timedOut", is_stopped)
            .with("output", tail(told.out.lines().chain(told.err.lines()), 40))
            .with("did", format!("ran \"{script}\" in {}", HERE.name(project)))
            .with("check", check(!is_stopped, &evidence)))
    }

    async fn act(&self, action: &str, work: &Work) -> Result<Report, String> {
        let project = || {
            work.guard()
                .projects(|projects| projects.project(work.args.get("project").and_then(Value::as_str)))
        };
        // The script as it is now, let through once more.
        let script = |project: &str, name: &str, server: bool| -> Result<String, String> {
            let all = scripts(project);
            let problem = work
                .guard()
                .projects(|projects| projects.script_problem(project, &all, name, server));
            problem.map_or_else(|| Ok(trim(name).to_owned()), Err)
        };
        match action {
            "scripts" => Ok(Self::list(&project()?)),
            "run" => {
                let project = project()?;
                let script = script(&project, work.word("script"), false)?;
                self.servers.runs_now(&project, &script);
                self.run_script(&project, &script, work).await
            }
            "start_server" => {
                let project = project()?;
                let named = work.word("script");
                let named = if trim(named).is_empty() { "dev" } else { named };
                let script = script(&project, named, true)?;
                self.servers.runs_now(&project, &script);
                let port = work.args.get("port").and_then(Value::as_f64);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let port = port
                    .filter(|n| n.fract() == 0.0 && (1.0..65536.0).contains(n))
                    .map(|n| n as u16);
                self.servers.start(&project, &script, port, &work.stop).await
            }
            "stop_server" => {
                let process = work.args.get("pid").and_then(Value::as_u64);
                let project = if process.is_none() { Some(project()?) } else { None };
                self.servers.stop(process, project.as_deref(), &work.stop).await
            }
            "servers" => Ok(self.servers.list().await),
            _ => Err(format!("Unknown dev action \"{action}\".")),
        }
    }
}

impl Tool for Dev {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let action = work.word("action").to_lowercase();
            let done = self.act(&action, &work).await;
            Ok(match done {
                Ok(report) => Report::good(&action).and(report),
                Err(why) => Report::default()
                    .with("success", false)
                    .with("action", action)
                    .with("error", why),
            }
            .pretty())
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let nothing = || Look::Unverifiable("reading changes nothing".into());
            Some(Ok(looked(output).unwrap_or_else(nothing)))
        })
    }

    fn needs(&self, args: &Args) -> Option<Duration> {
        match word(args, "action").to_lowercase().as_str() {
            "start_server" => Some(self.servers.time_to_start()),
            "run" => Some(self.to_run),
            _ => None,
        }
    }
}
