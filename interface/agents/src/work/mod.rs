//! What each kind of agent does with its task (`core/agents/behaviors/`), and
//! what they all use for it.

mod data;
mod fit;
mod memory;
mod news;
mod research;
pub(crate) mod tools;
pub mod verify;

use std::collections::BTreeSet;
use std::sync::Arc;

use jarvis_base::text::first;
use jarvis_base::untrusted::RULE;
use jarvis_base::{hits, replaced};
use jarvis_core::tool::Outcome;
use jarvis_guard::risk::Args;
use jarvis_models::fault::{Rule, Why};
use jarvis_models::talk::{Message, Reply, Request, Role as Speaker};
use serde_json::{Map, Value, json};

use crate::board::{Board, By, Finding, Source};
use crate::crew::{Cause, Crew, Done, Failure, Helper, Made, Refused, Trouble, Wanted};
use crate::limits::Purse;
use crate::roles::{Does, Role, SPECIALISTS};
use crate::split::{Around, Decision, Other, Part, decide};

/// An agent at its task.
#[derive(Clone)]
pub struct Job {
    pub(crate) crew: Arc<Crew>,
    pub(crate) root: String,
    pub(crate) task: String,
    pub(crate) role: &'static Role,
}

impl Job {
    pub(crate) async fn do_it(self, before: Vec<Arc<Done>>) -> Result<Made, Trouble> {
        match self.role.does {
            Does::Research => Box::pin(research::specialist(&self)).await,
            Does::Github => research::github(&self).await,
            Does::Web => research::web(&self).await,
            Does::Fit => fit::judge(&self).await,
            Does::Discovery => research::discovery(&self).await,
            Does::Ranking => research::ranking(&self, &before).await,
            Does::Deep => research::deep(&self).await,
            Does::FactCheck => research::fact_check(&self).await,
            Does::Coding => tools::coding(&self).await,
            Does::Pc => tools::pc(&self).await,
            Does::Browser | Does::Page | Does::PcLook | Does::CodeReading | Does::Diagnosis | Does::TestRun => {
                tools::usual(&self).await
            }
            Does::Checking => verify::specialist(&self).await,
            Does::Evidence => verify::evidence(&self).await,
            Does::Data => data::specialist(&self).await,
            Does::DataPart => data::part(&self).await,
            Does::Memory => memory::specialist(&self).await,
            Does::MemorySearch => memory::search(&self).await,
            Does::MemoryCheck => memory::check(&self).await,
        }
    }

    // ── The task ─────────────────────────────────────────────────────────────

    pub(crate) fn description(&self) -> String {
        let task = |run: &crate::crew::Run| run.task(&self.task).map(|task| task.description.clone());
        self.crew.look(&self.root, task).flatten().unwrap_or_default()
    }

    pub(crate) fn input(&self) -> Map<String, Value> {
        let input = |run: &crate::crew::Run| run.task(&self.task).map(|task| task.input.clone());
        self.crew.look(&self.root, input).flatten().unwrap_or_default()
    }

    /// The owner's words.
    pub(crate) fn request(&self) -> String {
        self.crew
            .look(&self.root, |run| run.request.clone())
            .unwrap_or_default()
    }

    pub(crate) fn agent(&self) -> String {
        let agent = |run: &crate::crew::Run| run.task(&self.task).map(|task| task.agent_id.clone());
        self.crew.look(&self.root, agent).flatten().unwrap_or_default()
    }

    // ── Helpers ──────────────────────────────────────────────────────────────

    /// Whether the parts go to helpers.
    pub(crate) fn decide(&self, parts: &[Part]) -> Decision {
        let crew = &self.crew;
        let limits = &crew.limits;
        let left = crew.left(&self.root, &self.task);
        let scope = crew.scope(&self.root, &self.task);
        let helpers = crew.helpers();
        let own = |list: &[&str]| list.iter().map(|one| (*one).to_owned()).collect::<Vec<String>>();
        let agent = self.agent();
        let mine = crew.look_at_all(|runs| {
            let tasks = runs.iter().flat_map(|run| &run.tasks);
            tasks
                .filter(|task| task.parent_agent_id.as_ref() == Some(&agent) && !task.status.is_over())
                .count()
        });
        let around = crew.look(&self.root, |run| {
            let me = run.task(&self.task);
            let depth = me
                .and_then(|task| run.agent(&task.agent_id))
                .map_or(0, |agent| agent.depth);
            let open = run
                .tasks
                .iter()
                .filter(|task| !task.status.is_over() && task.task_id != self.task);
            let done = run.board.results.iter().filter(|done| done.is_good());
            Around {
                own_task: me.map(|task| task.description.clone()).unwrap_or_default(),
                own_capabilities: own(self.role.capabilities),
                can_spawn: scope.can_spawn && depth < limits.max_depth,
                child_slots_left: limits.max_children_per_agent.saturating_sub(mine),
                global_slots_left: limits.max_active_agents.saturating_sub(helpers),
                concurrency: limits.max_concurrent_agents,
                llm_calls_left: left.llm_calls,
                tool_calls_left: left.tool_calls,
                allowed_child_roles: own(self.role.allowed_child_roles),
                known_roles: own(self.role.allowed_child_roles),
                active: open
                    .map(|task| Other {
                        task: task.task_id.clone(),
                        role: task.role.into(),
                        description: task.description.clone(),
                    })
                    .collect(),
                finished: done
                    .map(|done| Other {
                        task: done.task_id.clone(),
                        role: done.role.into(),
                        description: done.data["taskDescription"].as_str().unwrap_or_default().into(),
                    })
                    .collect(),
            }
        });
        let decision = decide(parts, &around.unwrap_or_default());
        let plan: Vec<Value> = decision
            .plan
            .iter()
            .map(|step| {
                let mut told = json!(step);
                told["description"] = parts[step.index].description.clone().into();
                told["role"] = parts[step.index].role.clone().into();
                told
            })
            .collect();
        let said = json!({
            "decision": decision.decision, "reasons": decision.reasons, "plan": plan, "questions": decision.questions,
        });
        self.crew.say(&self.root, &self.task, "SPAWN_DECISION", said);
        decision
    }

    pub(crate) fn help(&self, wanted: Wanted) -> Result<Helper, Refused> {
        self.crew.help(&self.root, &self.task, wanted)
    }

    /// Waits for all of them, and gives up its own place meanwhile.
    pub(crate) async fn wait(&self, helpers: &[Helper]) -> Vec<Arc<Done>> {
        let work = async {
            let mut all = Vec::new();
            for helper in helpers {
                all.push(helper.done().await);
            }
            all
        };
        self.crew.without_place(&self.root, &self.task, work).await
    }

    /// Another one in the place of a helper that failed.
    pub(crate) fn again(&self, helper: &Helper) -> Result<Helper, Refused> {
        let wanted = self.crew.wanted(&self.root, &helper.task).unwrap_or_default();
        self.help(Wanted {
            retry_of: Some(helper.task.clone()),
            ..wanted
        })
    }

    // ── Work ─────────────────────────────────────────────────────────────────

    pub(crate) fn progress(&self, note: &str) {
        self.crew.progress(&self.root, &self.task, note);
    }

    pub(crate) async fn call(&self, tool: &str, args: Value) -> Result<Outcome, Trouble> {
        let args = match args {
            Value::Object(args) => args,
            _ => Args::new(),
        };
        self.crew.call(&self.root, &self.task, tool, args).await
    }

    /// A call whose answer is data.
    pub(crate) async fn data(&self, tool: &str, args: Value) -> Result<Result<Value, String>, Trouble> {
        let outcome = self.call(tool, args).await?;
        if !outcome.success {
            let code = outcome.code();
            return Ok(Err(if code.is_empty() || code == outcome.output {
                outcome.output
            } else {
                format!("{code}: {}", outcome.output)
            }));
        }
        let data = json_in(&outcome.output).filter(Value::is_object);
        Ok(match data {
            Some(data) if data["success"] == false => Err(said(&data["error"], "failed")),
            Some(data) => Ok(data),
            None => Ok(json!({ "text": outcome.output })),
        })
    }

    pub(crate) async fn ask(&self, request: Request) -> Result<Reply, Trouble> {
        self.crew.ask(&self.root, &self.task, self.role.role, request).await
    }

    /// Asks the model for data that `take` understands. Without a usable answer
    /// the rules answer, and the note says so. Where the owner chose the model
    /// for this work, the rules never do: then it ends with the reason.
    pub(crate) async fn ask_for<T>(
        &self,
        system: &str,
        user: String,
        most: u64,
        take: impl Fn(&Value) -> Option<T>,
        rules: impl FnOnce() -> T,
    ) -> Result<(T, Option<String>), Trouble> {
        let system = format!("{system}\n{RULE}\nAnswer with JSON only, no prose.");
        let request = Request {
            messages: vec![Message::new(Speaker::System, system), Message::new(Speaker::User, user)],
            max_tokens: Some(most),
            ..Request::default()
        };
        let strict = self.crew.strict(&self.root);
        let role = self.role.role;
        let note = match self.ask(request).await {
            Ok(reply) => {
                if let Some(value) = json_in(&reply.content).as_ref().and_then(&take) {
                    return Ok((value, None));
                }
                if let Some(strict) = strict {
                    return Err(Trouble::NoModel(format!(
                        "The {role} agent's configured model ({strict} setting) gave an answer that was not usable; \
                         rules are not used in its place."
                    )));
                }
                "the model's answer was not usable".to_owned()
            }
            Err(trouble) if is_stopped(&trouble) => return Err(trouble),
            Err(trouble) => match (&trouble, strict) {
                (Trouble::Spent { .. }, None) => "the model-call budget was used up".to_owned(),
                (_, None) => format!("the model was not available ({})", first(&trouble.to_string(), 120)),
                (Trouble::Model(fault), Some(strict)) if fault.rule.is_none() => {
                    return Err(Trouble::NoModel(format!(
                        "The {role} agent's configured model ({strict} setting) was not available: {fault}"
                    )));
                }
                _ => return Err(trouble),
            },
        };
        Ok((rules(), Some(format!("{note}; rules were used instead"))))
    }

    // ── The board ────────────────────────────────────────────────────────────

    pub(crate) fn source(&self, new: Source) -> Source {
        self.crew
            .write(&self.root, &self.task, |board, by| (board.source(new, by), Vec::new()))
            .unwrap_or_default()
    }

    pub(crate) fn found(&self, new: Finding) {
        self.write(|board, by| board.finding(new, by));
    }

    pub(crate) fn claims(&self, subject: &str, attribute: &str, value: &str, source: &Source, sure: f64) {
        self.write(|board, by| board.claim(subject, attribute, value, &source.id, sure, by));
    }

    pub(crate) fn settle(&self, conflict: &str, ahead: f64, leave_open: bool) {
        self.write(|board, by| board.settle(conflict, ahead, leave_open, by));
    }

    /// The answer to the whole question.
    pub(crate) fn answers(&self, text: &str, sure: f64) {
        self.write(|board, _| {
            board.answer = Some((text.to_owned(), sure));
            None
        });
    }

    fn write(&self, write: impl FnOnce(&mut Board, &By) -> crate::board::Told) {
        self.crew.write(&self.root, &self.task, |board, by| {
            ((), write(board, by).into_iter().collect::<Vec<_>>())
        });
    }

    pub(crate) fn board<T>(&self, at: impl FnOnce(&Board) -> T) -> Option<T> {
        self.crew.look(&self.root, |run| at(&run.board))
    }
}

/// It was stopped, or JARVIS ends: no rule may answer then.
fn is_stopped(trouble: &Trouble) -> bool {
    matches!(trouble, Trouble::Model(fault) if fault.why == Why::Aborted)
}

/// The model had to answer, by the owner's choice or because it checks, and did not.
fn ends_the_task(trouble: &Trouble) -> bool {
    match trouble {
        Trouble::Model(fault) => matches!(fault.rule, Some(Rule::Strict | Rule::WaitedTooLong)),
        Trouble::NotIndependent { .. } | Trouble::NoModel(_) => true,
        _ => false,
    }
}

// ── Failures of helpers ──────────────────────────────────────────────────────

/// Which cause to act on first: a model that does not say who it is, one that
/// does not answer, and then an empty purse, the models' before the tools'.
fn rank(cause: &Cause) -> usize {
    match (cause.code.as_str(), cause.budget) {
        ("MODEL_IDENTITY_UNCONFIRMED", _) => 0,
        ("MODEL_UNAVAILABLE", _) => 1,
        ("BUDGET_EXCEEDED", Some(Purse::LlmCalls)) => 2,
        ("BUDGET_EXCEEDED", Some(Purse::Tokens)) => 3,
        ("BUDGET_EXCEEDED", Some(Purse::ToolCalls)) => 4,
        _ => 5,
    }
}

/// The different causes of several failures, the one to act on first at the
/// front. A part without a cause of its own was not answered by its model.
pub(crate) fn causes<'a>(failures: impl Iterator<Item = Option<&'a Failure>>) -> Vec<Cause> {
    let mut all: Vec<Cause> = Vec::new();
    for failure in failures {
        let cause = match failure {
            Some(f) if f.code == "MODEL_IDENTITY_UNCONFIRMED" => Cause {
                code: f.code.clone(),
                budget: None,
            },
            Some(f) if f.code == "BUDGET_EXCEEDED" => Cause {
                code: f.code.clone(),
                budget: f.budget,
            },
            _ => Cause {
                code: "MODEL_UNAVAILABLE".into(),
                budget: None,
            },
        };
        if !all.contains(&cause) {
            all.push(cause);
        }
    }
    all.sort_by_key(rank);
    all
}

/// Where the owner chose the model, a helper whose model failed ends its parent
/// too. An empty purse for tools is no failure of a model.
fn end_on_model_failure(job: &Job, helpers: &[Helper], done: &[Arc<Done>]) -> Result<(), Trouble> {
    if job.crew.strict(&job.root).is_none() {
        return Ok(());
    }
    let is_one = |done: &Done| match done.error.as_ref() {
        Some(failure) if failure.code == "BUDGET_EXCEEDED" => failure.budget != Some(Purse::ToolCalls),
        Some(failure) => matches!(
            failure.code.as_str(),
            "MODEL_UNAVAILABLE" | "MODEL_IDENTITY_UNCONFIRMED"
        ),
        None => false,
    };
    let failed: Vec<_> = helpers.iter().zip(done).filter(|(_, done)| is_one(done)).collect();
    if failed.is_empty() {
        return Ok(());
    }
    let words: Vec<String> = failed
        .iter()
        .map(|(helper, done)| format!("{}: {}", helper.name, done.why()))
        .collect();
    let first = ["MODEL_IDENTITY_UNCONFIRMED", "BUDGET_EXCEEDED", "MODEL_UNAVAILABLE"]
        .into_iter()
        .find_map(|code| failed.iter().find(|(_, done)| done.code() == code));
    let budget = first.and_then(|(_, done)| done.error.as_ref()?.budget);
    Err(Trouble::Carried(Failure {
        code: first.map_or("MODEL_UNAVAILABLE", |(_, done)| done.code()).to_owned(),
        message: words.join("; "),
        budget,
        causes: Vec::new(),
    }))
}

// ── Texts and numbers ────────────────────────────────────────────────────────

/// `String(value ?? otherwise)`
fn said(value: &Value, otherwise: &str) -> String {
    match value {
        Value::Null => otherwise.to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The data in a model's answer, also with words or a fence around it.
fn json_in(text: &str) -> Option<Value> {
    let text = replaced!(text.trim(), r"^```(?:json)?\s*", "i", "");
    let text = replaced!(&text, r"```\s*$", "", "");
    if let Ok(whole) = serde_json::from_str(&text) {
        return Some(whole);
    }
    [('{', '}'), ('[', ']')].into_iter().find_map(|(open, close)| {
        let (start, end) = (text.find(open)?, text.rfind(close)?);
        serde_json::from_str(text.get(start..=end)?).ok()
    })
}

const FILLER: &str = " find the best for giving give a an of to and or me my please jarvis projects project github \
                      repositories repository repos repo what which are is on with that can could should good top some \
                      about in how do i search look up ";

/// The words of a request that mean something, for a search.
fn keywords(text: &str, most: usize) -> Vec<String> {
    let text = replaced!(&text.to_lowercase(), r"[^a-z0-9+#.\- ]+", "g", " ");
    let mut seen = BTreeSet::new();
    let words = text
        .split_whitespace()
        .filter(|word| word.len() > 2 && !FILLER.contains(&format!(" {word} ")));
    words
        .filter(|word| seen.insert((*word).to_owned()))
        .take(most)
        .map(str::to_owned)
        .collect()
}

/// The words, or the whole text when there are none.
fn searched(text: &str, most: usize) -> String {
    let words = keywords(text, most).join(" ");
    if words.is_empty() { text.to_owned() } else { words }
}

fn once(all: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    all.into_iter()
        .filter(|one| !one.is_empty() && seen.insert(one.clone()))
        .collect()
}

/// "a; b", "a, then b" and "1. a 2. b" are several tasks.
fn split_parts(task: &str) -> Vec<String> {
    let by = |rule: &str, flags: &str| -> Vec<String> {
        let parts = jarvis_base::pattern::Pattern::fixed(rule, flags).split(task);
        parts.into_iter().flatten().map(str::to_owned).collect()
    };
    let numbered: Vec<String> = by(r"\s*(?:^|\s)\d+[.)]\s+", "")
        .iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect();
    if numbered.len() >= 2 {
        return numbered;
    }
    by(r"\s*(?:;|\bthen\b|\balso\b)\s*", "i")
        .iter()
        .map(|part| replaced!(part, r"^[,\s]+|[,\s]+$", "g", ""))
        .filter(|part| part.len() > 3)
        .collect()
}

/// In one line, and not longer than this.
fn line(text: &str, most: usize) -> String {
    first(&replaced!(text, r"\s+", "g", " "), most).to_owned()
}

/// What a call failed with, as the owner sees it among the limitations.
fn how_it_failed(tool: &str, outcome: &Outcome) -> String {
    let code = outcome.code();
    let output = if outcome.output.is_empty() {
        if code.is_empty() { "failed" } else { code }
    } else {
        &outcome.output
    };
    let more = if code.is_empty() || code == outcome.output {
        String::new()
    } else {
        format!(" ({code})")
    };
    format!("{tool}: {}{more}", first(output, 160))
}

/// Whether a text of a tool says itself that there is nothing.
fn says_nothing(text: &str) -> bool {
    hits!(r"^\s*(Error|No results)", "i", text)
}

/// A specialist's name for a sentence.
pub(crate) fn spoken(role: &str) -> Option<&'static str> {
    SPECIALISTS.iter().find(|one| one.role == role).map(Role::spoken)
}
