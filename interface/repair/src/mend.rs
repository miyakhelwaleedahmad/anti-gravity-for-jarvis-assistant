//! One proposal from the problem to the branch (`proposeCodeRepair` of
//! `core/codeRepair.ts`). Two tries at most, and the same checks failing twice
//! is the end.

use std::path::{Path, PathBuf};

use jarvis_base::chance;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::signature::Kind;
use jarvis_base::stop::Stop;
use jarvis_base::text::{first, last};
use jarvis_base::time::iso;
use jarvis_health::problems::{Problem, Problems, State, With};
use jarvis_models::route::Category;
use jarvis_models::router::Router;
use jarvis_models::talk::{Later, Message, Request, Role};
use serde::Serialize;
use serde_json::{Value, json};

use crate::copy::{Copy, state};
use crate::patch::{self, Patch, unfenced};
use crate::tries::{Checked, Shells, all, alone, is_rust, place_of_test, tells_of_a_failure};
use crate::{hits_never, paths};

/// Lines around the failing one that the model sees.
const AROUND: usize = 40;
const MOST_DIFF: usize = 60_000;

const WRITER: &str = "You repair one defect in a TypeScript, Python and Rust project. Reply with JSON only: {\"files\":[{\"path\":\"repo/relative/path\",\"edits\":[{\"old\":\"text copied exactly from the file, found there once\",\"new\":\"its replacement\"}]},{\"path\":\"path of the new test file\",\"content\":\"the whole new test file\"}],\"testName\":\"<name>\",\"explanation\":\"one sentence\"}. Change an existing file with edits (include enough surrounding lines that the old text is found once); send whole \"content\" only for a new file. Change as little as possible. Add one new test that fails before the fix and passes after. ";
const WRITER_TYPESCRIPT: &str = "The test is tests/<name>.ts; it prints \"=== Results: N passed, M failed ===\" and exits non-zero on failure, like the other tests; on the old code it must run and report at least one failed check, not stop on an import or syntax error. ";
const WRITER_RUST: &str = "The defect is in Rust. The test is a new file in the tests folder named in \"testFolder\", <name>.rs, and uses the public functions of its part; on the old code it must build, run and fail, so do not use anything the fix adds. No unsafe code, no new package. ";
const WRITER_END: &str = "Never edit or delete existing tests, never skip a test, never raise a time limit, never touch security/, .env files, package files, Cargo files, data/ or CI.";
const REVIEWER: &str = "You review a proposed fix independently. Reply with JSON only: {\"approved\":true|false,\"notes\":\"one or two sentences\"}. Approve only if the diff fixes the described defect, adds a real regression test, and changes nothing else.";

/// Who writes the fix, and who looks at it.
pub trait Experts: Send + Sync {
    /// The answer, and what it cost in tokens when that is known.
    fn ask(&self, who: Category, rules: String, question: String) -> Later<'_, Result<(String, Option<u64>), String>>;
}

impl Experts for Router {
    fn ask(&self, who: Category, rules: String, question: String) -> Later<'_, Result<(String, Option<u64>), String>> {
        Box::pin(async move {
            let request = Request {
                messages: vec![Message::new(Role::System, rules), Message::new(Role::User, question)],
                ..Request::default()
            };
            let reply = self.ask_for(who, request).await.map_err(|fault| fault.to_string())?;
            Ok((reply.content, reply.usage.and_then(|usage| usage.total_tokens)))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum End {
    Proposed,
    Failed,
    Blocked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Review {
    pub approved: bool,
    pub notes: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Attempt {
    pub n: u64,
    pub explanation: String,
    pub lint: Vec<String>,
    pub checks: Vec<Checked>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    pub result: String,
}

/// Kept in `data/repairs/code/`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub repair_id: String,
    pub issue_id: String,
    pub status: End,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_commit: Option<String>,
    pub attempts: Vec<Attempt>,
    /// The owner's folder is as it was.
    pub checkout_unchanged: Option<bool>,
    /// `None`: a model did not say.
    pub tokens_used: Option<u64>,
    pub started_at: String,
    pub finished_at: String,
}

/// Why JARVIS may not try to repair this. `None`: it may.
pub fn why_not(issue: Option<&Problem>) -> Option<String> {
    let Some(issue) = issue else {
        return Some("there is no such issue".into());
    };
    if !issue.is_active() {
        return Some(format!("the issue is {}, not open", issue.status.name().to_lowercase()));
    }
    if issue.category != Kind::Code {
        return Some(format!(
            "the issue is a {} failure, not a code defect; code repair is only for faults in JARVIS's own code",
            issue.category.name()
        ));
    }
    let place = &issue.source_location;
    let (Some(file), Some(_)) = (place.known(), place.line.filter(|line| *line > 0)) else {
        return Some(format!(
            "the failing line is not known ({}: {}), and a repair is not guessed",
            place.status(),
            place.reason.as_deref().unwrap_or("no stack trace")
        ));
    };
    // Before a copy is made for nothing.
    if hits_never(file) || paths::problem(file).is_some() {
        return Some(format!("the failure is in {file}, which code repair does not change"));
    }
    None
}

pub struct Mender {
    pub jarvis: PathBuf,
    /// Where the copies are made: beside JARVIS's folder, never in it.
    pub beside: PathBuf,
    /// `data/repairs/code`
    pub reports: PathBuf,
    pub problems: std::sync::Arc<Problems>,
    pub experts: std::sync::Arc<dyn Experts>,
    pub shells: Shells,
    pub tries: u64,
    pub most_tokens: u64,
}

/// What came of the tries.
struct Come {
    status: End,
    reason: String,
    commit: Option<String>,
}

fn failed(reason: String) -> Come {
    Come {
        status: End::Failed,
        reason,
        commit: None,
    }
}

impl Mender {
    pub fn new(
        jarvis: &Path,
        data: &Path,
        settings: &Settings,
        problems: std::sync::Arc<Problems>,
        experts: std::sync::Arc<dyn Experts>,
    ) -> Self {
        let beside = jarvis.parent().unwrap_or(jarvis).join("jarvis-repairs");
        Self {
            jarvis: jarvis.to_owned(),
            shells: Shells {
                built: beside.join("rust-build"),
            },
            beside,
            reports: data.join("repairs").join("code"),
            problems,
            experts,
            tries: settings.whole("JARVIS_REPAIR_MAX_ATTEMPTS", 2, 1, 5),
            most_tokens: settings.whole("JARVIS_REPAIR_TOKEN_CAP", 200_000, 0, 5_000_000),
        }
    }

    fn now(&self) -> String {
        iso(u64::try_from(self.problems.now()).unwrap_or_default())
    }

    /// Prepares a fix for this problem and leaves it on a branch.
    pub async fn propose(&self, issue_id: &str, stop: &Stop) -> Report {
        let started = self.now();
        let time: String = started.chars().filter(char::is_ascii_digit).take(14).collect();
        let name = issue_id.strip_prefix("iss-").unwrap_or(issue_id);
        let mut report = Report {
            // Two in one second must not get the same branch.
            repair_id: format!("{name}-{time}-{}", chance::letters(b"0123456789abcdef", 4)),
            issue_id: issue_id.to_owned(),
            status: End::Blocked,
            reason: String::new(),
            branch: None,
            commit: None,
            base_commit: None,
            attempts: Vec::new(),
            checkout_unchanged: None,
            tokens_used: None,
            started_at: started.clone(),
            finished_at: started,
        };
        let issue = self.problems.get(issue_id);
        if let Some(why) = why_not(issue.as_ref()) {
            return self.finish(report, End::Blocked, &why);
        }
        let Some(issue) = issue else { return report };
        let made = async {
            let before = state(&self.jarvis, stop).await?;
            let copy = Copy::make(&self.jarvis, &self.beside, &report.repair_id, stop).await?;
            Ok::<_, String>((before, copy))
        };
        let (before, copy) = match made.await {
            Ok(made) => made,
            Err(why) => {
                let why = format!("the copy for the repair could not be made: {why}");
                return self.finish(report, End::Failed, &why);
            }
        };
        report.base_commit = Some(copy.base.clone());
        let begins = if issue.status == State::Blocked || issue.status == State::RepairPlanned {
            State::RepairPlanned
        } else {
            State::Diagnosing
        };
        // It may be in such a state already.
        let _ = self
            .problems
            .turn(issue_id, begins, "code repair proposal started", &With::default());

        let mut tokens = Some(0);
        let come = self.work(&issue, &copy, &mut report.attempts, &mut tokens, stop).await;
        let mut come = come.unwrap_or_else(|why| failed(format!("the repair stopped: {why}")));
        report.tokens_used = tokens;
        // Also when JARVIS is ending, the copy goes and nothing half stays.
        let ends = Stop::new();
        let is_same = state(&self.jarvis, &ends).await.is_ok_and(|now| now == before);
        report.checkout_unchanged = Some(is_same);
        if !is_same {
            come = failed(format!(
                "the checkout changed during the repair, so the proposal is withdrawn; if you changed something yourself, ask again ({})",
                come.reason
            ));
        }
        let is_proposed = come.status == End::Proposed;
        copy.remove(!is_proposed, &ends).await;
        let (reason, next) = if let (true, Some(commit)) = (is_proposed, &come.commit) {
            report.branch = Some(copy.branch.clone());
            report.commit = Some(commit.clone());
            (
                format!(
                    "a repair is proposed on branch {} ({}); review and merge it yourself — JARVIS does not merge",
                    copy.branch,
                    first(commit, 12)
                ),
                format!("review branch {}", copy.branch),
            )
        } else {
            (
                format!("code repair did not produce a passing patch: {}", come.reason),
                "repair it by hand or with Claude Code".to_owned(),
            )
        };
        self.block(issue_id, &reason, &next);
        self.finish(report, come.status, &come.reason)
    }

    /// The tries. An error is one of the PC, and not of the patch.
    async fn work(
        &self,
        issue: &Problem,
        copy: &Copy,
        attempts: &mut Vec<Attempt>,
        tokens: &mut Option<u64>,
        stop: &Stop,
    ) -> Result<Come, String> {
        let defect = issue.source_location.known().unwrap_or_default().to_owned();
        let brief = brief(issue, copy, &defect);
        let mut why: Option<String> = None;
        let mut failing_before: Option<String> = None;
        for n in 1..=self.tries {
            if tokens.is_some_and(|used| used > self.most_tokens) {
                return Ok(failed(format!("the token cap of {} was reached", self.most_tokens)));
            }
            if n > 1 {
                copy.reset(stop).await?;
            }
            let mut attempt = Attempt {
                n,
                ..Attempt::default()
            };
            let come = self
                .attempt(&brief, &defect, copy, &mut attempt, tokens, why.as_deref(), stop)
                .await;
            let failing: Vec<&Checked> = attempt.checks.iter().filter(|check| !check.passed).collect();
            let mut names: Vec<&str> = failing.iter().map(|check| check.label.as_str()).collect();
            names.sort_unstable();
            let names = names.join("|");
            let told = failing
                .iter()
                .map(|check| format!("{}: {}", check.label, last(&check.tail, 1_500)));
            let told = told.collect::<Vec<_>>().join("\n");
            let come = come?;
            if come.is_none() {
                why = Some(if told.is_empty() { attempt.result.clone() } else { told });
            }
            attempts.push(attempt);
            if let Some(commit) = come {
                return Ok(Come {
                    status: End::Proposed,
                    reason: format!(
                        "a patch passed the checks and the review; it is on branch {}, not merged",
                        copy.branch
                    ),
                    commit: Some(commit),
                });
            }
            if !names.is_empty() && failing_before.as_deref() == Some(names.as_str()) {
                return Ok(failed(format!("no progress: the same checks failed twice ({names})")));
            }
            if !names.is_empty() {
                failing_before = Some(names);
            }
        }
        Ok(failed(format!(
            "{} attempt(s), none passed: {}",
            self.tries,
            why.as_deref().unwrap_or("no detail")
        )))
    }

    /// One try. The commit, or `None` with the reason in `it.result`.
    #[allow(clippy::too_many_arguments, reason = "what one try begins with, used here only")]
    async fn attempt(
        &self,
        brief: &Value,
        defect: &str,
        copy: &Copy,
        it: &mut Attempt,
        tokens: &mut Option<u64>,
        why: Option<&str>,
        stop: &Stop,
    ) -> Result<Option<String>, String> {
        let no = |it: &mut Attempt, text: String| {
            it.result = text;
            Ok(None)
        };
        let patch = match self.write(brief, defect, it.n, why, tokens, stop).await? {
            Ok(patch) => patch,
            Err(why) => return no(it, format!("the author failed: {}", first(&redact(&why), 200))),
        };
        it.explanation = first(&redact(&patch.explanation), 300).to_owned();
        if let Err(why) = copy.write(&patch.files) {
            it.lint = vec![why.clone()];
            return no(it, format!("rejected before writing: {why}"));
        }
        let (files, diff) = copy.diff(stop).await?;
        it.lint = patch::look(&files, &diff);
        if !it.lint.is_empty() {
            return no(it, format!("rejected by the diff linter: {}", it.lint.join("; ")));
        }
        let test = patch.test_name.as_deref().unwrap_or_default();
        let test = match place_of_test(&copy.at, test, defect) {
            Ok(test) if files.iter().any(|file| file.path == test && file.status == "A") => test,
            _ => {
                return no(
                    it,
                    "rejected: no new regression test; add a new test file, and its name as testName".into(),
                );
            }
        };
        if let Err(why) = self.fails_before(copy, &patch, &test, stop).await? {
            return no(it, format!("rejected: the regression test {why}, so it proves nothing"));
        }
        let changed: Vec<String> = files.into_iter().map(|file| file.path).collect();
        it.checks = self.shells.run(&copy.at, &all(&copy.at, &changed, &test), stop).await?;
        let mut failing: Vec<&str> = Vec::new();
        failing.extend(
            it.checks
                .iter()
                .filter(|check| !check.passed)
                .map(|check| check.label.as_str()),
        );
        if !failing.is_empty() {
            let text = format!("checks failed: {}", failing.join("|"));
            return no(it, text);
        }
        // What the tests left behind is no part of the patch.
        copy.reset(stop).await?;
        copy.write(&patch.files)?;
        let review = match self.review(brief, &diff, tokens, stop).await? {
            Ok(review) => review,
            Err(why) => return no(it, format!("the review failed: {}", first(&redact(&why), 200))),
        };
        it.review = Some(review.clone());
        if !review.approved {
            return no(it, format!("the reviewer did not approve: {}", review.notes));
        }
        let checks: Vec<&str> = it.checks.iter().map(|check| check.label.as_str()).collect();
        let message = format!(
            "JARVIS repair proposal for {}\n\n{}\n\nChecks: {}\nReview: {}\nNot merged: review the branch and merge it yourself.",
            brief["issueId"].as_str().unwrap_or_default(),
            it.explanation,
            checks.join("; "),
            review.notes
        );
        let commit = copy.commit(&message, stop).await?;
        it.result = "proposed".into();
        Ok(Some(commit))
    }

    /// An answer of a model, unless JARVIS ends first.
    async fn ask(
        &self,
        who: Category,
        rules: String,
        question: &Value,
        tokens: &mut Option<u64>,
        stop: &Stop,
    ) -> Result<Result<String, String>, String> {
        let asked = self.experts.ask(who, rules, question.to_string());
        let asked = stop.unless(asked).await.map_err(|fault| fault.to_string())?;
        Ok(asked.map(|(text, cost)| {
            *tokens = tokens.zip(cost).map(|(sum, cost)| sum + cost);
            text
        }))
    }

    async fn write(
        &self,
        brief: &Value,
        defect: &str,
        n: u64,
        why: Option<&str>,
        tokens: &mut Option<u64>,
        stop: &Stop,
    ) -> Result<Result<Patch, String>, String> {
        let mut question = brief.clone();
        question["attempt"] = n.into();
        if let Some(why) = why {
            question["previousAttemptFailed"] = redact(why).into();
        }
        let test = if is_rust(defect) {
            WRITER_RUST
        } else {
            WRITER_TYPESCRIPT
        };
        let rules = format!("{WRITER}{test}{WRITER_END}");
        let reply = self.ask(Category::Coding, rules, &question, tokens, stop).await?;
        Ok(reply.and_then(|reply| patch::read(&reply)))
    }

    async fn review(
        &self,
        brief: &Value,
        diff: &str,
        tokens: &mut Option<u64>,
        stop: &Stop,
    ) -> Result<Result<Review, String>, String> {
        let shown = first(diff, MOST_DIFF);
        if shown.len() < diff.len() {
            // Nobody approves what nobody saw.
            return Ok(Err("the patch is too long to be looked at as a whole".into()));
        }
        let question = json!({"defect": brief["summary"], "location": brief["location"], "diff": shown});
        let reply = self
            .ask(Category::Review, REVIEWER.into(), &question, tokens, stop)
            .await?;
        Ok(reply.and_then(|reply| {
            let body: Value = serde_json::from_str(unfenced(&reply)).map_err(|e| format!("not JSON: {e}"))?;
            Ok(Review {
                approved: body["approved"] == true,
                notes: first(&redact(body["notes"].as_str().unwrap_or_default()), 300).to_owned(),
            })
        }))
    }

    /// Whether the new test finds the mistake in the old code; if not, why it proves nothing.
    async fn fails_before(
        &self,
        copy: &Copy,
        patch: &Patch,
        test: &str,
        stop: &Stop,
    ) -> Result<Result<(), String>, String> {
        let only: Vec<patch::Change> = patch
            .files
            .iter()
            .filter(|file| paths::plain(&file.path) == test)
            .cloned()
            .collect();
        copy.reset(stop).await?;
        copy.write(&only)?;
        let check = alone(&copy.at, test).ok_or("the test belongs to no part")?;
        let ran = self.shells.run(&copy.at, &[check], stop).await?;
        copy.reset(stop).await?;
        copy.write(&patch.files)?;
        let Some(ran) = ran.first() else {
            return Err("the test did not run".into());
        };
        Ok(if ran.passed {
            Err("passes without the fix".into())
        } else if tells_of_a_failure(&ran.output) {
            Ok(())
        } else {
            let code = ran.exit_code.map_or("none".into(), |code| code.to_string());
            Err(format!(
                "did not report a failed check on the old code (it stopped before its checks, exit code {code})"
            ))
        })
    }

    /// The problem waits for the owner. It is not solved by a proposal.
    fn block(&self, id: &str, reason: &str, next: &str) {
        let with = With {
            blocked: Some(reason),
            next: Some(next.to_owned()),
            ..With::default()
        };
        let now = self.problems.get(id).filter(Problem::is_active);
        let Some(now) = now else { return };
        if now.status == State::Blocked {
            let _ = self
                .problems
                .turn(id, State::Open, "code repair finished", &With::default());
        }
        if let Err(why) = self.problems.turn(id, State::Blocked, reason, &with) {
            tracing::warn!("{id} could not be marked: {why}");
        }
    }

    fn finish(&self, mut report: Report, status: End, reason: &str) -> Report {
        report.status = status;
        report.reason = first(&redact(reason), 600).to_owned();
        report.finished_at = self.now();
        let file = self.reports.join(format!("{}.json", report.repair_id));
        let save = || {
            std::fs::create_dir_all(&self.reports)?;
            let text = serde_json::to_string_pretty(&report)?;
            jarvis_base::files::replace(&file, &text)
        };
        if let Err(why) = save() {
            tracing::warn!("the report of the repair could not be saved: {why}");
        }
        report
    }
}

/// What the model is told of the mistake.
fn brief(issue: &Problem, copy: &Copy, defect: &str) -> Value {
    let place = &issue.source_location;
    let frames = place.frames.iter().map(|frame| {
        let symbol = frame.symbol.as_deref().map(|name| format!(" ({name})"));
        format!("{}:{}{}", frame.file, frame.line, symbol.unwrap_or_default())
    });
    let recent = &issue.recent[issue.recent.len().saturating_sub(5)..];
    let mut brief = json!({
        "issueId": issue.issue_id,
        "summary": issue.summary,
        "component": issue.component,
        "location": {
            "file": defect, "line": place.line, "column": place.column, "symbol": place.symbol, "commit": place.commit,
        },
        "frames": frames.collect::<Vec<_>>(),
        "occurrences": recent.iter().map(|one| format!("{} {}", one.at, one.message)).collect::<Vec<_>>(),
        "excerpt": excerpt(&copy.at.join(defect), place.line.unwrap_or(1) as usize),
    });
    if is_rust(defect)
        && let Ok(test) = place_of_test(&copy.at, "name", defect)
    {
        brief["testFolder"] = test.trim_end_matches("name.rs").into();
    }
    brief
}

fn excerpt(file: &Path, line: usize) -> String {
    let Ok(text) = std::fs::read_to_string(file) else {
        return "(file not readable)".into();
    };
    let from = line.saturating_sub(1 + AROUND);
    let lines = text.split('\n').enumerate().skip(from).take(line + AROUND - from);
    let lines = lines.map(|(i, line)| format!("{:>5}  {}", i + 1, line.trim_end_matches('\r')));
    lines.collect::<Vec<_>>().join("\n")
}
