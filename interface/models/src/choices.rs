//! The model the owner chose for each specialist (`core/modelSelection.ts`),
//! from `data/models/model-selection.json`. A choice is written over the
//! setting of the same meaning, so that the routes know of only one place.
//!
//! A choice that is not on the specialist's list any more, or of another
//! family, is not used: a GPT model never becomes the coding model. Changing a
//! choice is the tool's work; here it is only read.

use std::path::Path;

use jarvis_base::hits;
use jarvis_base::replaced;
use jarvis_base::settings::Settings;
use serde_json::Value;

use crate::providers::Providers;

/// Who makes the model. That decides which specialists may use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Gemini,
    Gpt,
    Claude,
    /// Reads pictures.
    Seeing,
}

impl Family {
    pub fn title(self) -> &'static str {
        match self {
            Self::Gemini => "Gemini",
            Self::Gpt => "GPT",
            Self::Claude => "Claude",
            Self::Seeing => "picture-reading",
        }
    }

    /// A name of this family, without a ":free" or ":batch" behind it.
    pub fn has(self, id: &str) -> bool {
        match self {
            Self::Gemini => hits!("^gemini-[a-z0-9.-]+$", "i", id),
            Self::Gpt => hits!(r"^openai\/[a-z0-9.-]+$", "i", id),
            Self::Claude => hits!(r"^anthropic\/[a-z0-9.-]+$", "i", id),
            Self::Seeing => hits!(r"^(?:anthropic|openai|google)\/[a-z0-9.-]+$", "i", id),
        }
    }
}

pub struct Specialist {
    pub id: &'static str,
    pub title: &'static str,
    pub family: Family,
    /// The settings a choice stands for.
    pub settings: &'static [&'static str],
    /// The approved models: the name the owner says, and the full one.
    usual: &'static [(&'static str, &'static str)],
}

/// The camera's online models, and no others (owner, 2026-12-28).
const SEEING: &[(&str, &str)] = &[("opus", "anthropic/claude-opus-5.6"), ("sol", "openai/gpt-6.2-sol")];

pub const SPECIALISTS: [Specialist; 5] = [
    Specialist {
        id: "conversation",
        title: "Conversation",
        family: Family::Gemini,
        settings: &["JARVIS_MODEL_CONVERSATION"],
        usual: &[("flash", "gemini-3.5-flash"), ("flash lite", "gemini-3.5-flash-lite")],
    },
    Specialist {
        id: "research",
        title: "Research",
        family: Family::Gpt,
        settings: &["JARVIS_MODEL_AGENT_RESEARCH_AGENT"],
        usual: &[
            ("luna", "openai/gpt-6-luna"),
            ("terra", "openai/gpt-6.1-terra"),
            ("sol", "openai/gpt-6.2-sol"),
        ],
    },
    Specialist {
        id: "coding",
        title: "Coding",
        family: Family::Claude,
        settings: &["JARVIS_MODEL_CODING", "JARVIS_MODEL_AGENT_CODING_AGENT"],
        usual: &[
            ("haiku", "anthropic/claude-haiku-5.5"),
            ("sonnet", "anthropic/claude-sonnet-5.5"),
            ("opus", "anthropic/claude-opus-5.5"),
        ],
    },
    Specialist {
        id: "camera",
        title: "Camera",
        family: Family::Seeing,
        settings: &["JARVIS_CAMERA_MODEL"],
        usual: SEEING,
    },
    Specialist {
        id: "camera_backup",
        title: "Camera backup",
        family: Family::Seeing,
        settings: &["JARVIS_CAMERA_BACKUP_MODEL"],
        usual: SEEING,
    },
];

/// Small letters, and one space for spaces, dashes and underscores.
pub(crate) fn plain(name: &str) -> String {
    replaced!(&name.trim().to_lowercase(), r"[\s_-]+", "g", " ")
}

impl Specialist {
    /// The camera's model when none is set.
    pub(crate) fn built_in(&self) -> &'static str {
        if self.id == "camera_backup" {
            SEEING[1].1
        } else {
            self.usual[0].1
        }
    }

    /// Its approved models: the owner's own list, or the usual one. What is of
    /// another family is left out, with a word about it.
    pub fn models(&self, settings: &Settings, notes: &mut Vec<String>) -> Vec<(String, String)> {
        let Some(list) = settings.text(&format!("JARVIS_MODEL_CHOICES_{}", self.id.to_uppercase())) else {
            return self
                .usual
                .iter()
                .map(|(name, id)| ((*name).to_owned(), (*id).to_owned()))
                .collect();
        };
        let mut models = Vec::new();
        for part in list.split(',').map(str::trim).filter(|part| !part.is_empty()) {
            let (name, id) = part.split_once('=').unwrap_or((part, part));
            let id = id.trim();
            if self.family.has(id) {
                models.push((plain(name), id.to_owned()));
            } else {
                let (title, family) = (self.title, self.family.title());
                notes.push(format!(
                    "{title}: {id} was left out: only {family} models can do this work."
                ));
            }
        }
        models
    }
}

/// The settings with the owner's choices in them, and what the owner should know.
pub fn chosen(settings: Settings, data: &Path) -> (Settings, Vec<String>) {
    let file = data.join("models").join("model-selection.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return (settings, Vec::new());
    };
    let saved: Value = serde_json::from_str(&text).unwrap_or_default();
    if saved["schemaVersion"] != 1 || !saved["selections"].is_object() {
        let note = format!(
            "{} could not be read; the default models are used and the file was left as it is.",
            file.display()
        );
        // The same file holds the usual browser alone, when no model was ever chosen.
        let notes = if saved.is_object() && saved.get("selections").is_none() {
            Vec::new()
        } else {
            vec![note]
        };
        return (settings, notes);
    }
    let mut notes = Vec::new();
    let mut settings = settings;
    for specialist in &SPECIALISTS {
        let Some(model) = saved["selections"][specialist.id]["model"].as_str() else {
            continue;
        };
        let models = specialist.models(&settings, &mut notes);
        let Some((_, id)) = models
            .iter()
            .find(|(name, id)| *name == plain(model) || id.eq_ignore_ascii_case(model.trim()))
        else {
            let title = specialist.title;
            notes.push(format!(
                "{title}: the saved model {model} is not on its list now; its default is used."
            ));
            continue;
        };
        let value = match specialist.family {
            Family::Gemini | Family::Seeing => id.clone(),
            Family::Gpt | Family::Claude => format!("openrouter:{id}"),
        };
        for name in specialist.settings {
            settings = settings.with(name, &value);
        }
    }
    (settings, notes)
}

/// The camera's models in the order they are asked.
pub fn for_camera(settings: &Settings) -> Vec<String> {
    let first = settings.text("JARVIS_CAMERA_MODEL").unwrap_or(SEEING[0].1);
    let backup = settings.text("JARVIS_CAMERA_BACKUP_MODEL").unwrap_or(SEEING[1].1);
    let mut models = vec![first.to_owned()];
    if backup != first {
        models.push(backup.to_owned());
    }
    models
}

/// The model an agent asks for when the owner chose none for it.
pub fn for_agents<'s>(settings: &'s Settings, providers: &'s Providers) -> &'s str {
    settings.text("JARVIS_AGENT_MODEL").unwrap_or(&providers.fast)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_choice_counts_only_from_the_list_and_the_family() {
        let data = std::env::temp_dir().join(format!("jarvis-choices-{}", std::process::id()));
        std::fs::create_dir_all(data.join("models")).unwrap();
        let with = |saved: &Value, more: &[(&str, &str)]| {
            std::fs::write(data.join("models/model-selection.json"), saved.to_string()).unwrap();
            chosen(Settings::of(more.iter().copied()), &data)
        };
        let choose = |id: &str, model: &str| json!({ "schemaVersion": 1, "selections": { id: { "model": model, "by": "cli", "at": "" } } });

        let (settings, notes) = with(
            &choose("coding", "anthropic/claude-sonnet-5.5"),
            &[("JARVIS_MODEL_CODING", "old")],
        );
        assert_eq!(
            settings.text("JARVIS_MODEL_CODING"),
            Some("openrouter:anthropic/claude-sonnet-5.5")
        );
        assert_eq!(
            settings.text("JARVIS_MODEL_AGENT_CODING_AGENT"),
            Some("openrouter:anthropic/claude-sonnet-5.5")
        );
        assert!(notes.is_empty());

        let (settings, notes) = with(
            &choose("coding", "openai/gpt-6-luna"),
            &[("JARVIS_MODEL_CODING", "old")],
        );
        assert_eq!((settings.text("JARVIS_MODEL_CODING"), notes.len()), (Some("old"), 1));

        let own = [("JARVIS_MODEL_CHOICES_CAMERA", "Best One=google/gemini-9, bad=nobody/x")];
        let (settings, notes) = with(&choose("camera", "best-one"), &own);
        assert_eq!(for_camera(&settings), ["google/gemini-9", "openai/gpt-6.2-sol"]);
        assert_eq!(
            notes,
            ["Camera: nobody/x was left out: only picture-reading models can do this work."]
        );

        assert!(with(&json!({ "browser": { "default": "jarvis" } }), &[]).1.is_empty());
        assert_eq!(with(&json!("broken"), &[]).1.len(), 1);
        std::fs::remove_dir_all(data).unwrap();
        assert_eq!(
            for_camera(&Settings::default()),
            ["anthropic/claude-opus-5.6", "openai/gpt-6.2-sol"]
        );
    }
}
