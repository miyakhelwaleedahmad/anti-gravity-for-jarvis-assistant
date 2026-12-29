//! Finding and comparing (`behaviors/research.ts`): the parts of a question, a
//! search on GitHub and one in the web side by side, the projects in an order
//! with its reasons, and an answer from what was found and nothing else.

use std::sync::Arc;

use jarvis_base::text::first;
use jarvis_base::untrusted::{USUAL_LENGTH, untrusted};
use jarvis_base::{found, hits, replaced};
use serde_json::{Value, json};

use super::{Job, end_on_model_failure, fit, keywords, news, once, said, says_nothing};
use crate::board::{Finding, Settled, Source, held};
use crate::crew::{Done, Helper, Made, State, Trouble, Wanted};
use crate::roles::{DEEP, DISCOVERY, FACT_CHECK, FIT, GITHUB, RANKING, WEB};
use crate::split::{Part, Way};

/// A project on GitHub.
#[derive(Clone, Debug, Default)]
pub(super) struct Project {
    pub full_name: String,
    url: String,
    pub description: String,
    stars: u64,
    pub language: Option<String>,
    pub license: Option<String>,
    pub topics: Vec<String>,
    pushed_at: Option<String>,
    is_archived: bool,
}

impl Project {
    pub(super) fn read(of: &Value) -> Option<Self> {
        let text = |name: &str| of[name].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
        let topics = of["topics"].as_array().into_iter().flatten();
        Some(Self {
            full_name: text("fullName")?,
            url: text("url").unwrap_or_default(),
            description: text("description").unwrap_or_default(),
            stars: of["stars"].as_u64().unwrap_or(0),
            language: text("language"),
            license: text("license"),
            topics: topics.map(|topic| said(topic, "")).collect(),
            pushed_at: text("pushedAt"),
            is_archived: of["archived"] == true,
        })
    }

    fn told(&self) -> Value {
        json!({
            "fullName": self.full_name, "url": self.url, "description": self.description, "stars": self.stars,
            "language": self.language, "license": self.license, "topics": self.topics, "pushedAt": self.pushed_at,
            "archived": self.is_archived,
        })
    }

    fn text(&self) -> String {
        format!("{} {} {}", self.full_name, self.description, self.topics.join(" "))
    }

    /// 0 to 1: how many know it. 100,000 stars are all.
    #[allow(clippy::cast_precision_loss)]
    fn known(&self) -> f64 {
        ((self.stars as f64 + 1.0).log10() / 5.0).min(1.0)
    }
}

/// A project with its place among the others.
#[derive(Clone, Debug)]
struct Ranked {
    project: Project,
    score: f64,
    reasons: Vec<String>,
    is_read: bool,
    integration: String,
}

impl Ranked {
    fn told(&self) -> Value {
        let mut told = self.project.told();
        told["score"] = self.score.into();
        told["reasons"] = json!(self.reasons);
        told["deepAnalysed"] = self.is_read.into();
        if self.is_read {
            told["integration"] = self.integration.clone().into();
        }
        told
    }

    fn read(of: &Value) -> Option<Self> {
        let reasons = of["reasons"].as_array().into_iter().flatten();
        Some(Self {
            project: Project::read(of)?,
            score: of["score"].as_f64().unwrap_or(0.0),
            reasons: reasons.map(|reason| said(reason, "")).collect(),
            is_read: of["deepAnalysed"] == true,
            integration: said(&of["integration"], ""),
        })
    }
}

pub(super) fn thousandths(n: f64) -> f64 {
    (n * 1_000.0).round() / 1_000.0
}

/// Whoever may use it freely: 1. Without a licence nobody may.
pub(super) fn licence_score(licence: Option<&str>) -> f64 {
    let licence = licence.unwrap_or_default().to_uppercase();
    match licence.as_str() {
        "" | "NULL" | "NOASSERTION" | "OTHER" => 0.2,
        l if hits!("MIT|APACHE|BSD|ISC|MPL|UNLICENSE|0BSD|ZLIB", l) => 1.0,
        l if l.contains("LGPL") => 0.6,
        l if l.contains("GPL") => 0.4,
        _ => 0.5,
    }
}

pub(super) fn language_fit(language: Option<&str>) -> (f64, String) {
    let shown = language.unwrap_or_default();
    match shown.to_lowercase().as_str() {
        "typescript" | "javascript" => (1.0, "same runtime as JARVIS (Node/TypeScript)".into()),
        "python" => (0.6, "Python: usable through a separate process or port".into()),
        "go" | "rust" => (0.5, format!("{shown}: ideas portable, code needs a separate binary")),
        "" => (0.4, "language unknown".into()),
        _ => (0.4, format!("{shown}: would need porting")),
    }
}

/// How many of the words are in the text, 0 to 1.
#[allow(clippy::cast_precision_loss)]
fn relevance(text: &str, terms: &[String]) -> f64 {
    if terms.is_empty() {
        return 0.0;
    }
    let text = text.to_lowercase();
    terms.iter().filter(|term| text.contains(term.as_str())).count() as f64 / terms.len() as f64
}

/// Without "research" and "do some research on": the question itself.
fn bare_question(text: &str) -> String {
    let rest = replaced!(
        text,
        r"^\s*(?:please\s+)?(?:research(?:\s+(?:on|about|into))?|do\s+(?:some\s+)?research\s+(?:on|about|into))\s+",
        "i",
        ""
    );
    if rest.trim().is_empty() {
        text.to_owned()
    } else {
        rest.trim().to_owned()
    }
}

fn question(job: &Job) -> String {
    let input = job.input();
    let given = input.get("question").and_then(Value::as_str);
    bare_question(&given.map_or_else(|| job.request(), str::to_owned))
}

fn terms(job: &Job) -> Vec<String> {
    let given = job.input();
    match given.get("terms").and_then(Value::as_array) {
        Some(terms) => terms.iter().map(|term| said(term, "")).collect(),
        None => keywords(&question(job), 5),
    }
}

/// Waits for helpers. One that failed is tried once more, unless that cannot help.
async fn wait_with_retry(job: &Job, helpers: &[Helper]) -> (Vec<Arc<Done>>, Vec<String>) {
    let mut all = job.wait(helpers).await;
    let mut notes = Vec::new();
    for (done, helper) in all.iter_mut().zip(helpers) {
        let final_ones = [
            "DEPENDENCY_FAILED",
            "BUDGET_EXCEEDED",
            "MODEL_UNAVAILABLE",
            "MODEL_IDENTITY_UNCONFIRMED",
        ];
        if done.status != State::Failed || final_ones.contains(&done.code()) {
            continue;
        }
        let why = done.why().to_owned();
        match job.again(helper) {
            Ok(again) => {
                *done = job.wait(&[again]).await.remove(0);
                notes.push(format!(
                    "{} failed once ({why}) and was retried: {}.",
                    helper.name,
                    done.status.low()
                ));
            }
            Err(refused) => notes.push(format!("{} failed ({why}); no retry: {refused}", helper.name)),
        }
    }
    (all, notes)
}

// ── Projects on GitHub ───────────────────────────────────────────────────────

/// The best six for these words, and what went wrong.
async fn discover(job: &Job, queries: &[String], terms: &[String]) -> Result<(Vec<Project>, Vec<String>), Trouble> {
    let (mut all, mut errors): (Vec<Project>, Vec<String>) = (Vec::new(), Vec::new());
    for query in queries {
        job.progress(&format!("searching GitHub: {query}"));
        let args = json!({"query": query, "sort": "stars", "limit": 6});
        let data = match job.data("github_search", args).await? {
            Ok(data) => data,
            Err(why) => {
                errors.push(format!("GitHub search \"{query}\" failed: {why}"));
                continue;
            }
        };
        for project in data["items"].as_array().into_iter().flatten().filter_map(Project::read) {
            if all.iter().any(|known| known.full_name == project.full_name) {
                continue;
            }
            let mut source = Source::new(&project.url, &project.full_name, "github", 0.9);
            source.metadata.insert("stars".into(), project.stars.into());
            let source = job.source(source);
            let or = |text: &str, otherwise: &str| {
                if text.is_empty() {
                    otherwise.to_owned()
                } else {
                    text.to_owned()
                }
            };
            let text = format!(
                "{}: {} ({} stars, {}, {})",
                project.full_name,
                or(&project.description, "no description"),
                project.stars,
                project.license.as_deref().unwrap_or("no licence"),
                project.language.as_deref().unwrap_or("language unknown")
            );
            let finding = Finding::new(text, 0.8, "repository").from(&source.id);
            job.found(finding.with(json!({ "repo": project.told() })));
            let licence = project.license.as_deref().unwrap_or("none");
            job.claims(&project.full_name, "license", licence, &source, 0.9);
            all.push(project);
        }
    }
    all.retain(|project| !project.is_archived);
    let score = |project: &Project| 0.6 * relevance(&project.text(), terms) + 0.4 * project.known();
    all.sort_by(|a, b| score(b).total_cmp(&score(a)));
    all.truncate(6);
    Ok((all, errors))
}

fn rank(job: &Job, project: Project, terms: &[String]) -> Ranked {
    let relevant = relevance(&project.text(), terms);
    let months = project
        .pushed_at
        .as_deref()
        .and_then(|at| at.parse::<jiff::Timestamp>().ok())
        .map(|at| {
            #[allow(clippy::cast_precision_loss)]
            let ms = ((job.crew.now)() - at.as_millisecond()) as f64;
            ms / (30.0 * 24.0 * 3_600_000.0)
        });
    let fresh = match months {
        Some(months) if months <= 12.0 => 1.0,
        Some(months) if months <= 24.0 => 0.6,
        Some(_) => 0.3,
        None => 0.4,
    };
    let licence = licence_score(project.license.as_deref());
    let (language, note) = language_fit(project.language.as_deref());
    let free = if licence >= 1.0 {
        " (permissive)"
    } else if licence <= 0.2 {
        " (none found: cannot be reused safely)"
    } else {
        ""
    };
    let reasons = vec![
        format!("matches {}% of the request's terms", (relevant * 100.0).round()),
        format!("{} stars", project.stars),
        months.map_or("last push unknown".into(), |months| {
            format!("last push {} month(s) ago", months.round())
        }),
        format!("licence {}{free}", project.license.as_deref().unwrap_or("none")),
        note,
    ];
    let score = 0.35 * relevant + 0.2 * project.known() + 0.15 * fresh + 0.15 * licence + 0.15 * language;
    Ranked {
        score: thousandths(score),
        project,
        reasons,
        is_read: false,
        integration: String::new(),
    }
}

fn by_score(all: &mut [Ranked]) {
    all.sort_by(|a, b| b.score.total_cmp(&a.score));
}

pub(super) async fn discovery(job: &Job) -> Result<Made, Trouble> {
    let terms = terms(job);
    let input = job.input();
    let queries: Vec<String> = match input.get("queries").and_then(Value::as_array) {
        Some(queries) => queries.iter().map(|query| said(query, "")).collect(),
        None => vec![terms.join(" ")],
    };
    let (found, errors) = discover(job, &queries, &terms).await?;
    if found.is_empty() && !errors.is_empty() {
        return Err(Trouble::Other(errors.join("; ")));
    }
    let names: Vec<&str> = found.iter().map(|project| project.full_name.as_str()).collect();
    let made = if found.is_empty() {
        Made::new("GitHub returned no matching repositories.", 0.3)
    } else {
        let summary = format!("Found {} candidate repositories: {}.", names.len(), names.join(", "));
        Made::new(summary, 0.8)
    };
    let told: Vec<Value> = found.iter().map(Project::told).collect();
    Ok(made.but(errors).with(json!({"candidates": told, "queries": queries})))
}

/// The projects in an order. The first one is read closely, which this helper
/// cannot do itself.
pub(super) async fn ranking(job: &Job, before: &[Arc<Done>]) -> Result<Made, Trouble> {
    let terms = terms(job);
    let mut all: Vec<Project> = Vec::new();
    let given = before
        .iter()
        .filter_map(|done| done.data.get("candidates"))
        .filter_map(Value::as_array);
    for project in given.flatten().filter_map(Project::read) {
        if !all.iter().any(|known| known.full_name == project.full_name) {
            all.push(project);
        }
    }
    if all.is_empty() {
        let made = Made::new("There were no repositories to analyse.", 0.2);
        let made = made.but(vec!["discovery found no repositories".into()]);
        return Ok(made.with(json!({"ranked": []})));
    }
    job.progress(&format!("ranking {} repositories", all.len()));
    let mut ranked: Vec<Ranked> = all.into_iter().map(|project| rank(job, project, &terms)).collect();
    by_score(&mut ranked);
    let mut limitations = Vec::new();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let to_read = job
        .crew
        .settings
        .raw("JARVIS_AGENT_DEEP_ANALYSES")
        .map_or(1, |set| jarvis_base::numbers::number(set).clamp(0.0, 3.0) as usize);
    let first: Vec<Project> = ranked.iter().take(to_read).map(|one| one.project.clone()).collect();
    if !first.is_empty() {
        let parts: Vec<Part> = first
            .iter()
            .map(|project| Part {
                description: format!("Read and judge {}", project.full_name),
                role: DEEP.into(),
                estimated_units: 3,
                capabilities: vec!["repo_reading".into()],
                ..Part::default()
            })
            .collect();
        let mut helpers = Vec::new();
        for step in job.decide(&parts).plan {
            let name = &first[step.index].full_name;
            if step.action != Way::Spawn {
                limitations.push(format!("{name} was not read in depth: {}", step.reason));
                continue;
            }
            let score = ranked[step.index].score;
            let why = format!("{name} ranks highest ({score}); its README and files decide the recommendation");
            let short = name.rsplit('/').next().unwrap_or(name);
            let wanted = Wanted::new(DEEP, format!("Read and judge {name}"), why)
                .named(format!("Project {short} Deep Analysis Worker"))
                .given(json!({"repo": name, "terms": terms}));
            match job.help(wanted) {
                Ok(helper) => helpers.push(helper),
                Err(refused) => {
                    let why = refused.reasons.join("; ");
                    limitations.push(format!("{name} was not read in depth: {why}"));
                }
            }
        }
        let (done, notes) = wait_with_retry(job, &helpers).await;
        end_on_model_failure(job, &helpers, &done)?;
        limitations.extend(notes);
        for done in done {
            let name = said(done.data.get("repo").unwrap_or(&Value::Null), "");
            let Some(one) = ranked.iter_mut().find(|one| one.project.full_name == name) else {
                continue;
            };
            let evidence = done.data.get("evidence").and_then(Value::as_array).map_or(0, Vec::len);
            one.is_read = true;
            one.integration = said(&done.data["integration"], "");
            #[allow(clippy::cast_precision_loss)]
            let more = (evidence as f64 * 0.03).min(0.15) + if one.integration == "library" { 0.05 } else { 0.0 };
            one.score = thousandths(held(one.score + more));
            one.reasons.push(format!("deep analysis: {}", done.summary));
        }
        by_score(&mut ranked);
    }
    let leading: Vec<String> = ranked
        .iter()
        .take(3)
        .map(|one| format!("{} ({})", one.project.full_name, one.score))
        .collect();
    let summary = format!("Ranked {} repositories. Leading: {}.", ranked.len(), leading.join(", "));
    let sure = if ranked.iter().any(|one| one.is_read) {
        0.75
    } else {
        0.6
    };
    let told: Vec<Value> = ranked.iter().map(Ranked::told).collect();
    Ok(Made::new(summary, sure)
        .but(once(limitations))
        .with(json!({ "ranked": told })))
}

const BROWSER_WORDS: [&str; 13] = [
    "chrome devtools",
    "devtools protocol",
    "cdp",
    "puppeteer",
    "playwright",
    "selenium",
    "webdriver",
    "browser",
    "tab",
    "dom",
    "accessibility",
    "extension",
    "screenshot",
];

/// Reads one project closely: its words, its files, its licence.
pub(super) async fn deep(job: &Job) -> Result<Made, Trouble> {
    let repo = said(job.input().get("repo").unwrap_or(&Value::Null), "");
    let terms = terms(job);
    job.progress(&format!("reading {repo}"));
    let data = match job.data("github_repo", json!({ "repo": repo })).await? {
        Ok(data) => data,
        Err(why) => return Err(Trouble::Other(format!("could not read {repo}: {why}"))),
    };
    let url = said(&data["url"], &format!("https://github.com/{repo}"));
    let source = job.source(Source::new(&url, &format!("{repo} (GitHub API)"), "github-api", 0.95));
    let readme = said(&data["readme"], "");
    let files: Vec<String> = data["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| said(f, ""))
        .collect();
    let text = format!("{readme} {}", said(&data["description"], "")).to_lowercase();
    let evidence: Vec<String> = BROWSER_WORDS
        .iter()
        .filter(|word| text.contains(*word))
        .map(|word| format!("README mentions \"{word}\""))
        .collect();
    let has = |names: &[&str]| files.iter().any(|file| names.contains(&file.as_str()));
    let kinds: Vec<&str> = [
        (&["package.json"][..], "Node package"),
        (&["manifest.json"], "browser extension"),
        (&["pyproject.toml", "setup.py", "requirements.txt"], "Python package"),
        (&["Cargo.toml"], "Rust crate"),
        (&["go.mod"], "Go module"),
    ]
    .into_iter()
    .filter(|(names, _)| has(names))
    .map(|(_, kind)| kind)
    .collect();
    let licence = said(&data["license"], "none");
    job.claims(&repo, "license", &licence, &source, 0.95);

    let system = "You judge whether an open-source project could give a Node.js/TypeScript desktop assistant (JARVIS, \
                  Windows) awareness of the user's web browser. Base the judgement only on the README and file list. \
                  JSON: {\"summary\":\"two sentences\",\"integration\":\"library|extension|service|other\",\"risks\":\
                  [\"...\"]}";
    let user = format!(
        "Repository {repo}. Request terms: {}. Top-level files: {}.\n{}",
        terms.join(", "),
        files.join(", "),
        untrusted("github-readme", &readme, USUAL_LENGTH)
    );
    let take = |data: &Value| {
        let summary = data["summary"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())?;
        let risks = data["risks"].as_array().into_iter().flatten().take(5);
        Some((
            summary.to_owned(),
            said(&data["integration"], "other"),
            risks.map(|risk| said(risk, "")).collect::<Vec<String>>(),
        ))
    };
    let rules = || {
        let kind = if kinds.is_empty() {
            "project of unknown type".into()
        } else {
            kinds.join(" / ")
        };
        let shows = if evidence.is_empty() {
            "the README does not mention browser control".into()
        } else {
            evidence.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
        };
        let integration = if kinds.contains(&"browser extension") {
            "extension"
        } else if kinds.contains(&"Node package") {
            "library"
        } else if kinds.is_empty() {
            "other"
        } else {
            "service"
        };
        let mut risks = Vec::new();
        if readme.is_empty() {
            risks.push("no README found".to_owned());
        }
        if data["license"].as_str().unwrap_or_default().is_empty() {
            risks.push("no licence".to_owned());
        }
        (format!("{repo} is a {kind}; {shows}."), integration.to_owned(), risks)
    };
    let ((summary, integration, risks), note) = job.ask_for(system, user, 900, take, rules).await?;
    let sure = if note.is_none() { 0.75 } else { 0.6 };
    let told = json!({
        "repo": repo, "integration": integration, "evidence": evidence, "kinds": kinds, "risks": risks,
    });
    let finding = Finding::new(format!("{repo}: {summary}"), sure, "deep-analysis").from(&source.id);
    job.found(finding.with(told.clone()));
    let mut limitations: Vec<String> = note.into_iter().collect();
    if data["readmeTruncated"] == true {
        limitations.push(format!("{repo}: only the start of the README was read"));
    }
    let made = Made::new(summary, sure).but(once(limitations)).with(told);
    Ok(made.with(json!({"license": data["license"], "language": data["language"]})))
}

pub(super) async fn fact_check(job: &Job) -> Result<Made, Trouble> {
    let id = said(job.input().get("conflictId").unwrap_or(&Value::Null), "");
    let Some(conflict) = job.board(|board| board.conflict(&id).cloned()).flatten() else {
        return Ok(Made::new("No such conflict.", 0.2));
    };
    let (subject, attribute) = (&conflict.subject, &conflict.attribute);
    let settled = || {
        let now = job.board(|board| board.conflict(&id).cloned()).flatten();
        let value = now
            .as_ref()
            .and_then(|one| one.resolution.as_ref())
            .map(|one| one.value.clone());
        (now.map(|one| one.status), value)
    };
    let field = attribute.to_lowercase();
    if hits!(r"^[\w.-]+/[\w.-]+$", subject) && ["license", "language", "stars"].contains(&field.as_str()) {
        job.progress(&format!("checking {attribute} of {subject} at the source"));
        let args = json!({"repo": subject, "readme": false});
        return Ok(match job.data("github_repo", args).await? {
            Ok(data) => {
                let title = format!("{subject} (GitHub API, verification)");
                let source = job.source(Source::new(&said(&data["url"], ""), &title, "github-api", 0.98));
                job.claims(subject, attribute, &said(&data[&field], "none"), &source, 0.98);
                job.settle(&id, 0.1, false);
                let (status, value) = settled();
                let value = value.unwrap_or("unresolved".into());
                let sure = if status == Some(Settled::Resolved) { 0.9 } else { 0.4 };
                Made::new(format!("Checked {attribute} of {subject}: {value}."), sure)
            }
            Err(why) => Made::new(format!("Could not check {subject}: {why}"), 0.2).but(vec![why]),
        });
    }
    job.settle(&id, 0.2, false);
    let status = match settled().0 {
        Some(Settled::Resolved) => "resolved",
        Some(Settled::Open) => "open",
        _ => "unresolved",
    };
    let summary = format!("Compared the sources for {subject} {attribute}: {status}.");
    Ok(Made::new(summary, 0.4))
}

pub(super) async fn github(job: &Job) -> Result<Made, Trouble> {
    let question = question(job);
    let terms = keywords(&question, 5);
    let system = "Write GitHub repository search queries for the request (GitHub search syntax allowed, e.g. \
                  \"language:typescript\"). JSON: {\"queries\":[\"...\",\"...\"]} with 2 or 3 queries.";
    let take = |data: &Value| {
        let queries = data["queries"].as_array().filter(|all| !all.is_empty())?;
        let queries = queries
            .iter()
            .map(|one| said(one, ""))
            .filter(|one| !one.trim().is_empty());
        Some(queries.take(3).collect::<Vec<String>>())
    };
    let words = terms.join(" ");
    let rules = || {
        let few: Vec<String> = terms.iter().take(3).cloned().collect();
        once([words.clone(), format!("{} agent", few.join(" "))])
    };
    let (queries, note) = job.ask_for(system, question, 300, take, rules).await?;
    let mut limitations: Vec<String> = note
        .map(|note| format!("Search queries: {note}."))
        .into_iter()
        .collect();
    let (search, order) = (
        format!("Search GitHub for {words} repositories"),
        format!("Rank the discovered {words} repositories"),
    );
    let decision = job.decide(&[
        Part {
            description: search.clone(),
            role: DISCOVERY.into(),
            estimated_units: queries.len() * 2,
            capabilities: vec!["github_search".into()],
            ..Part::default()
        },
        Part {
            description: order.clone(),
            role: RANKING.into(),
            depends_on: vec![0],
            estimated_units: 4,
            capabilities: vec!["code_analysis".into()],
        },
    ]);
    let ranked: Vec<Ranked> = if decision.plan.iter().all(|step| step.action == Way::Spawn) {
        let made = |refused: crate::crew::Refused| Trouble::Other(refused.to_string());
        let why = "finding candidates is independent work with its own tool (github_search)";
        let input = json!({"queries": queries, "terms": terms});
        let discovery = job
            .help(Wanted::new(DISCOVERY, search, why).given(input))
            .map_err(made)?;
        let why = "ranking needs the discovered repositories, so it waits for the discovery worker";
        let wanted = Wanted {
            dependencies: vec![discovery.task.clone()],
            ..Wanted::new(RANKING, order, why).given(json!({ "terms": terms }))
        };
        let helpers = [discovery, job.help(wanted).map_err(made)?];
        let (done, notes) = wait_with_retry(job, &helpers).await;
        end_on_model_failure(job, &helpers, &done)?;
        limitations.extend(notes);
        let (found, ordered) = (&done[0], &done[1]);
        if !found.is_good() {
            limitations.push(format!("Discovery {}: {}", found.status.low(), found.why()));
        }
        limitations.extend(ordered.limitations.iter().chain(&found.limitations).cloned());
        let ranked = ordered.data.get("ranked").and_then(Value::as_array);
        ranked.into_iter().flatten().filter_map(Ranked::read).collect()
    } else {
        // Little to do, or no room for helpers: the same work, here.
        limitations.push(format!("Did the GitHub research itself: {}.", decision.reasons[0]));
        let (found, errors) = discover(job, &queries, &terms).await?;
        limitations.extend(errors);
        let mut ranked: Vec<Ranked> = found.into_iter().map(|project| rank(job, project, &terms)).collect();
        by_score(&mut ranked);
        ranked
    };
    let names: Vec<&str> = ranked
        .iter()
        .take(3)
        .map(|one| one.project.full_name.as_str())
        .collect();
    let made = if ranked.is_empty() {
        Made::new("No GitHub candidates were found.", 0.2)
    } else {
        let sure = if ranked.iter().any(|one| one.is_read) {
            0.75
        } else {
            0.6
        };
        Made::new(format!("Top GitHub candidates: {}.", names.join(", ")), sure)
    };
    let told: Vec<Value> = ranked.iter().map(Ranked::told).collect();
    Ok(made
        .but(once(limitations))
        .with(json!({"ranked": told, "queries": queries})))
}

// ── The web ──────────────────────────────────────────────────────────────────

pub(super) async fn web(job: &Job) -> Result<Made, Trouble> {
    let question = question(job);
    let words = keywords(&question, 5).join(" ");
    let one = if is_about_code(&question) {
        format!("{words} open source")
    } else {
        words.clone()
    };
    let mut limitations = Vec::new();
    let mut n = 0;
    for query in once([one, format!("{words} comparison")]) {
        job.progress(&format!("searching the web: {query}"));
        let outcome = job.call("web_search", json!({ "query": query })).await?;
        if !outcome.success || says_nothing(&outcome.output) {
            let code = outcome.code();
            let why = if code.is_empty() { &outcome.output } else { code };
            limitations.push(format!(
                "Web search \"{query}\" gave nothing usable: {}",
                first(why, 160)
            ));
            continue;
        }
        let blocks = jarvis_base::pattern::Pattern::fixed(r"\n\n+", "").split(&outcome.output);
        for block in blocks.into_iter().flatten() {
            let lines: Vec<&str> = block
                .split('\n')
                .map(str::trim)
                .filter(|line| !line.is_empty() && !hits!("^web results:?$", "i", line))
                .collect();
            let Some(at) = lines.iter().position(|line| hits!("^https?://", line)) else {
                continue;
            };
            let url = lines[at];
            let title = if at > 0 { lines[at - 1] } else { url };
            let title = replaced!(title, r"^\d+\.\s*", "", "");
            let text = lines[at + 1..].join(" ");
            let quality = if hits!(r"github\.com|docs\.|developer\.", url) {
                0.7
            } else {
                0.5
            };
            let source = job.source(Source::new(url, &title, "web", quality));
            n += 1;
            if !text.is_empty() {
                let said = format!("{title}: {text}");
                job.found(Finding::new(first(&said, 400), 0.5, "web").from(&source.id));
            }
            if let Some(hit) = found!(r"github\.com/([\w.-]+/[\w.-]+)", url) {
                let repo = hit.text(1);
                let said = format!("The web points to {repo} for {words}");
                let finding = Finding::new(said, 0.5, "repository-mention").from(&source.id);
                job.found(finding.with(json!({ "fullName": repo })));
            }
        }
    }
    let made = if n > 0 {
        Made::new(format!("Read {n} web result(s) about {words}."), 0.5)
    } else {
        let why = "No web sources were available, so the answer rests on GitHub data.";
        limitations.push(why.into());
        Made::new("Web search was not available.", 0.1)
    };
    Ok(made.but(once(limitations)).with(json!({ "sources": n })))
}

// ── The whole question ───────────────────────────────────────────────────────

/// About software projects, where GitHub helps. Whole words only: "weather
/// report" is no repository, and a "package" for a holiday is no software.
fn is_about_code(question: &str) -> bool {
    let q = question.to_lowercase();
    hits!(
        r"\b(?:github|gitlab|repos?|repositor(?:y|ies)|open[- ]source|sdks?|npm|pypi|apis?|source code|librar(?:y|ies)|frameworks?)\b",
        &q
    ) || (hits!(r"\b(?:tools?|toolkits?|packages?|projects?|plugins?)\b", &q)
        && hits!(
            r"\b(?:code|coding|programming|programmers?|developers?|software|python|javascript|typescript|node\.?js|rust|golang|java|react|cli|command[- ]line|git|docker|linux|devtools|machine learning|deep learning|computer vision|face recognition|speech recognition|text[- ]to[- ]speech|speech[- ]to[- ]text|tts|stt|llms?|jarvis)\b|(?:^|[\s(])(?:c\+\+|c#)(?=$|[\s,.?!)])",
            &q
        ))
}

/// It asks how something fits JARVIS.
fn asks_for_fit(question: &str) -> bool {
    is_about_code(question)
        && hits!(
            r"\bjarvis\b|\bintegrat|\bfits?\b|\barchitecture\b|for giving|for adding|use in|my assistant",
            &question.to_lowercase()
        )
}

/// A part of the question, for one kind of helper.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    role: &'static str,
    task: String,
}

fn known_role(name: &str) -> Option<&'static str> {
    [GITHUB, WEB, FIT].into_iter().find(|role| *role == name)
}

fn in_web(question: &str) -> Piece {
    let words = super::searched(question, 5);
    Piece {
        role: WEB,
        task: format!("Search the web for articles and comparisons: {words}"),
    }
}

fn by_rules(question: &str) -> Vec<Piece> {
    let words = super::searched(question, 5);
    let mut all = Vec::new();
    if is_about_code(question) {
        all.push(Piece {
            role: GITHUB,
            task: format!("Find and rank GitHub projects: {words}"),
        });
    }
    all.push(in_web(question));
    if asks_for_fit(question) {
        all.push(Piece {
            role: FIT,
            task: format!("Judge each candidate's fit with JARVIS: {words}"),
        });
    }
    all
}

/// Whoever planned it: GitHub only for software, and the fit only when it is asked for.
fn allowed(question: &str, mut pieces: Vec<Piece>) -> Vec<Piece> {
    pieces.retain(|piece| match piece.role {
        GITHUB => is_about_code(question),
        FIT => asks_for_fit(question),
        _ => true,
    });
    if pieces.is_empty() {
        pieces.push(in_web(question));
    }
    // The fit is judged while the projects come in, so it is made after them.
    pieces.sort_by_key(|piece| piece.role == FIT);
    pieces
}

/// What one part came to, whoever did it.
struct Came {
    role: &'static str,
    is_good: bool,
    status: State,
    summary: String,
    sure: f64,
    limitations: Vec<String>,
    data: Value,
}

impl Came {
    fn of(done: &Done) -> Self {
        Self {
            role: done.role,
            is_good: done.is_good(),
            status: done.status,
            summary: done.summary.clone(),
            sure: done.confidence,
            limitations: done.limitations.clone(),
            data: Value::Object(done.data.clone()),
        }
    }
}

const PLAN: &str = "You are the Research Agent of JARVIS, a voice assistant written in Node.js/TypeScript for Windows \
                    with a Chrome DevTools Protocol browser layer. Split the research request into parts for these \
                    sub-agents, using only the ones it needs: github_research_agent (finds and ranks GitHub projects), \
                    web_research_agent (articles, documentation, comparisons), architecture_research_agent (judges how \
                    each candidate fits JARVIS). JSON: {\"parts\":[{\"role\":\"github_research_agent\",\"task\":\"one \
                    short sentence\"}]}";

#[allow(clippy::too_many_lines, reason = "one step after the other")]
pub(super) async fn specialist(job: &Job) -> Result<Made, Trouble> {
    let question = bare_question(&job.description());
    if news::is_news(&question) {
        return news::answer(job, &question).await;
    }
    let take = |data: &Value| {
        let mut all: Vec<Piece> = Vec::new();
        for part in data["parts"].as_array()? {
            let task = said(&part["task"], "").trim().to_owned();
            let role = known_role(part["role"].as_str().unwrap_or_default());
            if let Some(role) = role.filter(|role| !task.is_empty() && all.iter().all(|one| one.role != *role)) {
                let task = first(&task, 200).to_owned();
                all.push(Piece { role, task });
            }
        }
        (!all.is_empty()).then_some(all)
    };
    let (planned, note) = job
        .ask_for(PLAN, question.clone(), 400, take, || by_rules(&question))
        .await?;
    let by_model = note.is_none();
    let mut limitations: Vec<String> = note.map(|note| format!("Planning: {note}.")).into_iter().collect();
    let pieces = allowed(&question, planned);
    let list: Vec<Part> = pieces
        .iter()
        .map(|piece| Part {
            description: piece.task.clone(),
            role: piece.role.into(),
            estimated_units: if piece.role == FIT { 2 } else { 4 },
            capabilities: vec![
                match piece.role {
                    GITHUB => "github_research",
                    WEB => "web_research",
                    _ => "architecture_review",
                }
                .into(),
            ],
            ..Part::default()
        })
        .collect();

    // Who does what.
    let (mut helpers, mut own, mut existing) = (Vec::<Helper>::new(), Vec::new(), Vec::new());
    for step in job.decide(&list).plan {
        let piece = &pieces[step.index];
        match step.action {
            Way::Itself => own.push(piece),
            Way::Reuse | Way::Subscribe => existing.extend(step.existing_task_id),
            Way::AskParent => limitations.push(format!("{} not used: {}", piece.role, step.reason)),
            Way::Spawn => {
                let github = helpers.iter().find(|helper| helper.role == GITHUB);
                let mut input = json!({ "question": question });
                let (name, why) = match piece.role {
                    GITHUB => ("GitHub Research Agent", "GitHub projects are the core of the request"),
                    WEB => (
                        "Web Research Agent",
                        "articles and docs add evidence GitHub metadata lacks",
                    ),
                    _ => {
                        // Without one who searches there is nobody to follow; then it is calculated below.
                        let Some(github) = github else { continue };
                        input["watchTaskId"] = github.task.clone().into();
                        (
                            "Architecture Research Agent",
                            "each candidate must fit JARVIS (Node/TypeScript, Windows, CDP); judged live as \
                             candidates are found",
                        )
                    }
                };
                let wanted = Wanted::new(piece.role, piece.task.clone(), why)
                    .named(name)
                    .given(input);
                match job.help(wanted) {
                    Ok(helper) => helpers.push(helper),
                    Err(refused) => {
                        limitations.push(format!(
                            "{} not created ({}); done here instead",
                            piece.role,
                            refused.reasons.join("; ")
                        ));
                        own.push(piece);
                    }
                }
            }
        }
    }

    // Its own parts, done as a helper would.
    let mut here: Vec<Came> = Vec::new();
    for piece in own.into_iter().filter(|piece| piece.role != FIT) {
        job.progress(&format!("doing {} work itself", piece.role.replace('_', " ")));
        let made = if piece.role == GITHUB {
            github(job).await
        } else {
            web(job).await
        };
        here.push(match made {
            Ok(made) => Came {
                role: piece.role,
                is_good: true,
                status: State::Completed,
                summary: made.summary,
                sure: made.confidence,
                limitations: made.limitations,
                data: Value::Object(made.data),
            },
            Err(trouble) if super::is_stopped(&trouble) => return Err(trouble),
            Err(trouble) => Came {
                role: piece.role,
                is_good: false,
                status: State::Failed,
                summary: trouble.to_string(),
                sure: 0.0,
                limitations: vec![trouble.to_string()],
                data: Value::Null,
            },
        });
    }
    for task in existing {
        if let Some(done) = follow(job, &task).await {
            here.push(Came::of(&done));
        }
    }
    job.progress(&format!("waiting for {} sub-agent(s)", helpers.len()));
    let (done, notes) = wait_with_retry(job, &helpers).await;
    limitations.extend(notes);
    let mut all: Vec<Came> = done.iter().map(|done| Came::of(done)).collect();
    all.append(&mut here);

    settle_all(job, &mut limitations).await;
    let mut ranked = in_order(job, &all);
    for came in &all {
        let of = |line: &String| format!("{}: {line}", came.role);
        limitations.extend(came.limitations.iter().map(of));
    }
    ranked.truncate(5);
    answer(job, &question, &all, &ranked, limitations, (&pieces, by_model)).await
}

/// Waits for work that somebody else already does.
async fn follow(job: &Job, task: &str) -> Option<Arc<Done>> {
    let mut news = job.crew.news(&job.root)?;
    loop {
        let done = job.board(|board| board.result(task).cloned())?;
        if done.is_some() {
            return done;
        }
        let wait = news.changed();
        job.crew.without_place(&job.root, &job.task, wait).await.ok()?;
    }
}

/// What sources say differently: the better ones win, or somebody looks at the source itself.
async fn settle_all(job: &Job, limitations: &mut Vec<String>) {
    let open = |board: &crate::board::Board| {
        let open = board.conflicts.iter().filter(|one| one.status == Settled::Open);
        open.cloned().collect::<Vec<_>>()
    };
    for conflict in job.board(open).unwrap_or_default() {
        let is_open = || {
            let now = job.board(|board| board.conflict(&conflict.id).map(|one| one.status));
            now.flatten() == Some(Settled::Open)
        };
        job.settle(&conflict.id, 0.2, true);
        if !is_open() {
            continue;
        }
        let about = format!("{} of {}", conflict.attribute, conflict.subject);
        let why = format!("sources disagree on {} {}", conflict.subject, conflict.attribute);
        let wanted = Wanted::new(FACT_CHECK, format!("Verify {about}"), why);
        match job.help(wanted.given(json!({ "conflictId": conflict.id }))) {
            Ok(helper) => drop(job.wait(&[helper]).await),
            Err(refused) => limitations.push(format!(
                "Could not verify {} {}: {refused}",
                conflict.subject, conflict.attribute
            )),
        }
        // Whatever came of it, now it is settled one way or the other.
        job.settle(&conflict.id, 0.2, false);
    }
}

/// A project in its last place: how well it matches, and how well it fits.
struct Placed {
    of: Ranked,
    fit: f64,
    notes: Vec<String>,
    last: f64,
}

fn in_order(job: &Job, all: &[Came]) -> Vec<Placed> {
    let data = |role: &str, name: &str| {
        let came = all.iter().find(|came| came.role == role);
        came.map(|came| came.data[name].clone()).unwrap_or_default()
    };
    let (ranked, fits) = (data(GITHUB, "ranked"), data(FIT, "fit"));
    let settled = |name: &str| {
        job.board(|board| {
            let one = board
                .conflicts
                .iter()
                .find(|one| one.subject == name && one.attribute == "license" && one.status == Settled::Resolved);
            one.and_then(|one| one.resolution.as_ref()).map(|one| one.value.clone())
        })
        .flatten()
    };
    let mut placed: Vec<Placed> = ranked
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Ranked::read)
        .map(|mut one| {
            let known = &fits[&one.project.full_name];
            let (score, notes) = match known["score"].as_f64() {
                Some(score) => {
                    let notes = known["notes"].as_array().into_iter().flatten();
                    (score, notes.map(|note| said(note, "")).collect())
                }
                None => fit::of(&one.project, None),
            };
            if let Some(licence) = settled(&one.project.full_name) {
                one.project.license = Some(licence);
            }
            Placed {
                last: thousandths(0.6 * one.score + 0.4 * score),
                fit: score,
                notes,
                of: one,
            }
        })
        .collect();
    placed.sort_by(|a, b| b.last.total_cmp(&a.last));
    placed
}

/// A project as the model hears of it, the important things first.
#[derive(serde::Serialize)]
struct Candidate<'a> {
    name: &'a str,
    url: &'a str,
    score: f64,
    licence: Option<&'a str>,
    language: Option<&'a str>,
    stars: u64,
    reasons: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    fit: Option<&'a Vec<String>>,
}

async fn answer(
    job: &Job,
    question: &str,
    all: &[Came],
    ranked: &[Placed],
    mut limitations: Vec<String>,
    (pieces, by_model): (&[Piece], bool),
) -> Result<Made, Trouble> {
    let top = &ranked[..ranked.len().min(3)];
    let next: Vec<String> = match top.first() {
        Some(best) => vec![
            format!(
                "Read {}'s source and try it in a branch of JARVIS",
                best.of.project.full_name
            ),
            "Check each licence before copying code".into(),
            "Compare with JARVIS's own CDP browser layer before adding a dependency".into(),
        ],
        None => vec!["Set GITHUB_TOKEN or SERPER_API_KEY and ask again".into()],
    };
    let (unsettled, web): (usize, Vec<String>) = job
        .board(|board| {
            let open = board.conflicts.iter().filter(|one| one.status != Settled::Resolved);
            let web = board.findings.iter().filter(|one| one.is("web")).take(6);
            (open.count(), web.map(|one| one.text.clone()).collect())
        })
        .unwrap_or_default();
    let good: Vec<f64> = all.iter().filter(|came| came.is_good).map(|came| came.sure).collect();
    #[allow(clippy::cast_precision_loss)]
    let sure = {
        let mean = good.iter().sum::<f64>() / good.len().max(1) as f64;
        held(mean * (1.0 - 0.1 * unsettled as f64))
    };

    // Projects only for a question about software, and the fit only when it was asked for.
    let (about_projects, fit_asked) = (!top.is_empty(), asks_for_fit(question));
    let offers_next = about_projects || is_about_code(question);
    let system = if about_projects {
        format!(
            "Write JARVIS's final answer to the research request: the top projects in order, why each, {}and what is \
             uncertain. Use only the data given. Plain sentences, no markdown headings. JSON: \
             {{\"answer\":\"...\",\"nextActions\":[\"...\"]}}",
            if fit_asked { "how it would fit JARVIS, " } else { "" }
        )
    } else {
        "Write JARVIS's final answer to the request from the web evidence: answer exactly what was asked (names, a \
         recommendation and reasons when asked), and say what is uncertain. Do not talk about JARVIS, software projects \
         or repositories unless the request does. Use only the data given. Plain sentences, no markdown headings. JSON: \
         {\"answer\":\"...\",\"nextActions\":[\"...\"]}"
            .to_owned()
    };
    let candidates: Vec<Candidate> = top
        .iter()
        .map(|one| {
            let project = &one.of.project;
            Candidate {
                name: &project.full_name,
                url: &project.url,
                score: one.last,
                licence: project.license.as_deref(),
                language: project.language.as_deref(),
                stars: project.stars,
                reasons: &one.of.reasons[..one.of.reasons.len().min(4)],
                fit: fit_asked.then_some(&one.notes),
            }
        })
        .collect();
    let few: Vec<String> = once(limitations.clone()).into_iter().take(8).collect();
    let user = format!(
        "Request: {question}\n{}Web evidence: {}\nLimitations: {}",
        if about_projects {
            let list = serde_json::to_string(&candidates).unwrap_or_default();
            format!("Candidates (ranked): {list}\n")
        } else {
            String::new()
        },
        untrusted("web-results", &web.join("\n"), 2_000),
        few.join(" | ")
    );
    let take = |data: &Value| {
        let answer = data["answer"].as_str().map(str::trim).filter(|text| !text.is_empty())?;
        let next = match data["nextActions"].as_array() {
            Some(all) => all.iter().take(4).map(|one| said(one, "")).collect(),
            None if offers_next => next.clone(),
            None => Vec::new(),
        };
        Some((answer.to_owned(), next))
    };
    let rules = || {
        let text = if about_projects {
            let lines: Vec<String> = top
                .iter()
                .enumerate()
                .map(|(i, one)| {
                    let reasons: Vec<&str> = one.of.reasons.iter().take(3).map(String::as_str).collect();
                    let notes: Vec<&str> = one.notes.iter().take(2).map(String::as_str).collect();
                    let fits = if fit_asked {
                        format!("; fit: {}", notes.join(", "))
                    } else {
                        String::new()
                    };
                    let project = &one.of.project;
                    format!(
                        "{}. {} ({}) — score {}; {}{fits}",
                        i + 1,
                        project.full_name,
                        project.url,
                        one.last,
                        reasons.join(", ")
                    )
                })
                .collect();
            format!("The best matches for \"{question}\" are: {}", lines.join(" "))
        } else if !web.is_empty() {
            format!(
                "From the web: {}",
                web.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
            )
        } else if is_about_code(question) {
            format!("I could not find GitHub projects for \"{question}\".")
        } else {
            format!("I could not find anything about \"{question}\".")
        };
        (text, if offers_next { next.clone() } else { Vec::new() })
    };
    let ((text, next_actions), note) = job.ask_for(&system, user, 700, take, rules).await?;
    limitations.extend(note.map(|note| format!("Final answer: {note}.")));
    job.answers(&text, sure);
    let ranking: Vec<Value> = ranked
        .iter()
        .map(|one| {
            let project = &one.of.project;
            json!({
                "fullName": project.full_name, "url": project.url, "score": one.last, "rankScore": one.of.score,
                "fit": one.fit, "license": project.license, "language": project.language, "stars": project.stars,
                "deepAnalysed": one.of.is_read,
            })
        })
        .collect();
    let plan: Vec<Value> = pieces
        .iter()
        .map(|piece| json!({"role": piece.role, "task": piece.task}))
        .collect();
    let web = all.iter().find(|came| came.role == WEB);
    Ok(Made::new(text, sure).but(once(limitations)).with(json!({
        "ranking": ranking, "recommendedNextActions": next_actions, "plan": plan,
        "planBy": if by_model { "model" } else { "rules" },
        "web": web.map(|web| json!({"status": web.status, "summary": web.summary})),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_is_asked_only_about_software() {
        for (question, code, fit) in [
            (
                "the best github projects for giving jarvis browser awareness",
                true,
                true,
            ),
            ("tools for face recognition in python", true, false),
            ("compare c++ packages", true, false),
            ("best tools for taking notes", false, false),
            ("the weather report for tomorrow", false, false),
            ("a holiday package for two", false, false),
        ] {
            assert_eq!(
                (is_about_code(question), asks_for_fit(question)),
                (code, fit),
                "{question}"
            );
        }
        let all = [GITHUB, FIT].map(|role| Piece { role, task: "x".into() });
        let kept = allowed("the best note-taking apps", all.to_vec());
        assert_eq!(kept.iter().map(|piece| piece.role).collect::<Vec<_>>(), [WEB]);
        assert_eq!(bare_question("please do some research on tea "), "tea");
        assert_eq!(bare_question("research "), "research ");
    }

    #[test]
    fn a_licence_is_worth_what_it_allows() {
        let all = [
            "MIT",
            "apache-2.0",
            "LGPL-3.0",
            "AGPL-3.0",
            "NOASSERTION",
            "Proprietary",
        ];
        assert_eq!(all.map(|one| licence_score(Some(one))), [1.0, 1.0, 0.6, 0.4, 0.2, 0.5]);
        assert!(licence_score(None) < 0.3);
    }
}
