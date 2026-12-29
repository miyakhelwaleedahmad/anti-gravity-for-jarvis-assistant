//! `run_command` (`tools/terminalTool.ts`): a developer's command, one of a short
//! list, in JARVIS's own folder. The guard keeps the list.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_guard::command::developer;
use jarvis_guard::files::is_system;
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};

use crate::report::said;
use crate::run::{Line, Shell};

const TO_RUN: Duration = Duration::from_secs(30);

pub struct RunCommand;

/// The folder in which it runs, or why not there.
fn folder(work: &Work) -> Result<String, String> {
    let files = work.guard().files();
    let own = files.folders.jarvis.clone();
    let asked = work
        .args
        .get("workingDir")
        .map(|dir| said(Some(dir)))
        .unwrap_or_default();
    let asked = trim(&asked);
    if asked.is_empty() {
        return Ok(own);
    }
    let outside = |path: &str| {
        Err(format!(
            "Working directory \"{path}\" is outside the project workspace."
        ))
    };
    let style = files.folders.style;
    if jarvis_base::hits!(r"^[A-Za-z]:|^\\\\", asked) && !style.is_absolute(asked) {
        return outside(asked);
    }
    let path = files.resolve(asked);
    // Where it really leads, also through a link.
    if !style.is_inside(&own, &path) || !style.is_inside(&files.real(&own), &files.real(&path)) {
        return outside(&path);
    }
    if is_system(&path) {
        return Err(format!(
            "Working directory \"{path}\" is a protected system path. Use the project folder instead."
        ));
    }
    Ok(path)
}

impl RunCommand {
    async fn go(work: &Work) -> Result<String, String> {
        const TOOL: &str = "run_command";
        let command = work.args.get("command").map(|c| said(Some(c))).unwrap_or_default();
        let command = trim(&command);
        if command.is_empty() {
            return Err("run_command requires a non-empty command argument.".into());
        }
        let tells = |risk, why: &str| work.guard().tells(TOOL, command, risk, Some(why));
        let folder = folder(work).inspect_err(|why| tells("HIGH_RISK", why))?;
        developer(command).map_err(|why| {
            tells("CRITICAL_RISK", &why);
            format!("Command blocked by developer allowlist - {why}")
        })?;
        work.guard().tells(TOOL, command, "SAFE_READ_ONLY", None);
        let line = Line {
            line: command,
            by: Shell::Cmd,
            folder: Path::new(&folder),
            with: &[],
        };
        let told = line.run(TO_RUN, &work.stop).await?;
        let Some(code) = told.code else {
            if !told.is_too_slow {
                return Err("ABORTED".into());
            }
            let s = TO_RUN.as_secs();
            tells("SAFE_READ_ONLY", &format!("Command execution timed out after {s}s"));
            return Err(format!(
                "Command timed out after {s}s. Use a shorter operation or increase timeout."
            ));
        };
        // Only empty lines around it are taken away: " M file" and "M file" are not the same to git.
        let clean = |text: &str| {
            let text = text.trim_end();
            let empty = text.lines().take_while(|line| line.trim().is_empty()).count();
            text.lines().skip(empty).collect::<Vec<_>>().join("\n")
        };
        let parts = [clean(&told.out), clean(&told.err)];
        let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        let output = if parts.is_empty() {
            "(no output)".into()
        } else {
            parts.join("\n")
        };
        Ok(format!("Exit code: {code}\nOutput:\n{output}"))
    }
}

impl Tool for RunCommand {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(Self::go(&work).await.unwrap_or_else(|why| format!("Error: {why}"))) })
    }

    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(TO_RUN + Duration::from_secs(5))
    }
}
