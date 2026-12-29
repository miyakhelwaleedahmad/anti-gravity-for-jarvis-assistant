//! Work with tools that the model chooses, step by step
//! (`behaviors/toolLoop.ts`): browser, PC, code, checks and memory. Without a
//! model a few rules look at what is plainly asked for. Where the model has to
//! answer, no rule does.

use jarvis_base::hits;
use jarvis_base::pattern::Pattern;
use jarvis_base::text::first;
use jarvis_base::untrusted::{RULE, USUAL_LENGTH, untrusted};
use jarvis_models::route::{changes_over_time, plain_name};
use jarvis_models::talk::{Choice, Content, Message, Request, Role as Speaker};
use serde_json::{Value, json};

use super::{Job, causes, ends_the_task, how_it_failed, is_stopped, line, once, research, searched, split_parts};
use crate::board::Finding;
use crate::crew::{Done, Failure, Made, Trouble, Wanted};
use crate::roles::{CHECKING, CODE_READING, DIAGNOSIS, Does, MEMORY_SEARCH, PAGE, PC_LOOK, TEST_RUN};
use crate::scope::parts as entry_parts;
use crate::split::{Part, Way};

const STEPS: usize = 4;

/// A tool for what is plainly asked for: the words, the tool, and whether it searches for them.
struct Plain(&'static str, &'static str, bool);

const BROWSER: &[Plain] = &[
    Plain("tab|browser|chrome|page|site", "browser_state", false),
    Plain("read|text|content|says|article", "browser_read_page", false),
];
const PC: &[Plain] = &[
    Plain("window|app|open|running|program", "windows_overview", false),
    Plain("system|cpu|memory|ram|disk|pc|computer", "system_overview", false),
];
const CODE: &[Plain] = &[
    Plain("git|branch|commit|change|diff", "git_overview", false),
    Plain("project|build|server|script|code", "dev_status", false),
];
const CHECKS: &[Plain] = &[
    Plain("test|build|check|script|lint", "dev_status", false),
    Plain("fail|error|crash|broken", "diagnose_app", false),
];
const TROUBLE: &[Plain] = &[
    Plain(".*", "diagnose_app", false),
    Plain("system|cpu|memory|ram|disk|slow", "system_overview", false),
];
const REMEMBERED: &[Plain] = &[
    Plain(".*", "search_memory", true),
    Plain("document|file|notes|pdf", "search_documents", true),
];

/// How one kind of agent works.
pub(super) struct Style {
    purpose: &'static str,
    /// For parts that do not need each other.
    helper: Option<&'static str>,
    rules: Vec<&'static [Plain]>,
}

fn style(purpose: &'static str, helper: Option<&'static str>, rules: &[&'static [Plain]]) -> Style {
    Style {
        purpose,
        helper,
        rules: rules.to_vec(),
    }
}

const PC_PURPOSE: &str = "You are the Desktop & System Operations Agent: you observe and operate the user's Windows PC \
                          and verify each outcome.";

pub(super) fn of_memory(is_specialist: bool) -> Style {
    if is_specialist {
        style(
            "You are the Memory & Personalization Agent: you search what JARVIS remembers and the user's documents, and \
             keep only durable facts the user asks to keep. Never store temporary task details.",
            Some(MEMORY_SEARCH),
            &[REMEMBERED],
        )
    } else {
        style(
            "You search JARVIS's memory or the user's documents for one thing and report what you found.",
            None,
            &[REMEMBERED],
        )
    }
}

pub(super) fn of_data() -> Style {
    style(
        "You are the Data & Problem-Solving Agent: exact calculations, statistics, comparisons and log analysis. Use \
         data_tools for every number you report; state assumptions.",
        None,
        &[],
    )
}

pub(super) async fn usual(job: &Job) -> Result<Made, Trouble> {
    let way = match job.role.does {
        Does::Browser => style(
            "You are the Browser & Web Operations Agent: you read and navigate the user's Chrome debugging profile and \
             check that each action happened.",
            Some(PAGE),
            &[BROWSER],
        ),
        Does::Page => style(
            "You read one browser page or tab and report what it says.",
            None,
            &[BROWSER],
        ),
        Does::PcLook => style("You inspect one part of the PC's state and report it.", None, &[PC]),
        Does::CodeReading => style("You read one part of the code and explain it.", None, &[CODE]),
        Does::Diagnosis => style(
            "You find out why one thing on the PC is not working and report the cause and the proposed repair. You \
             change nothing.",
            None,
            &[TROUBLE],
        ),
        _ => style(
            "You run one check or test of the project and report the result.",
            None,
            &[CHECKS],
        ),
    };
    work(job, &way).await
}

/// "Why is it not working" goes to those who look for faults.
pub(super) async fn pc(job: &Job) -> Result<Made, Trouble> {
    let is_broken = hits!(
        r"\b(diagnos\w*|not working|crash\w*|broken|fails?|failing|error|slow|hang\w*|frozen|why)\b",
        "i",
        &job.description()
    );
    let way = if is_broken {
        style(PC_PURPOSE, Some(DIAGNOSIS), &[TROUBLE, PC])
    } else {
        style(PC_PURPOSE, Some(PC_LOOK), &[PC])
    };
    work(job, &way).await
}

/// Finding GitHub projects is research; everything else is work with the tools.
pub(super) async fn coding(job: &Job) -> Result<Made, Trouble> {
    let task = job.description();
    let is_search = hits!(
        r"\b(find|search|best|compare|recommend|alternatives?|which)\b",
        "i",
        &task
    ) && hits!(
        r"\b(git ?hub|repositor(?:y|ies)|repos|librar(?:y|ies)|projects?|packages?|frameworks?)\b",
        "i",
        &task
    );
    if is_search {
        return research::github(job).await;
    }
    let way = style(
        "You are the Software Engineering & Code Execution Agent: you read, explain, test and (with approval) change \
         code in the user's project, and handle git and GitHub. Report changed files and test results exactly.",
        Some(CODE_READING),
        &[CODE],
    );
    work(job, &way).await
}

pub(super) async fn checking(job: &Job) -> Result<Made, Trouble> {
    let way = style(
        "You are the Verification, Security & Reliability Agent: you check other agents' results and the project's \
         tests separately and report defects; you never change anything.",
        Some(TEST_RUN),
        &[CHECKS],
    );
    work(job, &way).await
}

// ── Checking by another model ────────────────────────────────────────────────

/// Whether what is checked here was written by another model.
struct Gate {
    required: bool,
    independent: bool,
    reason: String,
    /// The one the code is written with, by its plain name.
    writer: String,
}

fn not_independent(why: impl Into<String>, unnamed: bool) -> Trouble {
    Trouble::NotIndependent {
        why: why.into(),
        unnamed,
    }
}

/// `None`: this is no checking. When another model has to check and none can, nobody checks.
fn gate(job: &Job) -> Result<Option<Gate>, Trouble> {
    if !job.crew.is_checking(&job.root) {
        return Ok(None);
    }
    let routes = job.crew.routes();
    let between = routes.independence();
    let required = routes.checking_must_differ();
    if required && !between.independent {
        let why = between
            .reason
            .strip_prefix("not independent: ")
            .unwrap_or(&between.reason);
        return Err(not_independent(why, false));
    }
    Ok(Some(Gate {
        required,
        independent: between.independent,
        writer: plain_name(&between.coding_target.model),
        reason: between.reason,
    }))
}

/// The model that answered must be known, and another one than the writer.
fn check_who_answered(gate: &Gate, served: Option<&str>) -> Result<(), Trouble> {
    if !gate.required {
        return Ok(());
    }
    let Some(served) = served else {
        let why = "the provider did not report which model answered QA, so its independence cannot be confirmed";
        return Err(not_independent(why, true));
    };
    if changes_over_time(served) {
        let why = format!("QA was answered by {served}, a floating alias whose model is not known");
        return Err(not_independent(why, true));
    }
    if plain_name(served) == gate.writer {
        let why = format!("QA was answered by {served}, a model coding may also use");
        return Err(not_independent(why, false));
    }
    Ok(())
}

fn independence(gate: &Gate, served: &[String]) -> Value {
    let models = once(served.iter().cloned());
    let (status, reason) = match (gate.required, models.is_empty(), gate.independent) {
        (true, false, _) => {
            let why = format!("{}; every reply reported a model coding does not use", gate.reason);
            ("independent", why)
        }
        (true, true, _) => ("unknown", "no model reply to confirm".into()),
        (false, _, independent) => {
            let why = format!(
                "independence not required (JARVIS_QA_REQUIRE_INDEPENDENT), so not enforced: {}",
                gate.reason
            );
            (if independent { "unknown" } else { "not_independent" }, why)
        }
    };
    json!({"status": status, "required": gate.required, "qaModels": models, "reason": reason})
}

/// Independent only when each part was.
fn of_all(gate: &Gate, parts: &[Value]) -> Value {
    let status = |part: &Value| part["status"].as_str().unwrap_or("unknown").to_owned();
    let all: Vec<String> = parts.iter().map(status).collect();
    let is = |word: &str| all.iter().any(|one| one == word);
    let status = if is("not_independent") {
        "not_independent"
    } else if gate.required && !all.is_empty() && all.iter().all(|one| one == "independent") {
        "independent"
    } else {
        "unknown"
    };
    let models = parts
        .iter()
        .flat_map(|part| part["qaModels"].as_array().into_iter().flatten());
    let models = once(models.filter_map(Value::as_str).map(str::to_owned));
    let said = if all.is_empty() { "none".into() } else { all.join(", ") };
    json!({
        "status": status, "required": gate.required, "qaModels": models,
        "reason": format!("{} part(s): {said}", all.len()),
    })
}

// ── The loop ─────────────────────────────────────────────────────────────────

/// What the loop came to.
#[derive(Default)]
pub(super) struct Looped {
    pub answer: String,
    calls: usize,
    pub failures: Vec<String>,
    /// Why it is not the model's own last word.
    pub note: Option<String>,
    by_model: bool,
    served: Vec<String>,
    gate: Option<Gate>,
}

/// The model has to answer: it checks, or the owner chose it for this.
fn needs_model(job: &Job) -> bool {
    job.role.role == CHECKING || job.crew.strict(&job.root).is_some()
}

/// The trouble a task ends with.
fn failure(job: &Job, trouble: Trouble) -> Trouble {
    if matches!(trouble, Trouble::Spent { .. }) || ends_the_task(&trouble) {
        return trouble;
    }
    let who = if job.role.role == CHECKING { "QA" } else { job.role.role };
    Trouble::NoModel(format!(
        "The {who} agent's model was not available, so nothing was checked: {trouble}"
    ))
}

fn empty_answer(job: &Job, calls: usize) -> Trouble {
    let after = if calls > 0 {
        format!(" after {calls} tool call(s)")
    } else {
        String::new()
    };
    Trouble::NoModel(if job.role.role == CHECKING {
        format!("The QA agent's model returned an empty answer{after}, so nothing was checked.")
    } else {
        format!(
            "The {} agent's configured model returned an empty answer{after}; keyword rules are not used in its place.",
            job.role.role
        )
    })
}

pub(super) async fn run(job: &Job, task: &str, way: &Style) -> Result<Looped, Trouble> {
    let mut looped = Looped {
        gate: gate(job)?,
        ..Looped::default()
    };
    let allowed = job.crew.scope(&job.root, &job.task).tools;
    let names = once(allowed.iter().map(|entry| entry_parts(entry).0.to_owned()));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let tools = job.crew.tools().offered(&names);
    let actions: Vec<&str> = allowed
        .iter()
        .map(String::as_str)
        .filter(|entry| entry.contains(':'))
        .collect();
    let only = if actions.is_empty() {
        String::new()
    } else {
        format!(
            "For tools with an \"action\" argument you may use only: {}. ",
            actions.join(", ")
        )
    };
    let system = format!(
        "{}\nYou are an agent inside JARVIS. Use only the tools offered. {only}A tool may need the user's approval; if \
         it is refused, say so and do not retry it. Finish with a short factual answer for your parent agent.\n{RULE}",
        way.purpose
    );
    let input = job.input();
    let context = if input.is_empty() {
        String::new()
    } else {
        format!("\nContext: {}", first(&Value::Object(input).to_string(), 1_500))
    };
    let mut messages = vec![
        Message::new(Speaker::System, system),
        Message::new(Speaker::User, format!("{task}{context}")),
    ];
    for step in 0..STEPS {
        let request = Request {
            messages: messages.clone(),
            tool_choice: (!tools.is_empty()).then_some(Choice::Auto),
            tools: tools.clone(),
            max_tokens: Some(700),
            ..Request::default()
        };
        let reply = match job.ask(request).await {
            Ok(reply) => reply,
            Err(trouble) if is_stopped(&trouble) => return Err(trouble),
            Err(trouble) => {
                let is_spent = matches!(trouble, Trouble::Spent { .. });
                if ends_the_task(&trouble) || job.role.role == CHECKING || (is_spent && needs_model(job)) {
                    return Err(failure(job, trouble));
                }
                let why = if is_spent {
                    "the model-call budget was used up".to_owned()
                } else {
                    format!("the model was not available ({})", first(&trouble.to_string(), 300))
                };
                if step > 0 {
                    looped.answer = format!("Stopped before a final answer: {why}");
                }
                looped.note = Some(why);
                return Ok(looped);
            }
        };
        if let Some(gate) = &looped.gate {
            check_who_answered(gate, reply.model.as_deref())?;
            looped.served.extend(reply.model.clone());
        }
        if reply.tool_calls.is_empty() {
            let answer = jarvis_base::numbers::trim(&reply.content);
            if answer.is_empty() && needs_model(job) {
                return Err(empty_answer(job, looped.calls));
            }
            looped.answer = answer.to_owned();
            looped.by_model = true;
            return Ok(looped);
        }
        messages.push(Message {
            tool_calls: reply.tool_calls.clone(),
            ..Message::new(Speaker::Assistant, reply.content)
        });
        for call in reply.tool_calls {
            let name = call.function.name;
            let args = serde_json::from_str(&call.function.arguments).unwrap_or(json!({}));
            job.progress(&format!("using {name}"));
            let outcome = job.call(&name, args).await?;
            looped.calls += 1;
            let said = if outcome.success {
                note_result(job, &name, &outcome.output, 0.6);
                outcome.output
            } else {
                looped.failures.push(how_it_failed(&name, &outcome));
                format!("FAILED: {}", outcome.output)
            };
            messages.push(Message {
                role: Speaker::Tool,
                content: Content::Text(untrusted(&format!("tool:{name}"), &said, USUAL_LENGTH)),
                tool_calls: Vec::new(),
                tool_call_id: Some(call.id),
                name: Some(name),
            });
        }
    }
    looped.answer = "Stopped after the step limit.".into();
    looped.note = Some(STEP_LIMIT.into());
    Ok(looped)
}

/// A limitation of a specialist that had to stop before it was done.
pub(crate) const STEP_LIMIT: &str = "the step limit was reached";

fn note_result(job: &Job, tool: &str, output: &str, sure: f64) {
    let finding = Finding::new(format!("{tool}: {}", line(output, 300)), sure, "tool-result");
    job.found(finding.with(json!({ "tool": tool })));
}

/// The answer of the rules, how many calls it took, and what failed.
async fn by_rules(job: &Job, task: &str, way: &Style) -> Result<(String, usize, Vec<String>), Trouble> {
    let allowed = job.crew.scope(&job.root, &job.task).tools;
    let has =
        |tool: &str| allowed.iter().any(|entry| entry_parts(entry).0 == tool) && job.crew.tools().about(tool).is_some();
    let chosen: Vec<&Plain> = way
        .rules
        .iter()
        .flat_map(|rules| rules.iter())
        .filter(|Plain(words, tool, _)| Pattern::fixed(words, "i").hits(task) && has(tool))
        .take(2)
        .collect();
    let (mut said, mut failures) = (Vec::new(), Vec::new());
    for Plain(_, tool, searches) in &chosen {
        job.progress(&format!("using {tool}"));
        let args = if *searches {
            json!({"query": searched(task, 6)})
        } else {
            json!({})
        };
        let outcome = job.call(tool, args).await?;
        if outcome.success {
            said.push(format!("{tool}: {}", line(&outcome.output, 600)));
            note_result(job, tool, &outcome.output, 0.5);
        } else {
            failures.push(how_it_failed(tool, &outcome));
        }
    }
    let answer = if said.is_empty() {
        "No rule matched a tool for this request without the model.".into()
    } else {
        said.join("\n")
    };
    Ok((answer, chosen.len(), failures))
}

/// Who answered: the model, a model that did not come to its end, or the rules.
fn answered_by(done: &Done) -> &str {
    done.data.get("answeredBy").and_then(Value::as_str).unwrap_or_default()
}

fn answered(done: &Done) -> bool {
    done.is_good() && answered_by(done) == "model"
}

pub(super) async fn work(job: &Job, way: &Style) -> Result<Made, Trouble> {
    let task = job.description();
    if let Some(helper) = way.helper {
        let parts = split_parts(&task);
        if parts.len() >= 2 {
            let list: Vec<Part> = parts
                .iter()
                .map(|part| Part {
                    description: part.clone(),
                    role: helper.into(),
                    estimated_units: 2,
                    ..Part::default()
                })
                .collect();
            let decision = job.decide(&list);
            if decision.decision == Way::Spawn {
                return in_parts(job, way, helper, &parts, &decision.plan).await;
            }
        }
    }
    let mut limitations = Vec::new();
    let mut looped = run(job, &task, way).await?;
    let mut by = if looped.by_model { "model" } else { "model_incomplete" };
    if let Some(note) = &looped.note {
        let rules = if looped.calls > 0 {
            ""
        } else {
            "; keyword rules were used"
        };
        limitations.push(format!("Model: {note}{rules}."));
    }
    if looped.answer.is_empty() && looped.calls == 0 {
        (looped.answer, looped.calls, looped.failures) = by_rules(job, &task, way).await?;
        by = "keyword_rules";
    }
    limitations.extend(
        looped
            .failures
            .iter()
            .map(|failure| format!("Tool refused or failed: {failure}")),
    );
    let sure = match (looped.calls > 0, looped.failures.is_empty()) {
        // It was not done yet.
        _ if looped.note.as_deref() == Some(STEP_LIMIT) => 0.3,
        (true, true) => 0.7,
        (true, false) => 0.5,
        (false, _) => 0.3,
    };
    let answer = if looped.answer.is_empty() {
        "No answer."
    } else {
        &looped.answer
    };
    let mut made = Made::new(answer, sure).but(limitations).with(json!({
        "toolCalls": looped.calls, "modelUsed": by != "keyword_rules", "answeredBy": by,
    }));
    if let Some(gate) = &looped.gate {
        made = made.with(json!({ "independence": independence(gate, &looped.served) }));
    }
    Ok(made)
}

async fn in_parts(
    job: &Job,
    way: &Style,
    helper: &'static str,
    parts: &[String],
    plan: &[crate::split::Step],
) -> Result<Made, Trouble> {
    // Also who only hands on needs another model for checking.
    let gate = gate(job)?;
    let (mut helpers, mut own, mut limitations) = (Vec::new(), Vec::new(), Vec::new());
    for step in plan {
        let part = &parts[step.index];
        if step.action != Way::Spawn {
            own.push(part);
            continue;
        }
        match job.help(Wanted::new(helper, part.clone(), "independent part of the request")) {
            Ok(helper) => helpers.push(helper),
            Err(refused) => {
                own.push(part);
                limitations.push(refused.reasons.join("; "));
            }
        }
    }
    let (mut answers, mut own_by_model, mut independent) = (Vec::new(), true, Vec::new());
    for part in own {
        let looped = run(job, part, way).await?;
        own_by_model &= looped.by_model;
        if let Some(gate) = &looped.gate {
            independent.push(independence(gate, &looped.served));
        }
        answers.push(looped.answer);
    }
    let done = job.wait(&helpers).await;
    let missed: Vec<&Done> = done.iter().map(|done| &**done).filter(|done| !answered(done)).collect();
    if needs_model(job) && (!missed.is_empty() || !own_by_model) {
        return Err(not_all(job, &missed, own_by_model));
    }
    for one in done.iter().filter(|one| !one.is_good()) {
        limitations.push(format!("{}: {} — {}", one.agent_id, one.status.low(), one.why()));
    }
    limitations.extend(done.iter().flat_map(|one| one.limitations.clone()));
    let all: Vec<String> = done.iter().map(|one| one.summary.clone()).chain(answers).collect();
    let all: Vec<String> = all.into_iter().filter(|one| !one.is_empty()).collect();
    let answer = if all.is_empty() {
        "The parts produced no answer.".into()
    } else {
        all.join("\n")
    };
    let is_whole = own_by_model && missed.is_empty();
    let sure = if done.iter().all(|one| one.is_good()) { 0.7 } else { 0.4 };
    let mut made = Made::new(answer, sure).but(limitations).with(json!({
        "modelUsed": is_whole, "answeredBy": if is_whole { "model" } else { "model_incomplete" },
    }));
    if let Some(gate) = gate {
        let mut of: Vec<Value> = done
            .iter()
            .map(|one| one.data.get("independence").cloned().unwrap_or_default())
            .collect();
        of.append(&mut independent);
        made = made.with(json!({ "independence": of_all(&gate, &of) }));
    }
    Ok(made)
}

/// Where the model has to answer, a part counts only when its model answered it.
fn not_all(job: &Job, missed: &[&Done], own_by_model: bool) -> Trouble {
    let why = |done: &Done| {
        let how = match (done.is_good(), answered_by(done)) {
            (false, _) => format!("{} — {}", done.status.low(), done.why()),
            (true, "keyword_rules") => "answered by keyword rules, not its model".into(),
            (true, "model_incomplete") => "its model did not finish".into(),
            _ => "not answered by its model".into(),
        };
        format!("{} ({}): {how}", done.agent_id, done.role)
    };
    let mut list: Vec<String> = missed.iter().map(|done| why(done)).collect();
    if !own_by_model {
        list.push("a part it did itself: its model did not finish".into());
    }
    let list = list.join("; ");
    let message = if job.role.role == CHECKING {
        format!("QA could not check every part: {list}")
    } else {
        format!(
            "The {} agent could not complete every part with its configured model: {list}",
            job.role.role
        )
    };
    let own = (!own_by_model).then_some(None);
    let causes = causes(missed.iter().map(|done| done.error.as_ref()).chain(own));
    let lead = causes.first().cloned();
    Trouble::Carried(Failure {
        code: lead
            .as_ref()
            .map_or("MODEL_UNAVAILABLE", |cause| &cause.code)
            .to_owned(),
        message,
        budget: lead.and_then(|cause| cause.budget),
        causes: if causes.len() > 1 { causes } else { Vec::new() },
    })
}
