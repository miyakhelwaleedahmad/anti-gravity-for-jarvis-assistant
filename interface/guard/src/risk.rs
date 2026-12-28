//! One decision for each call of a tool: run it, ask, or refuse, from what the
//! tool is, its arguments, the session and the owner's setting
//! (`security/riskEngine.ts`). Whatever a tool checks itself comes on top.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_base::{Url, pattern};
use serde_json::{Map, Value};

use crate::apps::{Answer, Rule, resolve, rule};
use crate::command::{class, developer, hides, hides_refusal, readable, words};
use crate::files::{Files, is_env, is_security_service, is_system, runs};
use crate::projects::{Projects, Scripts, script_text};
use crate::web::{NO_CREDENTIALS, NOT_OBSERVED, Raise, label, opening, problem, whole};

pub type Args = Map<String, Value>;

const NOT_OBSERVED_UI: &str = "JARVIS has not looked at that element, or it was more than 10 minutes ago: list the \
    window's elements (ui_elements) first.";

// ── Who asks, and what the guard is told by others ───────────────────────────

/// Who wants the call, and the words it goes back to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asker<'a> {
    /// The owner's words, or an agent's task.
    pub request: Option<&'a str>,
    /// An agent, by its path: "Research Agent › Browser Worker".
    pub agent: Option<&'a str>,
    /// The owner asked for it in this request: no agent, no goal, no repair.
    pub direct: bool,
}

/// Something on a page that JARVIS looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageElement {
    /// link, button, field, …
    pub kind: String,
    pub label: String,
    /// Of a field: text, password, file, …
    pub field: Option<String>,
    pub page: String,
    pub downloads: bool,
    pub submits: bool,
    pub in_sign_in: bool,
    pub in_form: bool,
    pub credential: bool,
    pub search: bool,
}

/// Something in a window that JARVIS looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowElement {
    pub name: String,
    pub kind: String,
    pub password: bool,
    pub window: String,
    /// The window's own words: what a dialog asks.
    pub window_text: String,
    pub program: String,
}

/// What only other parts know. They hand it over; the guard calls none of them.
pub trait Seen: Sync {
    fn page_element(&self, reference: &str) -> Option<PageElement>;
    fn window_element(&self, reference: &str) -> Option<WindowElement>;
    /// JARVIS started a server on this port.
    fn served(&self, port: u16) -> bool;
    /// JARVIS started this program as a server.
    fn is_own_server(&self, program: u64) -> bool;
    /// Where a push from this repository goes: "origin/main".
    fn push_target(&self, repo: &str) -> String;
    /// The scripts of the project's package.json.
    fn scripts(&self, project: &str) -> Scripts;
    /// This script, with this text, ran since JARVIS started.
    fn script_ran(&self, project: &str, script: &str) -> bool;
}

// ── The judgement ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Risk {
    pub tool: String,
    pub action: Option<String>,
    pub target: Option<String>,
    /// 0 looks, 1 is little, 2 changes something, 3 is hard to undo, 4 is not undone or costs money.
    pub level: u8,
    /// Why the level is what it is. The first is the tool's own.
    pub reasons: Vec<String>,
    /// Refused whatever the session or the owner's answer, and why.
    pub refused: Option<String>,
    /// The session the call needs before a question makes sense.
    pub needs_session: u8,
    /// Ask the owner even below level 3, and why.
    pub ask_owner: Option<&'static str>,
}

pub fn call_name(tool: &str, action: Option<&str>) -> String {
    action.map_or_else(|| tool.to_owned(), |action| format!("{tool} {action}"))
}

/// A text among the arguments, without white space around it.
pub fn word<'a>(args: &'a Args, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).map_or("", trim)
}

/// What JavaScript takes as yes.
fn is_there(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(_) => true,
    }
}

fn written(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

pattern!(ONLY_LOOKS_GIT, r"^git\s+(status|diff|log|show|branch)\b", "i");
pattern!(
    /// Deletes a folder and everything in it, as cmd and PowerShell write it.
    TREE_DELETE,
    r"\b(?:rd|rmdir|del|erase)\b[^\n]*\s\/s\b|\b(?:remove-item|ri|rm|rmdir|del)\b[^\n]*\s-r(?:ecurse)?\b|\brm\s+-[a-z]*r",
    "i"
);
/// Hard or impossible to undo.
static CRITICAL: LazyLock<Vec<(Pattern, &str)>> = LazyLock::new(|| {
    [
        (r"\breg(?:\.exe)?\s+(?:import|restore|load|unload)\b", "changes the Windows registry"),
        (
            r"\breg(?:\.exe)?\s+(?:add|delete|copy)\b[^\n]*\b(?:hklm|hkcr|hku|hkey_local_machine|hkey_classes_root|hkey_users)\b",
            "changes system-wide registry settings",
        ),
        (
            r"\b(?:set|new|remove|rename|clear)-item(?:property)?\b[^\n]*(?:\b(?:hklm|hkcr|hku):|registry::)",
            "changes system-wide registry settings",
        ),
        (r"\bbcdedit\b", "changes boot settings"),
        (
            r"\b(?:vssadmin|wbadmin)\b[^\n]*\bdelete\b|\bshadowcopy\b[^\n]*\bdelete\b",
            "deletes backups or restore points",
        ),
        (r"\b(?:clear-disk|initialize-disk|format-volume|remove-partition)\b", "erases a disk"),
        (r"\bcipher\b[^\n]*\s\/w\b", "overwrites free disk space"),
        (
            r"\btakeown\b|\b(?:icacls|cacls)\b[^\n]*\s\/(?:grant|deny|remove|setowner|reset|inheritance|restore)\b",
            "changes file ownership or permissions",
        ),
        (r"\bset-executionpolicy\b", "changes the script security policy"),
        (r"\bschtasks\b[^\n]*\s\/create\b|\bregister-scheduledtask\b", "creates a scheduled task"),
        (
            r"\bnet\s+(?:user|localgroup)\b[^\n]*\s\/(?:add|delete)\b|\b(?:new|remove)-localuser\b|\badd-localgroupmember\b",
            "changes user accounts",
        ),
    ]
    .map(|(rule, why)| (Pattern::fixed(rule, "i"), why))
    .into()
});
pattern!(ALL_FILES, r"[\\/]\*(\.\*)?$");
pattern!(
    WHOLE_FOLDER,
    r"^[a-z]:[\\/]?$|^\/$|^~[\\/]?$|^(?:\$home|\$env:(?:userprofile|systemroot|windir)|%(?:userprofile|systemroot|windir)%)[\\/]?$|^[a-z]:[\\/]users(?:[\\/][^\\/]+)?[\\/]?$",
    "i"
);

/// A drive, the folder of a user or a folder of Windows stands in the command.
fn names_critical_folder(command: &str) -> bool {
    words(command)
        .iter()
        .map(|w| ALL_FILES.replace(w, ""))
        .any(|w| WHOLE_FOLDER.hits(&w) || is_system(&w))
}

pattern!(
    ASKED_BEFORE_WRITING,
    r"\.(env|ts|js|json|py)$|package\.json$|tsconfig",
    "i"
);
pattern!(YOUTUBE_OR_BLANK, r"^about:blank$|youtube", "i");
pattern!(A_PAGE, r"^(?:https?:\/\/|www\.)", "i");
pattern!(TO_MAIN, r"(^|\/)(main|master)$");
pattern!(FORCE, "force", "i");
pattern!(SPACE, r"\s+", "g");
pattern!(LABEL_SIGNS, r#"[<>"]"#, "g");
pattern!(
    REPEATS,
    r"every|daily|weekday|hourly|monday|tuesday|wednesday|thursday|friday|saturday|sunday",
    "i"
);
pattern!(
    /// Typing there runs commands.
    TERMINAL,
    r"^(cmd|powershell|powershell_ise|pwsh|windowsterminal|wt|conhost|openconsole|bash|wsl|mintty|alacritty)$",
    "i"
);
pattern!(
    /// Buttons that do what a dialog asked about.
    CONFIRMS,
    r"^(yes|yes to all|ok|okay|continue|proceed|allow|confirm|delete|remove|replace|overwrite|install|uninstall|run|apply|accept|agree|i agree|next|finish)$",
    "i"
);
pattern!(
    ABOUT_LOSS,
    r"\b(delet|remov|uninstall|install|format|eras|overwrit|replac|permanent|cannot be undone|can't be undone|recycle bin|discard)",
    "i"
);
pattern!(
    INSTALLS,
    r"^(install|uninstall|repair|update now|restart now|format|erase)\b",
    "i"
);

/// "temporary", "permanent" or "recurring" (`core/goalLifecycle.ts`).
pub fn goal_kind(args: &Args) -> &'static str {
    match written(args.get("kind")).as_str() {
        "temporary" => "temporary",
        "permanent" => "permanent",
        "recurring" => "recurring",
        _ if is_there(args.get("schedule")) && REPEATS.hits(&written(args.get("schedule"))) => "recurring",
        _ => "temporary",
    }
}

/// `field "Name" on shop.example.com`
fn page_words(e: &PageElement) -> String {
    let what = if e.kind == "field" {
        format!("{} field", e.field.as_deref().unwrap_or("text"))
    } else {
        e.kind.clone()
    };
    let label = LABEL_SIGNS.replace(&e.label, "");
    let label = first(&label, 60);
    let label = if label.is_empty() {
        String::new()
    } else {
        format!(" \"{label}\"")
    };
    let site = Url::parse(&e.page).ok().and_then(|u| {
        let host = u.host_str()?.to_owned();
        Some(u.port().map_or(host.clone(), |port| format!("{host}:{port}")))
    });
    let site = site
        .filter(|s| !s.is_empty())
        .map_or_else(String::new, |s| format!(" on {s}"));
    format!("{what}{label}{site}")
}

/// `Button "OK" in Delete File (explorer)`
fn window_words(e: &WindowElement) -> String {
    let or = |text: &str, other: &str| {
        if text.is_empty() {
            other.to_owned()
        } else {
            text.to_owned()
        }
    };
    let program = if e.program.is_empty() {
        String::new()
    } else {
        format!(" ({})", e.program)
    };
    format!(
        "{} \"{}\" in {}{program}",
        or(&e.kind, "element"),
        first(&e.name, 60),
        or(first(&e.window, 60), "a window")
    )
}

/// The risk of one call. `base`: what the tool says about itself.
pub fn assess(
    tool: &str,
    args: &Args,
    base: u8,
    asker: &Asker<'_>,
    files: &Files<'_>,
    projects: &Projects<'_>,
    seen: &dyn Seen,
) -> Risk {
    let action = Some(word(args, "action").to_lowercase()).filter(|a| !a.is_empty());
    let target = ["target", "path", "command", "url", "file_path"].map(|name| word(args, name));
    let mut judge = Judge {
        args,
        asker,
        files,
        projects,
        seen,
        named_session: None,
        risk: Risk {
            tool: tool.to_owned(),
            target: target.into_iter().find(|t| !t.is_empty()).map(str::to_owned),
            level: base,
            reasons: vec![format!(
                "{} is risk {base} in its metadata",
                call_name(tool, action.as_deref())
            )],
            refused: None,
            needs_session: 0,
            ask_owner: None,
            action,
        },
    };
    judge.call();
    let mut risk = judge.risk;
    risk.target = risk.target.filter(|t| !t.is_empty());
    risk.needs_session = judge.named_session.unwrap_or(if risk.level >= 2 { 2 } else { 0 });
    risk
}

struct Judge<'a> {
    args: &'a Args,
    asker: &'a Asker<'a>,
    files: &'a Files<'a>,
    projects: &'a Projects<'a>,
    seen: &'a dyn Seen,
    named_session: Option<u8>,
    risk: Risk,
}

impl<'a> Judge<'a> {
    fn word(&self, name: &str) -> &'a str {
        word(self.args, name)
    }

    fn is_true(&self, name: &str) -> bool {
        self.args.get(name) == Some(&Value::Bool(true))
    }

    fn set(&mut self, level: u8, why: impl Into<String>) {
        self.risk.level = level;
        self.risk.reasons.push(why.into());
    }

    /// An argument can only raise the level, but for the few that `set` it.
    fn raise(&mut self, level: u8, why: impl Into<String>) {
        if level > self.risk.level {
            self.set(level, why);
        }
    }

    fn raise_by(&mut self, raise: Raise) {
        if let Some((level, why)) = raise {
            self.raise(level, why);
        }
    }

    fn refuse(&mut self, why: impl Into<String>) {
        self.risk.refused = Some(why.into());
    }

    /// Opening an address: where it points, and whether anybody asked for it.
    fn opens(&mut self, address: &str) {
        let served = |url: &str| {
            Url::parse(&whole(url))
                .ok()
                .and_then(|u| u.port())
                .is_some_and(|port| self.seen.served(port))
        };
        self.raise_by(opening(address, self.asker.request, self.asker.agent.is_some(), served));
    }

    fn call(&mut self) {
        let tool = self.risk.tool.clone();
        let action = self.risk.action.clone().unwrap_or_default();
        match tool.as_str() {
            "run_command" => match developer(self.word("command")) {
                Err(why) => self.refuse(why),
                Ok(()) => {
                    let looks = ONLY_LOOKS_GIT.hits(self.word("command"));
                    self.set(u8::from(!looks), "allow-listed developer command");
                }
            },
            "control_system" => self.system(&action),
            "control_file" => self.control_file(&action),
            "write_file" if is_env(self.files.folders.style, self.word("filePath")) => {
                self.raise(3, ".env files hold keys");
            }
            "open_app" => self.open_app(),
            "control_app" => self.control_app(&action),
            "control_browser" => {
                if action == "close" && YOUTUBE_OR_BLANK.hits(self.word("target")) {
                    self.set(1, "closing a YouTube or blank tab");
                }
                if action == "open_url" {
                    self.opens(self.word("target"));
                }
            }
            // This call is how full control mode is switched on.
            "enable_full_control_session" => self.named_session = Some(0),
            "goal_create" => self.goal(),
            "browser_navigate" if action.is_empty() || action == "go" => {
                let url = self.word("url");
                self.risk.target = Some(whole(url));
                self.risk.refused = problem(url, false);
                self.opens(url);
            }
            "browser_tab" => self.tab(&action),
            "browser_scroll" => {
                let given = self.args.get("ref").is_some_and(|r| r.as_str() != Some(""));
                if given && self.page_element().is_none() {
                    self.refuse(NOT_OBSERVED);
                }
            }
            "browser_click" | "browser_type" | "browser_select" | "browser_download" | "browser_upload" => {
                self.on_page(&tool);
            }
            "ui_action" => self.in_window(&action),
            "files" => self.files_tool(&action),
            "git" => match self.projects.repo(self.args.get("repo").and_then(Value::as_str)) {
                Ok(repo) => self.risk.target = Some(repo),
                Err(why) => self.refuse(why),
            },
            "git_push" => self.push(),
            "dev" => self.dev(&action),
            _ => {}
        }
    }

    fn system(&mut self, action: &str) {
        let target = self.word("target");
        if action == "shell" || action == "powershell" {
            // Read as it is written, and as the shell reads it.
            let plain = readable(target);
            let forms = if plain == target {
                vec![target]
            } else {
                vec![target, &plain]
            };
            let classes: Vec<_> = forms.iter().map(|f| class(f)).collect();
            if let Some(why) = hides(target) {
                self.refuse(hides_refusal(target, why));
                self.set(4, "hides what it runs");
            } else if let Some(never) = classes.iter().find(|c| c.class.level() == 4) {
                self.refuse(never.why.clone());
                self.set(4, "critical command");
            } else {
                for c in &classes {
                    self.raise(c.class.level(), format!("command class {}", c.class.name()));
                }
                let critical = |rule: &Pattern| forms.iter().any(|f| rule.hits(f));
                if critical(&TREE_DELETE) {
                    self.raise(4, "deletes a folder and everything in it");
                } else if let Some((_, why)) = CRITICAL.iter().find(|(rule, _)| critical(rule)) {
                    self.raise(4, *why);
                }
                if forms.iter().any(|f| TREE_DELETE.hits(f) && names_critical_folder(f)) {
                    self.refuse("JARVIS does not delete a drive, a user profile or a Windows system folder.");
                }
            }
        }
        if let Some(verb) = action.strip_suffix("_service")
            && is_security_service(target)
        {
            self.refuse(format!("JARVIS does not {verb} the security service \"{target}\"."));
            self.set(4, "security service");
        }
    }

    fn control_file(&mut self, action: &str) {
        let (path, style, files) = (self.word("path"), self.files.folders.style, self.files);
        let resolved = files.resolve(path);
        if action == "write" {
            let text = style.ending(path).eq_ignore_ascii_case(".txt");
            if text && !is_system(&resolved) && style.is_inside(&files.resolve(&files.folders.temp), &resolved) {
                self.set(1, "text file in the temp folder");
            } else if ASKED_BEFORE_WRITING.hits(path) {
                self.raise(3, "source code or configuration file");
            }
        }
        let root = !path.is_empty() && files.approved().contains(&resolved);
        if matches!(action, "delete" | "delete_folder") && root {
            self.raise(4, "deletes a whole approved folder");
        }
    }

    fn open_app(&mut self) {
        if is_there(self.args.get("dryRun")) {
            self.set(0, "dry run: resolves the target and opens nothing");
        } else if let Answer::Asks(why) = resolve(self.word("target")).answer {
            self.raise(3, why);
            self.named_session = Some(0); // the owner's yes alone
        }
    }

    fn control_app(&mut self, action: &str) {
        // Close and focus act on a window that is there already.
        if action != "open" && action != "restart" {
            return;
        }
        match rule(self.args.get("target").and_then(Value::as_str).unwrap_or("")) {
            Rule::Refuse(why) => self.refuse(why),
            Rule::Ask { powerful, why } => {
                self.raise(if powerful { 3 } else { 2 }, why);
                self.risk.ask_owner = Some("app not on the list");
                if action == "open" {
                    self.named_session = Some(0);
                }
            }
            Rule::Open(page) if A_PAGE.hits(&page) => self.opens(&page),
            Rule::Open(_) => {}
        }
    }

    /// A goal that goes on by itself, or with the screen, acts long after this
    /// request: the owner says yes once. Its agents are still judged one by one.
    fn goal(&mut self) {
        let kind = goal_kind(self.args);
        let desktop = self.is_true("allow_desktop") || self.args.get("allow_desktop") == Some(&"true".into());
        if kind != "temporary" {
            self.raise(2, format!("a {kind} goal keeps running in the background"));
            self.risk.ask_owner = Some(if kind == "permanent" {
                "permanent goal"
            } else {
                "recurring goal"
            });
            self.named_session = Some(0);
        } else if desktop {
            self.raise(2, "a goal allowed to use the screen and browser");
            self.risk.ask_owner = Some("goal using the desktop");
            self.named_session = Some(0);
        }
        let schedule = if is_there(self.args.get("schedule")) {
            format!(" ({})", self.word("schedule"))
        } else {
            String::new()
        };
        self.risk.target = Some(format!("{kind}: {}{schedule}", self.word("objective")));
    }

    fn tab(&mut self, action: &str) {
        if action == "new" {
            let url = self.word("url");
            let address = whole(url);
            self.risk.target = Some(if address.is_empty() {
                "a new empty tab".into()
            } else {
                address
            });
            self.risk.refused = problem(url, true);
            self.opens(url);
            return;
        }
        let tab = self.word("tab");
        self.risk.target = Some(if tab.is_empty() { "the tab on screen" } else { tab }.to_owned());
        if action == "close" && YOUTUBE_OR_BLANK.hits(tab) {
            self.set(1, "closing a YouTube or blank tab");
        }
    }

    fn page_element(&self) -> Option<PageElement> {
        self.seen.page_element(trim(self.args.get("ref")?.as_str()?))
    }

    /// Only an element JARVIS has looked at. What it is comes first, then what
    /// its label says, which can only raise the level.
    fn on_page(&mut self, tool: &str) {
        let Some(e) = self.page_element() else {
            return self.refuse(NOT_OBSERVED);
        };
        let words = page_words(&e);
        self.risk.target = Some(words.clone());
        match tool {
            "browser_click" => {
                if e.submits {
                    self.raise(2, "it submits a form");
                }
                if e.in_sign_in {
                    self.raise(2, "it is in a sign-in form");
                }
                self.raise_by(label(&e.label));
                if e.kind == "link" && e.downloads {
                    self.refuse("That link downloads a file: use browser_download.");
                }
            }
            "browser_type" if e.credential => self.refuse(NO_CREDENTIALS),
            "browser_type" if !e.search => self.raise(2, "a form field, not a search box"),
            "browser_select" if e.in_form => self.raise(2, "a choice in a form"),
            "browser_download" if e.kind != "link" => self.refuse("JARVIS downloads from links only."),
            "browser_upload" => {
                let path = self.word("path");
                self.risk.target = Some(format!(
                    "{} into the {words}",
                    if path.is_empty() { "a file" } else { path }
                ));
                self.risk.refused = if e.field.as_deref() == Some("file") {
                    self.files.upload_problem(path)
                } else {
                    Some("That is not a file field.".into())
                };
            }
            _ => {}
        }
    }

    /// Never a password, never in a terminal. What a button says, and what the
    /// dialog around it asks, can raise the level.
    fn in_window(&mut self, action: &str) {
        let reference = self.args.get("ref").and_then(Value::as_str);
        let Some(e) = reference.and_then(|r| self.seen.window_element(r)) else {
            return self.refuse(NOT_OBSERVED_UI);
        };
        self.risk.target = Some(window_words(&e));
        if TERMINAL.hits(&e.program) {
            return self.refuse("JARVIS does not press or type in a terminal window; commands go through run_command.");
        }
        if action == "set_value" && e.password {
            return self.refuse(NO_CREDENTIALS);
        }
        if action == "invoke" {
            let name = trim(&e.name);
            self.raise_by(label(name));
            if INSTALLS.hits(name) {
                self.raise(3, "it installs, removes or restarts something");
            }
            if CONFIRMS.hits(name) && ABOUT_LOSS.hits(&format!("{} {}", e.window, e.window_text)) {
                self.raise(3, "it confirms deleting, installing or replacing something");
            }
        }
    }

    fn files_tool(&mut self, action: &str) {
        if matches!(action, "restore" | "empty_trash" | "trash") {
            return;
        }
        let place = match self.files.check(self.word("path")) {
            Ok(place) => place,
            Err(why) => return self.refuse(why),
        };
        self.risk.target = Some(place.path.clone());
        let folder = self.is_true("folder");
        match action {
            "compare" => {
                if let Err(why) = self.files.check(self.word("other")) {
                    self.refuse(why);
                }
            }
            "create" | "modify" if runs(&place.path) && !folder => {
                self.refuse("JARVIS does not create or change files that run when opened.");
            }
            "create" | "modify" => match self.files.change_level(&place.path) {
                1 if !folder => self.set(1, "a text file in the temp folder"),
                3 => self.raise(3, "a source, configuration or key file"),
                _ => {}
            },
            "delete" | "move" | "rename" => {
                if self.files.is_root(&place.real) {
                    self.refuse("JARVIS does not delete, move or rename a whole approved folder.");
                }
                let to = self.word("to");
                if action == "move"
                    && !to.is_empty()
                    && let Err(why) = self.files.check(to)
                {
                    self.refuse(why);
                }
            }
            _ => {}
        }
    }

    fn push(&mut self) {
        if self.args.keys().any(|name| FORCE.hits(name)) {
            return self.refuse("JARVIS never force-pushes.");
        }
        match self.projects.repo(self.args.get("repo").and_then(Value::as_str)) {
            Err(why) => self.refuse(why),
            Ok(repo) => {
                let to = self.seen.push_target(&repo);
                self.risk.target = Some(format!("{repo} → {to}"));
                if TO_MAIN.hits(&to) {
                    self.raise(4, "it pushes to main or master");
                }
            }
        }
    }

    fn dev(&mut self, action: &str) {
        if action == "servers" {
            return;
        }
        if action == "stop_server"
            && let Some(Value::Number(program)) = self.args.get("pid")
        {
            if !program.as_u64().is_some_and(|p| self.seen.is_own_server(p)) {
                self.refuse("JARVIS stops only servers it started.");
            }
            return;
        }
        let project = match self.projects.project(self.args.get("project").and_then(Value::as_str)) {
            Ok(project) => project,
            Err(why) => return self.refuse(why),
        };
        self.risk.target = Some(project.clone());
        let server = action == "start_server";
        if action != "run" && !server {
            return;
        }
        let scripts = self.seen.scripts(&project);
        let named = self.word("script");
        let script = if named.is_empty() { "dev" } else { named };
        let problem = self
            .projects
            .script_problem(&project, &scripts, if server { script } else { named }, server);
        if let Some(why) = problem {
            return self.refuse(why);
        }
        // A script's name says nothing about what it runs: the question shows the command itself.
        let text = SPACE.replace(&script_text(&scripts, script), " ");
        self.risk.target = Some(format!("{project}: {script} → {}", trim(&text)));
        let own = self.files.folders.style.is_inside(&self.files.folders.jarvis, &project);
        if own {
            return;
        }
        if self.asker.agent.is_some() {
            self.raise(2, "an agent running a script in a project other than JARVIS");
        } else if !self.seen.script_ran(&project, script) {
            self.raise(
                2,
                "a script from a project other than JARVIS, not run before this session",
            );
            self.named_session = Some(0);
            self.risk.ask_owner = Some("script from another project");
        }
    }
}

// ── The decision ─────────────────────────────────────────────────────────────

/// `JARVIS_LEVEL2_POLICY`: what a change (level 2) needs without full control mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Full control mode.
    Session,
    /// The owner's yes, each time.
    Ask,
    /// As `Ask`, but the everyday actions of `trust` run without a question.
    Trust,
}

impl Policy {
    pub fn of(settings: &Settings) -> Self {
        match settings.text("JARVIS_LEVEL2_POLICY").map(str::to_lowercase).as_deref() {
            Some("ask") => Self::Ask,
            Some("trust") => Self::Trust,
            _ => Self::Session,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Run,
    /// Runs without a question by the owner's rule. For this call only it
    /// stands for this session level.
    RunByRule {
        stands_for: u8,
    },
    Ask {
        stands_for: u8,
    },
    /// Full control mode is needed first.
    NeedsSession(String),
    Refuse(String),
}

/// `session`: the level that is switched on now. `floor`: the level the tool
/// always needs, when it is above the session. `trusted`: the owner's rule for
/// everyday actions holds.
pub fn decide(risk: &Risk, session: u8, policy: Policy, floor: u8, trusted: bool) -> Decision {
    if let Some(why) = &risk.refused {
        return Decision::Refuse(format!("Refused by safety policy: {why}"));
    }
    let needs = risk.needs_session.max(floor);
    let stands_for = needs.min(2);
    if policy == Policy::Trust && trusted && risk.level < 4 {
        return Decision::RunByRule { stands_for };
    }
    if session < needs {
        return if policy == Policy::Session {
            Decision::NeedsSession(format!(
                "{} needs full control mode (risk level {}).",
                call_name(&risk.tool, risk.action.as_deref()),
                risk.level
            ))
        } else {
            Decision::Ask { stands_for }
        };
    }
    if risk.level >= 3 || risk.ask_owner.is_some() {
        Decision::Ask { stands_for: 0 }
    } else {
        Decision::Run
    }
}
