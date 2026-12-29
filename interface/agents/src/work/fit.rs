//! How a project fits JARVIS (the architecture part of `behaviors/research.ts`):
//! its language, its licence, and whether it speaks to Chrome as JARVIS does.
//! It is judged as soon as somebody finds it.

use jarvis_base::hits;
use serde_json::{Map, Value, json};

use super::research::{Project, language_fit, licence_score, thousandths};
use super::{Job, said};
use crate::board::Finding;
use crate::crew::{Made, Trouble};

/// 0 to 1, and why. `deep`: what somebody found who read it.
pub(super) fn of(project: &Project, deep: Option<&Value>) -> (f64, Vec<String>) {
    let (language, note) = language_fit(project.language.as_deref());
    let text = format!("{} {}", project.description, project.topics.join(" ")).to_lowercase();
    let evidence = deep.and_then(|deep| deep["evidence"].as_array());
    let has = |rule: &str, text: &str| jarvis_base::pattern::Pattern::fixed(rule, "").hits(text);
    let speaks = has("cdp|devtools|chrome|puppeteer|playwright", &text)
        || evidence
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|one| hits!("devtools|cdp|puppeteer|playwright", one));
    let extends = text.contains("extension") || deep.is_some_and(|deep| deep["integration"] == "extension");
    let (how, points) = if speaks {
        (
            "drives Chrome through the DevTools Protocol, which JARVIS already uses (perception/browserState.ts)",
            1.0,
        )
    } else if extends {
        (
            "works as a browser extension: needs installing in the user's Chrome",
            0.6,
        )
    } else {
        ("no sign of a Chrome/CDP integration", 0.3)
    };
    let licence = project.license.as_deref();
    let notes = vec![note, how.to_owned(), format!("licence {}", licence.unwrap_or("none"))];
    let score = 0.45 * language + 0.3 * licence_score(licence) + 0.25 * points;
    (thousandths(score), notes)
}

pub(super) async fn judge(job: &Job) -> Result<Made, Trouble> {
    let input = job.input();
    let watched = input.get("watchTaskId").and_then(Value::as_str);
    let Some(mut news) = job.crew.news(&job.root) else {
        return Err(Trouble::Other("the task is gone".into()));
    };
    let mut known: Vec<Project> = Vec::new();
    let mut fits: Map<String, Value> = Map::new();
    let mut seen = 0;
    loop {
        // First whether the others are done: what they found before that is on the board.
        let is_over = job
            .board(|board| watched.is_none_or(|task| board.result(task).is_some()))
            .unwrap_or(true);
        let new: Vec<Finding> = job
            .board(|board| board.findings.iter().skip(seen).cloned().collect())
            .unwrap_or_default();
        seen += new.len();
        for one in new {
            if one.is("repository") {
                let Some(project) = Project::read(&one.data["repo"]) else {
                    continue;
                };
                if !fits.contains_key(&project.full_name) {
                    let (score, notes) = of(&project, None);
                    fits.insert(project.full_name.clone(), json!({"score": score, "notes": notes}));
                    let text = format!("{} fit with JARVIS: {}", project.full_name, notes.join("; "));
                    let finding = Finding::new(text, 0.6, "architecture-fit");
                    job.found(finding.with(json!({"repo": project.full_name, "score": score})));
                    job.progress(&format!("judged {} candidate(s)", fits.len()));
                }
                known.push(project);
            } else if one.is("deep-analysis") {
                let name = said(&one.data["repo"], "");
                let project = known.iter().rev().find(|project| project.full_name == name);
                if let Some(project) = project {
                    let (score, notes) = of(project, Some(&one.data));
                    fits.insert(name, json!({"score": score, "notes": notes}));
                }
            }
        }
        if is_over {
            break;
        }
        // Its own findings are news too; then it only looks once more.
        let wait = news.changed();
        let _ = job.crew.without_place(&job.root, &job.task, wait).await;
    }
    let n = fits.len();
    let made = if n > 0 {
        let summary = format!(
            "Judged {n} candidate(s) against JARVIS's architecture (Node/TypeScript, Windows, Chrome DevTools \
             Protocol)."
        );
        Made::new(summary, 0.65)
    } else {
        let made = Made::new("No candidates arrived to judge.", 0.2);
        made.but(vec!["no repository findings arrived".into()])
    };
    Ok(made.with(json!({ "fit": fits })))
}
