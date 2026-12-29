//! Which open windows belong to the app that was named (`control/appMatch.ts`).
//!
//! The title of a browser's window is that of its page, so the name of a site
//! would close a whole browser. By the owner's decision apps, windows and
//! programs never close the browser: tabs have their own tools, and only
//! JARVIS's own Chrome is closed as a whole.

use jarvis_base::hits;
use jarvis_base::numbers::trim;
use jarvis_base::text::{first, length};
use jarvis_pc::desk::Window;

/// What people call an app, and what its program is called.
const PROGRAMS: [(&str, &str); 8] = [
    ("command prompt", "cmd"),
    ("windows terminal", "windowsterminal"),
    ("windows powershell", "powershell"),
    ("google chrome", "chrome"),
    ("edge", "msedge"),
    ("microsoft edge", "msedge"),
    ("mozilla firefox", "firefox"),
    ("brave browser", "brave"),
];

#[rustfmt::skip]
const BROWSERS: [(&str, &str); 19] = [
    ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("brave", "Brave"), ("opera", "Opera"),
    ("opera_gx", "Opera GX"), ("vivaldi", "Vivaldi"), ("iexplore", "Internet Explorer"), ("chromium", "Chromium"),
    ("arc", "Arc"), ("thorium", "Thorium"), ("waterfox", "Waterfox"), ("librewolf", "LibreWolf"),
    ("floorp", "Floorp"), ("zen", "Zen"), ("palemoon", "Pale Moon"), ("seamonkey", "SeaMonkey"),
    ("browser", "Yandex Browser"), ("duckduckgo", "DuckDuckGo"),
];

/// "notepad" for "Notepad.exe".
pub fn program(name: &str) -> String {
    let lower = name.to_lowercase();
    let lower = trim(&lower);
    lower.strip_suffix(".exe").unwrap_or(lower).to_owned()
}

/// The program that is meant.
fn meant(target: &str) -> String {
    let name = program(target);
    let known = PROGRAMS.iter().find(|(said, _)| *said == name);
    known.map_or(name, |(_, program)| (*program).to_owned())
}

/// The browser's name, when this program is one.
pub fn browser(name: &str) -> Option<&'static str> {
    let name = program(name);
    BROWSERS.iter().find(|(known, _)| *known == name).map(|(_, said)| *said)
}

/// Apps whose window is not one of a program with their name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Known {
    /// calc.exe ends once Calculator is there.
    Calculator,
    Code,
    CommandPrompt,
    Settings,
    Camera,
}

impl Known {
    fn of(target: &str) -> Option<Self> {
        let lower = target.to_lowercase();
        Some(match trim(&lower) {
            "calculator" | "calc" => Self::Calculator,
            "vscode" | "vs code" | "code" => Self::Code,
            "cmd" | "command prompt" => Self::CommandPrompt,
            "settings" | "ms-settings" | "notification settings" => Self::Settings,
            "camera" | "webcam" | "webcam camera" => Self::Camera,
            _ => return None,
        })
    }

    /// Whether a title or a program's name speaks of it.
    fn is_in(self, text: &str) -> bool {
        match self {
            Self::Calculator => hits!("calculator", "i", text),
            Self::Code => hits!("visual studio code|^code$", "i", text),
            // Not Windows Terminal: it runs PowerShell too, and JARVIS.
            Self::CommandPrompt => hits!("command prompt|^cmd$", "i", text),
            Self::Settings => hits!("^settings$", "i", text),
            Self::Camera => hits!("^camera$|^windowscamera$", "i", text),
        }
    }

    /// Whether the window is the app itself, and not one whose title speaks of it.
    /// `ApplicationFrameHost` shows every app of the Store, a terminal runs any shell.
    fn is_itself(self, window: &Window) -> bool {
        let title = window.title.as_str();
        match (self, program(&window.program).as_str()) {
            (Self::Calculator, "calculatorapp" | "calculator")
            | (Self::Code, "code")
            | (Self::CommandPrompt, "cmd")
            | (Self::Settings, "systemsettings")
            | (Self::Camera, "windowscamera") => true,
            (Self::Calculator, "applicationframehost") => hits!("^calculator$", "i", title),
            (Self::Settings, "applicationframehost") => hits!("^settings$", "i", title),
            (Self::Camera, "applicationframehost") => hits!("^camera$", "i", title),
            (Self::CommandPrompt, "windowsterminal" | "conhost") => hits!(r"command prompt|cmd\.exe", "i", title),
            _ => false,
        }
    }
}

/// Whether a title or a program's name speaks of the app.
pub fn speaks_of(target: &str, text: &str) -> bool {
    Known::of(target).map_or_else(
        || text.to_lowercase().contains(&program(target)),
        |known| known.is_in(text),
    )
}

/// How the windows were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The program has the name.
    Program,
    /// One program has it in its name: Notepad++ for "notepad", when Notepad is not open.
    Partial,
    /// Only titles have it.
    Title,
    Nothing,
}

/// Shorter names are not looked for inside of others: "e" is in most.
const SHORTEST_PART: usize = 3;

pub fn matching(target: &str, all: &[Window]) -> (By, Vec<Window>) {
    let name = meant(target);
    if name.is_empty() {
        return (By::Nothing, Vec::new());
    }
    let those = |is_it: &dyn Fn(&Window) -> bool| -> Vec<Window> {
        all.iter().filter(|window| is_it(window)).cloned().collect()
    };
    let exact = those(&|window| program(&window.program) == name);
    if !exact.is_empty() {
        return (By::Program, exact);
    }
    let known = Known::of(target);
    let own = those(&|window| known.is_some_and(|known| known.is_itself(window)));
    if !own.is_empty() {
        return (By::Program, own);
    }
    if length(&name) >= SHORTEST_PART {
        let part = those(&|window| program(&window.program).contains(&name));
        let one = part.first().map(|window| program(&window.program));
        if one.is_some_and(|one| part.iter().all(|window| program(&window.program) == one)) {
            return (By::Partial, part);
        }
    }
    // Names of programs only for the apps above: "host" would mean every "…host" otherwise.
    let titled =
        those(&|window| speaks_of(target, &window.title) || known.is_some_and(|known| known.is_in(&window.program)));
    if titled.is_empty() {
        (By::Nothing, titled)
    } else {
        (By::Title, titled)
    }
}

/// What closing an app may close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Nothing,
    /// A browser was named as an app.
    Browser(&'static str),
    /// Only a page in a browser has that name.
    Page(&'static str),
    /// `exact`: the program that was named, and not a part of a name or a title.
    Close {
        windows: Vec<Window>,
        exact: bool,
    },
}

pub fn to_close(target: &str, all: &[Window]) -> Plan {
    let (by, windows) = matching(target, all);
    let named = windows.iter().find_map(|window| browser(&window.program));
    match named {
        _ if by == By::Nothing => Plan::Nothing,
        Some(name) if by != By::Title => Plan::Browser(name),
        named => {
            let others: Vec<Window> = windows
                .into_iter()
                .filter(|window| browser(&window.program).is_none())
                .collect();
            match named {
                Some(name) if others.is_empty() => Plan::Page(name),
                _ => Plan::Close {
                    windows: others,
                    exact: by == By::Program,
                },
            }
        }
    }
}

pub fn no_browser(name: &str) -> String {
    format!(
        "I don't close the {name} browser through app, window or process control: that would close your own {name} \
         windows too. I can close a tab, or say \"close the browser\" to close JARVIS's own Chrome."
    )
}

pub fn no_page(target: &str, name: &str) -> String {
    format!("\"{target}\" is a page open in {name}, not an app. Ask me to close the {target} tab instead.")
}

fn one_line(text: &str) -> String {
    jarvis_base::replaced!(text, r"\s+", "g", " ").trim().to_owned()
}

/// A title short enough to be said.
pub fn short(title: &str) -> String {
    if length(title) > 40 {
        format!("{}…", first(title, 39))
    } else {
        title.to_owned()
    }
}

/// The one window that is meant.
///
/// # Errors
/// There are more: a question that names them, and never the first one.
pub fn one_or_ask(target: &str, windows: Vec<Window>) -> Result<Option<Window>, String> {
    if windows.len() < 2 {
        return Ok(windows.into_iter().next());
    }
    let title = |window: &Window| {
        let title = one_line(&window.title);
        let title = if title.is_empty() { &window.program } else { &title };
        format!("\"{}\"", short(title))
    };
    let shown: Vec<String> = windows.iter().take(3).map(title).collect();
    let list = match (windows.len() - shown.len(), shown.split_last()) {
        (0, Some((last, others))) => format!("{} or {last}", others.join(", ")),
        (more, _) => format!("{} or one of {more} more", shown.join(", ")),
    };
    Err(format!("Which {} window, sir? {list}?", first(&one_line(target), 30)))
}

/// The panel with the notifications on the right of the screen. It is no
/// program: only Windows+A opens it, and it goes away when another window comes
/// to the front.
pub fn is_panel(target: &str) -> bool {
    hits!(
        r"^(?:the |my )?(?:notifications?(?: (?:bar|panel|cent(?:er|re)))?|action cent(?:er|re))$",
        "i",
        trim(target)
    )
}

/// Whether the window in front is that panel, by its name in an English Windows.
pub fn shows_panel(front: Option<&Window>) -> bool {
    front.is_some_and(|window| hits!("^action cent(?:er|re)$", "i", window.title.trim()))
}

/// Programs that JARVIS itself may run in, and that run commands.
const OWN: [&str; 5] = ["antigravity", "code", "windowsterminal", "powershell", "cmd"];

/// Asked about before it is closed, also when closing runs without a question.
pub fn is_guarded(name: &str) -> bool {
    let name = name.to_lowercase();
    OWN.iter().any(|own| name.contains(own))
}

/// Whether the name that was said means one of those.
pub fn means_guarded(target: &str) -> bool {
    is_guarded(&meant(target)) || is_guarded(target)
}
