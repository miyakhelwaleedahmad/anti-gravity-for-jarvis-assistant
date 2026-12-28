//! A failure JARVIS knows, and the steps that repair it (`core/stepRecovery.ts`).
//! Nothing runs here: each repair goes through the guard like any other call.

use jarvis_base::{found, hits};
use jarvis_guard::web;
use serde::Serialize;
use serde_json::{Value, json};

use super::Step;

/// Rounds of repair for one request.
pub const MOST_ROUNDS: u32 = 2;

/// A server JARVIS knows on a port.
#[derive(Clone, Debug)]
pub struct Server {
    pub project: String,
    pub script: String,
    /// Set while it runs, started by JARVIS.
    pub process: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Repair {
    pub tool: &'static str,
    pub args: Value,
    /// "start the dev server of web"
    pub says: String,
    /// "started the dev server of web"
    pub did: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Diagnosis {
    Repair {
        failure: String,
        steps: Vec<Repair>,
    },
    /// Only the owner can help.
    Ask {
        failure: String,
        message: String,
    },
    None,
}

/// The parts of the PC a tool touches: looked at again after a failure.
pub fn looks_again_at(tool: &str) -> &'static [&'static str] {
    if hits!("^browser_|^control_browser$|^get_browser_tabs$|^is_tab_open$", tool) {
        &["browser"]
    } else if hits!("^(dev|dev_status|git|git_push|git_overview|run_command)$", tool) {
        &["development"]
    } else if hits!(
        "^(open_app|control_app|control_window|get_open_apps|get_active_window|is_app_open)$",
        tool
    ) {
        &["apps"]
    } else if hits!("^(system_overview|control_system|control_process)$", tool) {
        &["system"]
    } else {
        &[]
    }
}

/// Refused before it did anything: the PC is as it was, and nobody looks again.
pub fn never_ran(error: &str) -> bool {
    hits!(
        r#"^(PERMISSION_DENIED|RISK_REFUSED|APPROVAL_DENIED|RATE_LIMITED|ABORTED)\b|^Argument "[^"]+" |^Invalid arguments for tool"#,
        error
    )
}

fn name_of(project: &str) -> &str {
    project
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(project)
}

/// `server`: what JARVIS knows on a port.
pub fn diagnose(step: &Step, server: &dyn Fn(u16) -> Option<Server>) -> Diagnosis {
    let error = jarvis_base::replaced!(step.error.as_deref().unwrap_or(""), "^[A-Z_]+: ", "", "");
    let error = error.as_str();
    let one = |failure, tool, args, says, did| Diagnosis::Repair {
        failure,
        steps: vec![Repair { tool, args, says, did }],
    };

    let refused = hits!("ERR_CONNECTION_REFUSED|ECONNREFUSED|connection refused", "i", error);
    let local = found!(r"(?:localhost|127\.0\.0\.1|\[::1\]):(\d{2,5})", "i", error).filter(|_| refused);
    if let Some(port) = local.and_then(|hit| hit.text(1).parse::<u16>().ok()) {
        let failure = format!("nothing answers on port {port}");
        return match server(port) {
            Some(known) if known.process.is_none() => {
                let what = format!(
                    "the {} server of {} on port {port}",
                    known.script,
                    name_of(&known.project)
                );
                let args =
                    json!({ "action": "start_server", "project": known.project, "script": known.script, "port": port });
                one(failure, "dev", args, format!("start {what}"), format!("started {what}"))
            }
            _ => Diagnosis::Ask {
                failure,
                message: format!(
                    "Nothing answers on port {port}, sir, and I do not know which project serves it. Start it, or tell \
                     me which project to start."
                ),
            },
        };
    }

    let in_use = found!(r"Port (\d{2,5}) is already in use", "i", error).filter(|_| step.tool == "dev");
    if let Some(port) = in_use.and_then(|hit| hit.text(1).parse::<u16>().ok()) {
        let own = server(port).and_then(|s| Some((s.process?, s.script)));
        return match own {
            Some((process, script)) => {
                let what = format!("the old {script} server (process {process}) on port {port}");
                one(
                    format!("port {port} is held by a server JARVIS started earlier (process {process})"),
                    "dev",
                    json!({ "action": "stop_server", "pid": process }),
                    format!("stop {what}"),
                    format!("stopped {what}"),
                )
            }
            None => Diagnosis::Ask {
                failure: format!("port {port} is in use"),
                message: format!(
                    "Port {port} is used by a program I did not start, sir. Close it, or choose another port."
                ),
            },
        };
    }

    if step.tool.starts_with("browser_")
        && let Some(hit) = found!(r#"No open tab matches "([^"]+)""#, "i", error)
    {
        let wanted = hit.text(1);
        let url = web::whole(wanted);
        if !hits!(r"^https?:\/\/", "i", &url) || web::problem(&url, false).is_some() {
            return Diagnosis::None;
        }
        return one(
            format!("no tab shows {wanted}"),
            "browser_tab",
            json!({ "action": "new", "url": url }),
            format!("open {url} in a new tab"),
            format!("opened {url} in a new tab"),
        );
    }

    if matches!(step.tool.as_str(), "files" | "read_file" | "control_file")
        && let Some(hit) = found!(r"(\S+) does not exist\.?|ENOENT[^']*'([^']+)'", "i", error)
    {
        let missing = hit.group(1).unwrap_or(hit.text(2));
        return Diagnosis::Ask {
            failure: format!("{missing} does not exist"),
            message: format!("I could not find {missing}, sir. Tell me where it is; I will not guess."),
        };
    }
    Diagnosis::None
}
