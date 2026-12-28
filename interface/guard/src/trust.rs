//! What JARVIS does without asking when `JARVIS_LEVEL2_POLICY=trust`
//! (`security/ownerTrust.ts`). The owner, 2026-12-27: opening and closing an app
//! is not a deletion; ask only where something can be lost, sent or changed in
//! Windows.
//!
//! A list of what is let through, never of what is held back: what is not here
//! asks, also a new action nobody thought of. A refusal stays a refusal, and an
//! argument that made the call riskier makes it ask. The request must name such
//! an action itself, so that text on a page cannot get a key pressed. Agents,
//! goals and repairs may only open, close and arrange windows.

use jarvis_base::pattern;
use jarvis_base::pattern::Pattern;

use crate::command::only_reads;
use crate::files::Files;
use crate::risk::{Args, Asker, Risk, word};

pattern!(
    FILE_WORDS,
    r"\b(?:create|make|new|write|save|edit|change|update|add|copy|move|rename|put|restore|folder|file|note)\b",
    "i"
);
pattern!(
    HAND_WORDS,
    r"\b(?:click|press|type|write|enter|hit|scroll|drag|select|choose|tick|check|copy|paste|save|undo|redo|key|shortcut|mouse|keyboard|fill)\b",
    "i"
);
pattern!(GIT_WORDS, r"\b(?:commit|save|switch|branch|change)\b", "i");
pattern!(STOP_WORDS, r"\b(?:stop|end|close|shut)\b", "i");
pattern!(
    /// Keys that close, delete or run something in whatever is in front.
    HARD_KEYS,
    r"(?:f4|\bw\b|\br\b|\bx\b|delete|\bdel\b|\besc\b)",
    "i"
);
pattern!(NETWORK, "network address");
pattern!(NO_LETTERS, r"[^\p{L}\p{N}]+", "gu");
pattern!(EXE, r"\.exe$");

struct Asked<'a> {
    args: &'a Args,
    request: &'a str,
    risk: &'a Risk,
    files: &'a Files<'a>,
}

impl Asked<'_> {
    /// No argument made it riskier than the action itself is.
    fn not_raised(&self) -> bool {
        self.risk.reasons.len() == 1 || self.risk.level <= 1
    }

    /// Every word of the program's name was said: never one JARVIS picked itself.
    fn is_named(&self) -> bool {
        let words = |text: &str| NO_LETTERS.replace(&text.to_lowercase(), " ");
        let said = format!(" {} ", words(self.request));
        let name = words(&EXE.replace(&word(self.args, "target").to_lowercase(), ""));
        let name = name.trim();
        name.encode_utf16().count() > 1 && said.contains(&format!(" {name} "))
    }

    fn is_free(&self, path: &str) -> bool {
        self.files.disk.real(&self.files.resolve(path)).is_none()
    }

    /// Nothing is overwritten: there is nothing yet where the file goes.
    fn nothing_lost(&self) -> bool {
        let w = |name| word(self.args, name);
        let to = [
            w("destination"),
            w("to"),
            if w("action") == "write" { w("path") } else { "" },
        ];
        to.into_iter().find(|t| !t.is_empty()).is_none_or(|to| self.is_free(to))
    }

    fn soft_keys(&self) -> bool {
        if word(self.args, "action") != "press_hotkey" {
            return true;
        }
        let keys = ["keys", "key", "hotkey"]
            .iter()
            .find_map(|name| self.args.get(*name).filter(|v| !v.is_null()))
            .map_or_else(|| "\"\"".to_owned(), ToString::to_string);
        keys.len() > 2 && !HARD_KEYS.hits(&keys)
    }
}

/// Whether this call runs without a question. `risk` is the judgement of it.
pub fn without_asking(tool: &str, args: &Args, asker: &Asker<'_>, risk: &Risk, files: &Files<'_>) -> bool {
    if risk.refused.is_some() || risk.level >= 4 {
        return false;
    }
    let action = word(args, "action").to_lowercase();
    let action = action.as_str();
    let a = Asked {
        args,
        request: asker.request.unwrap_or(""),
        risk,
        files,
    };
    let said = |rule: &Pattern| rule.hits(a.request);
    // Also for agents, goals and repairs.
    let alone = match (tool, action) {
        ("open_app", "") => a.not_raised(),
        ("control_app", "open" | "close" | "focus" | "restart") => risk.level <= 2 && risk.ask_owner.is_none(),
        ("control_window", "close" | "close_current" | "focus" | "minimize" | "maximize" | "move" | "resize") => {
            a.not_raised()
        }
        _ => false,
    };
    if alone || !asker.direct {
        return alone;
    }
    match (tool, action) {
        // An app that is not on the list; one that can run commands only by its name.
        ("control_app", "open" | "restart") => risk.level <= 2 || a.is_named(),
        ("control_browser", "open_url" | "focus" | "refresh" | "close" | "close_current") => {
            risk.level <= 2 && !risk.reasons.last().is_some_and(|r| NETWORK.hits(r))
        }
        ("browser_navigate", "" | "go" | "back" | "forward" | "reload")
        | ("browser_tab", "new" | "switch" | "close")
        | ("control_system", "settings") => a.not_raised(),
        ("control_keyboard", "type" | "press_key" | "press_hotkey") => said(&HAND_WORDS) && a.soft_keys(),
        ("control_mouse", "move" | "click" | "right_click" | "double_click" | "scroll" | "drag")
        | ("clipboard", "write") => said(&HAND_WORDS),
        ("ui_action", "set_value" | "invoke" | "focus") => said(&HAND_WORDS) && a.not_raised(),
        ("control_file", "create_folder" | "write" | "copy" | "move" | "rename") => {
            said(&FILE_WORDS) && a.not_raised() && a.nothing_lost()
        }
        ("write_file", "") => {
            let path = word(args, "filePath");
            said(&FILE_WORDS) && a.not_raised() && !path.is_empty() && a.is_free(path)
        }
        // An earlier version is kept in JARVIS's trash.
        ("files", "create" | "modify" | "rename" | "move" | "restore") => said(&FILE_WORDS) && a.not_raised(),
        ("control_process", "kill" | "restart") => a.is_named(),
        ("control_system", "powershell") => only_reads(word(args, "target")),
        ("git", "commit" | "switch") => said(&GIT_WORDS) && a.not_raised(),
        ("dev", "stop_server") => said(&STOP_WORDS),
        _ => false,
    }
}
