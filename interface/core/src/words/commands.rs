//! Commands typed or said in fixed words: "self-heal …" and "model …"
//! (`core/selfHealCommands.ts`, `core/modelCommands.ts`). Reading only;
//! nothing is done here.

use jarvis_base::numbers::trim;
use jarvis_base::text::first;
use jarvis_base::{found, hits, pattern, replaced};
use serde::Serialize;

pattern!(SELF_HEAL, r"^self[\s-]*heal(?:\s+(.*))?$");
const MODE: &str = r"(?:during[\s-]*)?(idle|conversation)\s+(?:self[\s-]*)?healing";
pattern!(
    MODE_ON_FIRST,
    format!(r"^(?:turn|switch|set)\s+(on|off)\s+(?:the\s+)?{MODE}$")
);
pattern!(
    MODE_ON_LAST,
    format!(r"^(?:turn|switch|set)\s+(?:the\s+)?{MODE}\s+(on|off)$")
);
pattern!(
    MODE_VERB,
    format!(r"^(enable|disable|activate|deactivate)\s+(?:the\s+)?{MODE}$")
);
pattern!(
    ALWAYS_ON,
    r"^(?:(?:turn|switch)\s+off|disable|stop)\s+(?:the\s+)?(?:error\s+)?(?:detection|recording)$"
);
pattern!(
    ISSUES,
    r"^(?:show|list|give|tell)(?:\s+me)?\s+(?:your|jarvis)\s+(?:pending|open|current|active)\s+(?:issues|errors|problems)$"
);
pattern!(
    HISTORY,
    r"^(?:show|list|give|tell)(?:\s+me)?\s+(?:your\s+|the\s+)?(?:repair|healing|self[\s-]*healing)\s+history$"
);
pattern!(
    STATUS,
    r"^(?:show|give|tell)(?:\s+me)?\s+(?:your\s+|the\s+)?self[\s-]*heal(?:ing)?\s+status$"
);
pattern!(ISSUE_ID, r"^iss-[0-9a-f]{12}$");
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SelfHeal {
    Status,
    Now,
    Issues {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    History,
    /// Healing while the owner is away (idle), or during a conversation.
    Mode {
        mode: String,
        on: bool,
    },
    /// Noticing and writing down errors cannot be switched off.
    AlwaysOn,
    Close {
        ids: Vec<String>,
    },
    Help {
        #[serde(skip_serializing_if = "Option::is_none")]
        unknown: Option<String>,
    },
}

/// The self-healing command in this text, or `None` when it is none.
pub fn self_heal(text: &str) -> Option<SelfHeal> {
    let t = replaced!(&text.to_lowercase(), "[,;:!?]+", "g", " ");
    let t = replaced!(&t, r"\.+\s*$", "", "");
    let t = trim(&replaced!(&t, r"\s+", "g", " ")).to_owned();
    let t = replaced!(&t, r"^(?:(?:hey|ok|okay)\s+)?jarvis\s+", "", "");
    let t = replaced!(&t, r"^please\s+", "", "");
    let t = trim(&replaced!(&t, r"\s+please$", "", "")).to_owned();
    if let Some(hit) = SELF_HEAL.find(&t) {
        return Some(explicit(trim(hit.text(1))));
    }
    let mode = |mode: &str, on| {
        Some(SelfHeal::Mode {
            mode: mode.to_owned(),
            on,
        })
    };
    if let Some(hit) = MODE_ON_FIRST.find(&t) {
        return mode(hit.text(2), hit.text(1) == "on");
    }
    if let Some(hit) = MODE_ON_LAST.find(&t) {
        return mode(hit.text(1), hit.text(2) == "on");
    }
    if let Some(hit) = MODE_VERB.find(&t) {
        return mode(hit.text(2), matches!(hit.text(1), "enable" | "activate"));
    }
    if ALWAYS_ON.hits(&t) {
        Some(SelfHeal::AlwaysOn)
    } else if ISSUES.hits(&t) {
        Some(SelfHeal::Issues { id: None })
    } else if HISTORY.hits(&t) {
        Some(SelfHeal::History)
    } else {
        STATUS.hits(&t).then_some(SelfHeal::Status)
    }
}

/// What stands after "self-heal".
fn explicit(rest: &str) -> SelfHeal {
    match rest {
        "" => return SelfHeal::Help { unknown: None },
        "status" => return SelfHeal::Status,
        "now" => return SelfHeal::Now,
        "history" => return SelfHeal::History,
        "issues" => return SelfHeal::Issues { id: None },
        _ => {}
    }
    if let Some(hit) = found!(r"^issues?\s+(\S+)$", rest).filter(|hit| ISSUE_ID.hits(hit.text(1))) {
        return SelfHeal::Issues {
            id: Some(hit.text(1).to_owned()),
        };
    }
    if let Some(hit) = found!(r"^(idle|conversation)\s+(on|off)$", rest) {
        return SelfHeal::Mode {
            mode: hit.text(1).to_owned(),
            on: hit.text(2) == "on",
        };
    }
    if hits!(r"^(?:error\s+)?(?:detection|recording)\s+(?:on|off)$", rest) {
        return SelfHeal::AlwaysOn;
    }
    if let Some(hit) = found!(r"^close(?:\s+(.+))?$", rest) {
        let mut ids: Vec<String> = Vec::new();
        for id in hit.text(1).split_whitespace() {
            if !ids.iter().any(|known| known == id) {
                ids.push(id.to_owned());
            }
        }
        if !ids.is_empty() && ids.iter().all(|id| ISSUE_ID.hits(id)) {
            return SelfHeal::Close { ids };
        }
    }
    SelfHeal::Help {
        unknown: Some(first(rest, 40).to_owned()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Model {
    Status,
    List {
        specialist: String,
    },
    Set {
        specialist: String,
        model: String,
    },
    Reset {
        specialist: String,
    },
    Help {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

/// The owner's model command, or `None`: "model trains near me" is none.
pub fn model(text: &str) -> Option<Model> {
    let t = replaced!(trim(text), r"[.!?]+$", "", "");
    let t = replaced!(&t, r"\s+", "g", " ");
    if hits!("^models?$", "i", &t) {
        return Some(Model::Status);
    }
    let hit = found!("^model (status|list|set|reset|help)(?: (.*))?$", "i", &t)?;
    let verb = hit.text(1).to_lowercase();
    // "camera backup" is one specialist.
    let rest = replaced!(trim(hit.text(2)), r"^(camera|eyes) backup\b", "i", "$1-backup");
    let mut words = rest.split(' ').filter(|word| !word.is_empty());
    let specialist = words.next().map(str::to_owned);
    let more: Vec<&str> = words.collect();
    let help = |reason: String| Some(Model::Help { reason: Some(reason) });
    // Two commands pasted on one line are not "no specialist": what was read is said.
    let one_only = || {
        help(format!(
            "\"model {verb}\" takes one specialist; I read \"{rest}\". For example: model {verb} conversation."
        ))
    };
    match (verb.as_str(), specialist) {
        ("status", None) => Some(Model::Status),
        ("status", Some(_)) => None,
        ("help", _) => Some(Model::Help { reason: None }),
        ("list" | "reset", None) => help(format!("Say which specialist: model {verb} research.")),
        ("list" | "reset", Some(_)) if !more.is_empty() => one_only(),
        ("list", Some(specialist)) => Some(Model::List { specialist }),
        ("reset", Some(specialist)) => Some(Model::Reset { specialist }),
        (_, Some(specialist)) if !more.is_empty() => Some(Model::Set {
            specialist,
            model: more.join(" "),
        }),
        _ => help("Say the specialist and the model: model set research terra.".into()),
    }
}
