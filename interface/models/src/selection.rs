//! What the owner sees and says about the models: which one each specialist
//! uses, which ones it may use, and choosing one (`core/modelSelection.ts`).
//! `choices` makes settings of what is saved here. Only the owner's own command
//! changes it; no model does.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use serde_json::{Map, Value, json};

use crate::choices::{Family, SPECIALISTS, Specialist, chosen, for_agents, plain};
use crate::providers::Providers;
use crate::route::{Category, Routes, Source};

/// Changes that are remembered.
const KEPT: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub ok: bool,
    pub changed: bool,
    pub text: String,
}

fn no(text: String) -> Told {
    Told {
        ok: false,
        changed: false,
        text,
    }
}

pub struct Selection {
    /// As the owner set them, without what was chosen here.
    settings: Settings,
    file: PathBuf,
    turn: Mutex<()>,
}

/// Where a part of a specialist's work really goes.
struct Part {
    name: &'static str,
    model: String,
    provider: String,
    built_in: bool,
}

#[derive(Default)]
struct Saved {
    all: Map<String, Value>,
    problem: Option<String>,
}

impl Saved {
    fn model(&self, specialist: &Specialist) -> Option<&str> {
        self.all.get("selections")?[specialist.id]["model"].as_str()
    }
}

/// The specialist that is meant by a word: "talking", "the backup camera".
pub fn specialist(word: &str) -> Option<&'static Specialist> {
    let id = match plain(word).as_str() {
        "conversation" | "talking" | "talk" | "chat" | "speaking" => "conversation",
        "research" | "researcher" | "investigation" => "research",
        "coding" | "code" | "development" | "developer" => "coding",
        "camera" | "eyes" | "webcam" => "camera",
        "camera backup" | "backup camera" | "eyes backup" => "camera_backup",
        _ => return None,
    };
    SPECIALISTS.iter().find(|one| one.id == id)
}

fn listed(models: &[(String, String)]) -> String {
    let all: Vec<String> = models.iter().map(|(name, id)| format!("{name} ({id})")).collect();
    if all.is_empty() { "none".into() } else { all.join(", ") }
}

/// One model, or that of each part when they are not the same.
fn described(parts: &[Part], with_provider: bool) -> String {
    let one = |part: &Part| match (with_provider, part.built_in) {
        (false, _) => part.model.clone(),
        (true, false) => format!("{} ({})", part.model, part.provider),
        (true, true) => format!("{} ({}, built-in)", part.model, part.provider),
    };
    if parts
        .windows(2)
        .all(|two| two[0].model == two[1].model && two[0].provider == two[1].provider)
    {
        return parts.first().map(one).unwrap_or_default();
    }
    let all: Vec<String> = parts
        .iter()
        .map(|part| format!("{} for {}", one(part), part.name))
        .collect();
    all.join(", ")
}

impl Selection {
    /// `settings`: as the owner set them, before `chosen` put the choices in. `data`: JARVIS's data folder.
    pub fn new(settings: Settings, data: &Path) -> Self {
        Self {
            settings,
            file: data.join("models").join("model-selection.json"),
            turn: Mutex::default(),
        }
    }

    /// With the owner's choices in them.
    pub fn chosen(&self) -> Settings {
        let data = self.file.parent().and_then(Path::parent).unwrap_or(Path::new(""));
        chosen(self.settings.clone(), data).0
    }

    fn read(&self) -> Saved {
        let problem = |why: String| Saved {
            problem: Some(format!(
                "{} could not be read ({why}); the default models are used and the file was left as it is.",
                self.file.display()
            )),
            ..Saved::default()
        };
        let text = match std::fs::read(&self.file) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Saved::default(),
            Err(e) => return problem(e.to_string()),
        };
        match serde_json::from_slice::<Value>(&text) {
            Err(e) => problem(e.to_string()),
            // The usual browser is kept in the same file, also when no model was ever chosen.
            Ok(Value::Object(all)) if all.get("selections").is_none_or(Value::is_object) => {
                match all.get("schemaVersion") {
                    None | Some(Value::Null) if all.get("selections").is_none() => Saved { all, problem: None },
                    Some(version) if *version == json!(1) => Saved { all, problem: None },
                    version => problem(format!("schema version {}", version.unwrap_or(&Value::Null))),
                }
            }
            Ok(_) => problem("it holds something else".into()),
        }
    }

    /// Its approved models.
    fn models(&self, one: &Specialist) -> Vec<(String, String)> {
        one.models(&self.settings, &mut Vec::new())
    }

    fn choice(&self, one: &Specialist, model: &str) -> Option<(String, String)> {
        let mut models = self.models(one).into_iter();
        models.find(|(name, id)| *name == plain(model) || id.eq_ignore_ascii_case(model.trim()))
    }

    /// Why it cannot be given a model now.
    fn unavailable(&self, one: &Specialist) -> Option<String> {
        match one.family {
            Family::Seeing => None,
            Family::Gemini => {
                let main = Providers::of(&self.settings).first();
                (main != "gemini").then(|| format!("its choices are Gemini models, but the main provider is {main}"))
            }
            Family::Gpt | Family::Claude => Some(format!(
                "{} models are reached through OpenRouter, whose client is added in Phase 2; until then {} keeps its \
                 current model",
                one.family.title(),
                one.title.to_lowercase()
            )),
        }
    }

    fn parts(one: &Specialist, settings: &Settings) -> Vec<Part> {
        let providers = Providers::of(settings);
        let routes = Routes {
            settings,
            providers: &providers,
        };
        // A specialist without a model of its own asks for the agents' model.
        let part = |name, category, agent: Option<&str>| {
            let route = routes.of(category, agent);
            let built_in = route.source == Source::Default;
            let is_default = route.is_default();
            Part {
                name,
                model: if agent.is_some() && built_in {
                    for_agents(settings, &providers).to_owned()
                } else {
                    route.model
                },
                provider: if is_default {
                    providers.first().to_owned()
                } else {
                    route.provider
                },
                built_in,
            }
        };
        match one.id {
            "conversation" => vec![part("", Category::Conversation, None)],
            "research" => vec![part("", Category::Planning, Some("research_agent"))],
            "coding" => vec![
                part("code repair", Category::Coding, None),
                part("coding agent", Category::Planning, Some("coding_agent")),
            ],
            _ => {
                let set = settings.text(one.settings[0]);
                vec![Part {
                    name: "",
                    model: set.unwrap_or(one.built_in()).to_owned(),
                    provider: "openrouter".into(),
                    built_in: set.is_none(),
                }]
            }
        }
    }

    fn usual(&self, one: &Specialist) -> String {
        described(&Self::parts(one, &self.settings), true)
    }

    fn current(&self, one: &Specialist) -> String {
        described(&Self::parts(one, &self.chosen()), false)
    }

    fn told(&self, one: &Specialist, saved: &Saved) -> Value {
        let models: Vec<Value> = self
            .models(one)
            .into_iter()
            .map(|(name, id)| json!({"name": name, "id": id}))
            .collect();
        let mut told = json!({
            "id": one.id, "label": one.title, "family": one.family.title(), "defaultModel": self.usual(one),
            "current": self.current(one), "choices": models,
        });
        let choice = saved.model(one).and_then(|model| self.choice(one, model));
        if let Some((name, id)) = choice {
            let of = &saved.all["selections"][one.id];
            told["selected"] = json!({"name": name, "id": id, "by": of["by"], "at": of["at"]});
        }
        if let Some(why) = self.unavailable(one) {
            told["unavailable"] = why.into();
        }
        told
    }

    /// What each specialist uses, and what is chosen elsewhere.
    pub fn status(&self) -> Value {
        let saved = self.read();
        let mut warnings = Vec::new();
        for one in &SPECIALISTS {
            one.models(&self.settings, &mut warnings);
        }
        for one in &SPECIALISTS {
            if let Some(model) = saved.model(one).filter(|model| self.choice(one, model).is_none()) {
                let title = one.title;
                warnings.push(format!(
                    "{title}: the saved model {model} is not on its list now; its default is used."
                ));
            }
        }
        let all: Vec<Value> = SPECIALISTS.iter().map(|one| self.told(one, &saved)).collect();
        json!({"ok": true, "specialists": all, "fixed": self.fixed(), "problem": saved.problem, "warnings": warnings})
    }

    /// One specialist with its approved models. `None`: there is no such one.
    pub fn list(&self, word: &str) -> Option<Value> {
        let told = self.told(specialist(word)?, &self.read());
        Some(json!({"ok": true, "choices": told["choices"], "specialist": told}))
    }

    /// The models that are not chosen here.
    fn fixed(&self) -> Value {
        let of = |label: &str, name: &str, usual: &str| {
            let model = self.settings.text(name).unwrap_or(usual);
            json!({"label": label, "model": model, "note": format!("fixed, set in .env as {name}")})
        };
        json!([
            of(
                "Decisions and goal checks (Jev)",
                "JARVIS_JEV_MODEL",
                "typesafe/jev-1.13"
            ),
            of("Gemini's backup (Qwen)", "JARVIS_FALLBACK_MODEL", "(not set)"),
        ])
    }

    /// The answer when a fixed model is meant.
    fn is_fixed(&self, word: &str) -> Option<Told> {
        if !hits!(
            "^(?:fallback|backup|qwen|decision|decisions|jev|goal checks?)$",
            "i",
            &plain(word)
        ) {
            return None;
        }
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let fixed = self.fixed();
        let all = fixed.as_array().into_iter().flatten().map(|one| {
            format!(
                "{} uses {} ({})",
                text(&one["label"]),
                text(&one["model"]),
                text(&one["note"])
            )
        });
        let all = all.collect::<Vec<_>>().join("; ");
        Some(no(format!("That model is not chosen here, sir: {all}.")))
    }

    /// Writes it down, and reads it back. Gives the name of a damaged file that was put aside.
    fn save(
        &self,
        mut saved: Saved,
        one: &Specialist,
        model: Option<&str>,
        by: &str,
    ) -> Result<Option<String>, String> {
        let now = iso(now_ms());
        let mut aside = None;
        if saved.problem.is_some() && self.file.exists() {
            let name = format!("model-selection.bad-{}.json", now.replace([':', '.'], "-"));
            std::fs::rename(&self.file, self.file.with_file_name(&name)).map_err(|e| e.to_string())?;
            aside = Some(name);
        }
        let mut change = json!({"at": now, "specialist": one.id, "by": by});
        if let Some(before) = saved.model(one) {
            change["from"] = before.into();
        }
        let mut selections = saved.all.remove("selections").unwrap_or(json!({}));
        if let Some(model) = model {
            change["to"] = model.into();
            selections[one.id] = json!({"model": model, "by": by, "at": now});
        } else if let Some(all) = selections.as_object_mut() {
            all.remove(one.id);
        }
        let mut changes = match saved.all.remove("changes") {
            Some(Value::Array(changes)) => changes,
            _ => Vec::new(),
        };
        changes.push(change);
        let old = changes.len().saturating_sub(KEPT);
        changes.drain(..old);
        saved.all.insert("schemaVersion".into(), json!(1));
        saved.all.insert("selections".into(), selections);
        saved.all.insert("changes".into(), changes.into());
        let text = serde_json::to_string_pretty(&saved.all).map_err(|e| e.to_string())?;
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        let new = self.file.with_extension("json.new");
        std::fs::write(&new, text)
            .and_then(|()| std::fs::rename(&new, &self.file))
            .map_err(|e| e.to_string())?;
        if self.read().model(one) != model {
            return Err("it could not be read back".into());
        }
        tracing::info!("{}: {} (by {by})", one.title, model.unwrap_or("its default model"));
        Ok(aside)
    }

    /// The owner chooses a model for a specialist, until they change it.
    pub fn set(&self, word: &str, model: &str, by: &str) -> Told {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(told) = self.is_fixed(word) {
            return told;
        }
        let Some(one) = specialist(word) else {
            let all: Vec<&str> = SPECIALISTS.iter().map(|one| one.id).collect();
            return no(format!(
                "There is no specialist called \"{word}\", sir. The specialists are {}.",
                all.join(", ")
            ));
        };
        let title = one.title;
        // First of all whether it may do this work at all: a GPT model for coding is refused as that.
        let Some((name, id)) = self.choice(one, model) else {
            let family = if one.family.has(model.trim()) {
                String::new()
            } else {
                let (family, work) = (one.family.title(), title.to_lowercase());
                format!(" Only {family} models can do {work} work.")
            };
            return no(format!(
                "\"{model}\" is not one of {}'s models, sir.{family} The choices are: {}. Nothing was changed.",
                title.to_lowercase(),
                listed(&self.models(one))
            ));
        };
        if let Some(why) = self.unavailable(one) {
            return no(format!("{title} cannot be given a model yet, sir: {why}."));
        }
        let saved = self.read();
        if saved
            .model(one)
            .and_then(|model| self.choice(one, model))
            .is_some_and(|(_, now)| now == id)
        {
            return Told {
                ok: true,
                ..no(format!("{title} already uses {id}, sir."))
            };
        }
        match self.save(saved, one, Some(&id), by) {
            Err(why) => no(format!(
                "The choice could not be saved ({why}), so it is not used either, sir. {title} keeps {}.",
                self.current(one)
            )),
            Ok(aside) => {
                let aside = aside.map(|name| format!(" The damaged settings file was kept as {name}."));
                Told {
                    ok: true,
                    changed: true,
                    text: format!(
                        "{title} now uses {id} ({name}) until you change it, sir.{}",
                        aside.unwrap_or_default()
                    ),
                }
            }
        }
    }

    /// Back to the model of the settings.
    pub fn reset(&self, word: &str, by: &str) -> Told {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(told) = self.is_fixed(word) {
            return told;
        }
        let Some(one) = specialist(word) else {
            return no(format!("There is no specialist called \"{}\", sir.", first(word, 60)));
        };
        let (title, usual) = (one.title, self.usual(one));
        let saved = self.read();
        if saved.model(one).is_none() {
            return Told {
                ok: true,
                ..no(format!("{title} already uses its default model, {usual}, sir."))
            };
        }
        match self.save(saved, one, None, by) {
            Err(why) => no(format!(
                "The reset could not be saved ({why}); {title} keeps {}, sir.",
                self.current(one)
            )),
            Ok(_) => Told {
                ok: true,
                changed: true,
                text: format!("{title} is back on its default model, {usual}, sir."),
            },
        }
    }
}
