//! What JARVIS may open: the lists of pages and apps, the apps it asks about,
//! and what is refused (`security/openAppPolicy.ts`). `open_app` opens the lists
//! and Command Prompt only; `control_app` also opens other apps by name, but asks.

use jarvis_base::numbers::trim;
use jarvis_base::pattern;
use jarvis_base::text::length;

const PAGES: [(&str, &str); 11] = [
    ("youtube", "https://www.youtube.com"),
    ("https://www.youtube.com", "https://www.youtube.com"),
    ("google", "https://www.google.com"),
    ("https://www.google.com", "https://www.google.com"),
    ("gmail", "https://mail.google.com"),
    ("https://mail.google.com", "https://mail.google.com"),
    ("github", "https://github.com"),
    ("https://github.com", "https://github.com"),
    ("whatsapp", "https://web.whatsapp.com"),
    ("whats app", "https://web.whatsapp.com"),
    ("https://web.whatsapp.com", "https://web.whatsapp.com"),
];
const APPS: [(&str, &str); 16] = [
    ("chrome", "chrome.exe"),
    ("notepad", "notepad.exe"),
    ("calculator", "calc.exe"),
    ("calc", "calc.exe"),
    ("vscode", "code"),
    ("vs code", "code"),
    ("code", "code"),
    ("visual studio code", "code"),
    ("settings", "ms-settings:"),
    ("downloads", "shell:Downloads"),
    ("spotify", "spotify:"),
    ("firefox", "firefox.exe"),
    ("mozilla firefox", "firefox.exe"),
    ("google chrome", "chrome.exe"),
    ("edge", "msedge.exe"),
    ("microsoft edge", "msedge.exe"),
];
const ASKED_ABOUT: [(&str, &str); 2] = [("cmd", "cmd.exe"), ("command prompt", "cmd.exe")];

fn listed(list: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    list.iter().find(|(known, _)| *known == name).map(|(_, open)| *open)
}

pattern!(PROGRAM_FILE, r"\.exe$", "i");
pattern!(WINDOWS_PLACE, r"^(ms-settings|shell):", "i");

/// Only Windows can open it: a program file, a Settings page or a shell folder.
pub fn only_windows(open: &str) -> bool {
    PROGRAM_FILE.hits(open) || WINDOWS_PLACE.hits(open)
}

/// What `open_app` makes of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub asked: String,
    pub open: String,
    pub answer: Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Opens,
    /// Only with the owner's yes, and why.
    Asks(&'static str),
    Refused(&'static str),
}

pattern!(SHELL_SIGNS, r"[&|^%><;]");
pattern!(A_PATH, r"^\\\\|^[a-zA-Z]:[\\/]|^\/");
pattern!(RUNS, r"\.(bat|cmd|ps1|vbs|js|exe)$", "i");
pattern!(ADDRESS, r"^https?:\/\/|^www\.", "i");

pub fn resolve(target: &str) -> Resolved {
    let asked = trim(target);
    let name = asked.to_lowercase();
    let of = |open: &str, answer| Resolved {
        asked: asked.to_owned(),
        open: open.to_owned(),
        answer,
    };
    if asked.is_empty() {
        return of("", Answer::Refused("Target is empty."));
    }
    let refused = |why| of(asked, Answer::Refused(why));
    if SHELL_SIGNS.hits(asked) || A_PATH.hits(asked) {
        return refused("Target contains a path or shell metacharacter blocked by open_app policy.");
    }
    let app = listed(&APPS, &name);
    let about = listed(&ASKED_ABOUT, &name);
    if RUNS.hits(asked) && app.is_none() && about.is_none() {
        return refused("Executable/script targets are blocked unless explicitly allowlisted.");
    }
    if let Some(open) = listed(&PAGES, &name).or(app) {
        return of(open, Answer::Opens);
    }
    if let Some(open) = about {
        return of(open, Answer::Asks("Opening Command Prompt requires explicit approval."));
    }
    refused(if ADDRESS.hits(asked) {
        "Raw URLs are blocked unless they exactly match the open_app allowlist."
    } else {
        "Target is not in the open_app allowlist."
    })
}

/// Programs that run commands or change the system: the owner answers at the
/// console, as for cmd.
#[rustfmt::skip]
const POWERFUL: [&str; 40] = [
    "cmd", "command prompt", "powershell", "windows powershell", "powershell ise", "powershell_ise", "pwsh", "terminal",
    "windows terminal", "windowsterminal", "wt", "wsl", "bash", "sh", "ubuntu", "git bash", "conhost", "regedit",
    "regedt32", "registry editor", "reg", "mmc", "msconfig", "taskschd", "task scheduler", "mshta", "wscript", "cscript",
    "rundll32", "regsvr32", "msiexec", "installutil", "schtasks", "bitsadmin", "certutil", "diskpart", "bcdedit",
    "python", "pythonw", "node",
];
pattern!(
    /// Files that run something or change settings when Windows opens them. `.exe` is judged by its name.
    RUNS_WHEN_OPENED,
    r"\.(?:bat|cmd|com|ps1|psm1|vbs|vbe|js|jse|wsf|wsh|hta|msi|msp|scr|pif|lnk|url|reg|inf|cpl|jar|py|pyw|appref-ms|application|gadget|scf|settingcontent-ms)$",
    "i"
);
pattern!(
    /// An app's name as people say it: no path and no address.
    PLAIN_NAME,
    r"^[\p{L}\p{N}](?:[\p{L}\p{N} ._+()'-]*[\p{L}\p{N}+)])?$",
    "u"
);
pattern!(CMD_SIGNS, r#"[&|^<>%"\u0000-\u001f]"#);
pattern!(WEB, r"^https?:\/\/|^www\.[^\s]+$");
pattern!(CHROME, r"(?:^|[\\/])chrome\.exe$");
pattern!(CONSOLE_FILE, r"\.msc$");
pattern!(EXE, r"\.exe$");

/// What `control_app` does with a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Opens without a question; this is what Windows is given.
    Open(String),
    /// `powerful`: answered at the console, never by voice.
    Ask {
        powerful: bool,
        why: &'static str,
    },
    Refuse(String),
}

pub fn rule(target: &str) -> Rule {
    let wanted = trim(target);
    let refuse = |why: &str| Rule::Refuse(why.to_owned());
    if wanted.is_empty() {
        return refuse("no app was named.");
    }
    // Before anything else: `start` would read these as commands or variables.
    if CMD_SIGNS.hits(target) {
        return Rule::Refuse(format!(
            "\"{wanted}\" contains characters Command Prompt would run as a command."
        ));
    }
    let lower = wanted.to_lowercase();
    // A page, and Chrome by any path, go to JARVIS's own Chrome; the path itself is never run.
    if WEB.hits(&lower) {
        return Rule::Open(wanted.to_owned());
    }
    if CHROME.hits(&lower) {
        return Rule::Open("chrome.exe".to_owned());
    }
    let name = EXE.replace(&lower, "");
    let program = format!("{name}.exe");
    let known = listed(&APPS, &name)
        .or_else(|| listed(&PAGES, &name))
        .or_else(|| APPS.iter().find(|(_, open)| *open == program).map(|(_, open)| *open));
    if let Some(open) = known {
        return Rule::Open(open.to_owned());
    }
    // A longer name would not be shown whole in the question.
    if !PLAIN_NAME.hits(&name) || length(wanted) > 80 {
        return refuse("JARVIS opens apps by their name, not by a path or an address of a program.");
    }
    if RUNS_WHEN_OPENED.hits(&lower) {
        return refuse("the file runs something when it is opened.");
    }
    let powerful = POWERFUL.contains(&name.as_str()) || CONSOLE_FILE.hits(&name);
    Rule::Ask {
        powerful,
        why: if powerful {
            "the app can run commands or change the system"
        } else {
            "the app is not on the list JARVIS opens without asking"
        },
    }
}
