//! Repositories and projects: only in the folders the owner named, and only
//! scripts whose name says what they are for (`perception/gitProbe.ts`,
//! `tools/gitTools.ts`, `tools/devTools.ts`).

use std::collections::BTreeSet;

use jarvis_base::numbers::trim;
use jarvis_base::pattern;
use jarvis_base::pattern::Pattern;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use serde_json::{Map, Value};

use crate::files::{Files, is_system};

pattern!(ODD, r"[\u0000-\u001f\u007f;]");
pattern!(CONTROL, r"[\u0000-\u001f\u007f]");
pattern!(ODD_IN_PROJECT, r"[\u0000-\u001f;|&<>`$]");
pattern!(LISTED, r"[;\n]+");

/// `JARVIS_PROJECT_DIRS="C:\code;D:\work"`, or JARVIS's own folder. What is not a
/// whole path, a system folder or not there is left out.
pub fn roots(files: &Files<'_>, settings: &Settings) -> Vec<String> {
    let named = settings.raw("JARVIS_PROJECT_DIRS").unwrap_or("");
    let mut listed: Vec<String> = LISTED
        .split(named)
        .into_iter()
        .flatten()
        .map(trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    if listed.is_empty() {
        listed.push(files.folders.jarvis.clone());
    }
    let style = files.folders.style;
    let mut roots = Vec::new();
    for path in listed {
        let usable = style.is_absolute(&path) && !CONTROL.hits(&path) && !is_system(&path);
        let path = files.resolve(&path);
        if usable && files.disk.real(&path).is_some() && files.disk.file_size(&path).is_none() && !roots.contains(&path)
        {
            roots.push(path);
        }
    }
    roots
}

pub struct Projects<'a> {
    pub files: &'a Files<'a>,
    pub roots: &'a [String],
}

const RUNS_FOR: &str = r"^(test|build|lint|typecheck|type-check|check)(:[\w.-]+)?$";
const SERVES: &str = r"^(dev|start|serve|preview)(:[\w.-]+)?$";
pattern!(RUN_SCRIPT, RUNS_FOR, "i");
pattern!(SERVER_SCRIPT, SERVES, "i");
pattern!(SCRIPT_NAME, r"^[\w:.-]{1,60}$");
pattern!(RUNS_JARVIS, r"\bjarvis\.[cm]?[jt]s\b", "i");
pattern!(SCRIPT_WORDS, r#"[\s"'`;&|()<>]+"#);
pattern!(RULE_SIGNS, r"[.*+?^${}()|[\]\\]", "g");

/// Whether JARVIS runs a script of this name and waits for it.
pub fn is_run(name: &str) -> bool {
    RUN_SCRIPT.hits(name)
}

/// Whether JARVIS starts a script of this name as a server.
pub fn is_server(name: &str) -> bool {
    SERVER_SCRIPT.hits(name)
}

/// How many levels of scripts that run other scripts are followed.
const DEEPEST: usize = 10;

pub type Scripts = Map<String, Value>;

/// The text of a script. A value that is no text is written as JavaScript writes it.
pub fn script_text(scripts: &Scripts, name: &str) -> String {
    match scripts.get(name) {
        Some(Value::String(s)) => s.clone(),
        None | Some(Value::Null) => String::new(),
        Some(other) => other.to_string(),
    }
}

enum Way {
    /// The scripts on the way to jarvis.ts; empty when it is the script itself.
    Through(Vec<String>),
    TooDeep,
}

/// Whether a script starts JARVIS, by itself or through other scripts.
fn to_jarvis(all: &Scripts, name: &str) -> Option<Way> {
    fn walk(all: &Scripts, name: &str, through: &[String], seen: &mut BTreeSet<String>) -> Option<Way> {
        if seen.contains(name) {
            return None;
        }
        if through.len() > DEEPEST {
            return Some(Way::TooDeep);
        }
        seen.insert(name.to_owned());
        let text = script_text(all, name);
        if RUNS_JARVIS.hits(&text) {
            return Some(Way::Through(through.to_vec()));
        }
        // npm runs these around the script.
        let mut next: Vec<String> = [format!("pre{name}"), format!("post{name}")]
            .into_iter()
            .filter(|n| all.contains_key(n))
            .collect();
        for word in SCRIPT_WORDS.split(&text).into_iter().flatten() {
            let word = word.strip_prefix("npm:").unwrap_or(word);
            if word.contains('*') {
                let parts: Vec<String> = word.split('*').map(|p| RULE_SIGNS.replace(p, r"\$&")).collect();
                if let Ok(rule) = Pattern::new(&format!("^{}$", parts.join(".*")), "") {
                    next.extend(all.keys().filter(|n| rule.hits(n)).cloned());
                }
            } else if all.contains_key(word) {
                next.push(word.to_owned());
            }
        }
        next.iter().find_map(|n| {
            let mut through = through.to_vec();
            through.push(n.clone());
            walk(all, n, &through, seen)
        })
    }
    walk(all, name, &[], &mut BTreeSet::new())
}

impl Projects<'_> {
    fn first_root(&self) -> &str {
        self.roots.first().map_or("", String::as_str)
    }

    fn really_in_roots(&self, path: &str) -> bool {
        let (files, real) = (self.files, self.files.real(path));
        self.roots
            .iter()
            .any(|root| files.folders.style.is_inside(&files.real(root), &real))
    }

    fn has(&self, folder: &str, name: &str) -> bool {
        self.files
            .disk
            .real(&self.files.folders.style.join(folder, name))
            .is_some()
    }

    /// The repository `raw` names, or the first project folder.
    ///
    /// # Errors
    /// Why not.
    pub fn repo(&self, raw: Option<&str>) -> Result<String, String> {
        let refuse = |why: &str| {
            Err(format!(
                "JARVIS works only with repositories in the project folders: {why}."
            ))
        };
        let asked = raw.map(trim).filter(|r| !r.is_empty()).unwrap_or(self.first_root());
        if asked.is_empty() {
            return refuse("no path given");
        }
        if ODD.hits(asked) {
            return refuse("the path holds characters a folder name does not need");
        }
        let style = self.files.folders.style;
        let path = style.resolve(self.first_root(), asked);
        if !self.roots.iter().any(|root| style.is_inside(root, &path)) {
            return refuse("the path is outside the project folders (JARVIS_PROJECT_DIRS)");
        }
        if !self.really_in_roots(&path) {
            return Err("JARVIS works only with repositories in the project folders (JARVIS_PROJECT_DIRS).".into());
        }
        if !self.has(&path, ".git") {
            return Err(format!("{path} is not a git repository."));
        }
        Ok(path)
    }

    /// The project `raw` names: a folder with a package.json in the project folders.
    ///
    /// # Errors
    /// Why not.
    pub fn project(&self, raw: Option<&str>) -> Result<String, String> {
        let asked = raw.map(trim).filter(|r| !r.is_empty()).unwrap_or(self.first_root());
        if ODD_IN_PROJECT.hits(asked) {
            return Err("The project path holds characters a folder name does not need.".into());
        }
        let base = if self.roots.is_empty() {
            &self.files.folders.jarvis
        } else {
            self.first_root()
        };
        let path = self.files.folders.style.resolve(base, asked);
        if !self.really_in_roots(&path) {
            return Err("JARVIS runs scripts only in the project folders (JARVIS_PROJECT_DIRS).".into());
        }
        if !self.has(&path, "package.json") {
            return Err(format!("{path} has no package.json."));
        }
        Ok(path)
    }

    /// Why `script` is not run, or not started as a server.
    pub fn script_problem(&self, project: &str, scripts: &Scripts, script: &str, server: bool) -> Option<String> {
        let name = trim(script);
        if name.is_empty() {
            return Some("Say which script.".into());
        }
        if !SCRIPT_NAME.hits(name) {
            return Some(format!("\"{}\" is not a script name.", first(name, 40)));
        }
        if !scripts.contains_key(name) {
            return Some(format!("package.json has no \"{name}\" script."));
        }
        const NO_SECOND: &str = "JARVIS does not start a second copy of itself";
        if server {
            if self.files.real(project) == self.files.real(&self.files.folders.jarvis) {
                return Some(format!("{NO_SECOND}: \"{name}\" is JARVIS's own server script."));
            }
            match to_jarvis(scripts, name) {
                Some(Way::TooDeep) => {
                    return Some(format!(
                        "{NO_SECOND}, and cannot check \"{name}\": it runs other scripts more than {DEEPEST} levels deep."
                    ));
                }
                Some(Way::Through(way)) => {
                    let way: Vec<String> = way.iter().map(|v| format!("\"{v}\"")).collect();
                    let through = if way.is_empty() {
                        String::new()
                    } else {
                        format!(" through {}", way.join(", then "))
                    };
                    return Some(format!("{NO_SECOND}: \"{name}\" runs jarvis.ts{through}."));
                }
                None => {}
            }
            return (!SERVER_SCRIPT.hits(name)).then(|| {
                format!("JARVIS starts only dev, start, serve and preview scripts as servers, not \"{name}\".")
            });
        }
        (!RUN_SCRIPT.hits(name))
            .then(|| format!("JARVIS runs only test, build, lint, typecheck and check scripts, not \"{name}\"."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn way(scripts: Value, name: &str) -> Option<Option<Vec<String>>> {
        to_jarvis(scripts.as_object().unwrap(), name).map(|way| match way {
            Way::Through(way) => Some(way),
            Way::TooDeep => None,
        })
    }

    #[test]
    fn a_second_jarvis_is_found_behind_other_scripts() {
        let through = |names: &[&str]| Some(Some(names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>()));
        assert_eq!(way(json!({"dev": "tsx jarvis.ts"}), "dev"), through(&[]));
        assert_eq!(
            way(json!({"dev": "npm run boot", "boot": "node jarvis.js"}), "dev"),
            through(&["boot"])
        );
        assert_eq!(
            way(
                json!({"dev": "run-p boot:*", "boot:a": "vite", "boot:b": "tsx jarvis.ts"}),
                "dev"
            ),
            through(&["boot:b"])
        );
        assert_eq!(
            way(json!({"dev": "vite", "predev": "tsx jarvis.ts"}), "dev"),
            through(&["predev"])
        );
        assert_eq!(way(json!({"dev": "npm run dev"}), "dev"), None);
        let long: Value = (0..15)
            .map(|n| (format!("s{n}"), json!(format!("npm run s{}", n + 1))))
            .collect::<Map<_, _>>()
            .into();
        assert_eq!(way(long, "s0"), Some(None));
    }
}
