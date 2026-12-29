//! Numbers and logs (`behaviors/data.ts`). What is plain arithmetic is
//! calculated exactly and no model is asked; other parts go to helpers beside
//! each other.

use jarvis_base::numbers::number;
use jarvis_base::pattern::Pattern;
use jarvis_base::text::first;
use jarvis_base::{hits, replaced};
use serde_json::{Value, json};

use super::tools::{of_data, run, work};
use super::{Job, said, split_parts};
use crate::board::Finding;
use crate::crew::{Made, State, Trouble, Wanted};
use crate::roles::DATA_PART;
use crate::split::{Part, Way};

/// "What is 15% of 240?" is 15/100*240.
fn arithmetic(task: &str) -> Option<String> {
    let mut t = task.to_lowercase();
    for (rule, with) in [
        (
            r"^(please\s+)?(calculate|compute|work out|evaluate|what(?:'s| is)|how much is)\s*",
            "",
        ),
        (r"[?!.]+\s*$", ""),
        (r"(\d+(?:\.\d+)?)\s*%\s*of\s*", "$1/100*"),
        (r"\btimes\b|\bmultiplied by\b", "*"),
        (r"\bdivided by\b", "/"),
        (r"\bplus\b", "+"),
        (r"\bminus\b", "-"),
        (r"\bsquare root of\s*(\d+(?:\.\d+)?)", "sqrt($1)"),
        (r"\bto the power of\b", "^"),
    ] {
        t = Pattern::fixed(rule, "g").replace(&t, with);
    }
    let t = t.trim();
    if !hits!(r"\d", t) || !hits!(r"[-+*/%^()]|sqrt|pow|log|ln|exp", t) {
        return None;
    }
    let t = replaced!(t, r"\s+", "g", " ");
    let without = replaced!(
        &t,
        r"\b(sqrt|abs|round|floor|ceil|min|max|pow|exp|ln|log2?|sin|cos|tan|pi|e)\b",
        "g",
        ""
    );
    (hits!(r"^[\d\s.+\-*/%^(),a-z×÷]+$", &t) && !hits!("[a-z]{2,}", &without)).then_some(t)
}

/// "The average of 3, 5 and 8": the numbers, when it asks for something about them.
fn listed(task: &str) -> Option<Vec<f64>> {
    if !hits!(
        r"\b(average|mean|median|sum|total|statistics|stats|standard deviation|std ?dev|min(?:imum)?|max(?:imum)?)\b",
        "i",
        task
    ) {
        return None;
    }
    let one = Pattern::fixed(r"-?\d+(?:\.\d+)?", "g");
    let numbers: Vec<f64> = one.all(task).map(|hit| number(hit.text(0))).collect();
    (numbers.len() >= 2).then_some(numbers)
}

/// The exact answer. `None`: it takes more than arithmetic.
async fn exact(job: &Job, task: &str) -> Result<Option<Made>, Trouble> {
    let (args, expression) = match (listed(task), arithmetic(task)) {
        (Some(numbers), _) => {
            let numbers: Vec<String> = numbers.iter().map(f64::to_string).collect();
            (json!({"action": "stats", "numbers": numbers.join(",")}), None)
        }
        (None, Some(expression)) => (
            json!({"action": "calculate", "expression": expression}),
            Some(expression),
        ),
        (None, None) => return Ok(None),
    };
    let action = args["action"].as_str().unwrap_or_default().to_owned();
    job.progress(&format!("using data_tools {action}"));
    let outcome = job.call("data_tools", args).await?;
    let data: Value = serde_json::from_str(&outcome.output).unwrap_or(json!({}));
    if !outcome.success || data["success"] == false {
        let code = outcome.code();
        let otherwise = if code.is_empty() { &outcome.output } else { code };
        let why = said(&data["error"], otherwise);
        let made = Made::new(format!("I could not calculate that: {}", first(&why, 160)), 0.2);
        return Ok(Some(made.but(vec![format!("data_tools {action} failed")])));
    }
    let of = |name: &str| said(&data[name], "undefined");
    let summary = match expression {
        Some(expression) => format!("{expression} = {}", of("result")),
        None => format!(
            "count {}, sum {}, mean {}, median {}, min {}, max {}, standard deviation {}",
            of("count"),
            of("sum"),
            of("mean"),
            of("median"),
            of("min"),
            of("max"),
            of("stdDev")
        ),
    };
    job.found(Finding::new(&summary, 0.95, "calculation").with(data.clone()));
    Ok(Some(Made::new(summary, 0.95).with(data)))
}

/// One part of an analysis.
pub(super) async fn part(job: &Job) -> Result<Made, Trouble> {
    match exact(job, &job.description()).await? {
        Some(made) => Ok(made),
        None => work(job, &of_data()).await,
    }
}

async fn own(job: &Job, task: &str) -> Result<Made, Trouble> {
    if let Some(made) = exact(job, task).await? {
        return Ok(made);
    }
    let looped = run(job, task, &of_data()).await?;
    let mut limitations: Vec<String> = looped.note.iter().map(|note| format!("Model: {note}.")).collect();
    limitations.extend(
        looped
            .failures
            .iter()
            .map(|failure| format!("Tool refused or failed: {failure}")),
    );
    Ok(if looped.answer.is_empty() {
        let why = looped.note.map(|note| format!(": {note}")).unwrap_or_default();
        Made::new(format!("not done{why}"), 0.2)
    } else {
        Made::new(looped.answer, 0.6)
    }
    .but(limitations))
}

/// One line of the answer.
struct Row {
    status: State,
    summary: String,
    why: String,
    sure: f64,
    limitations: Vec<String>,
    data: Value,
    agent: String,
}

pub(super) async fn specialist(job: &Job) -> Result<Made, Trouble> {
    let parts = split_parts(&job.description());
    if parts.len() < 2 {
        return part(job).await;
    }
    let is_exact: Vec<bool> = parts
        .iter()
        .map(|part| listed(part).is_some() || arithmetic(part).is_some())
        .collect();
    let list: Vec<Part> = parts
        .iter()
        .zip(&is_exact)
        .map(|(part, exact)| Part {
            description: part.clone(),
            role: DATA_PART.into(),
            estimated_units: if *exact { 1 } else { 3 },
            ..Part::default()
        })
        .collect();
    let decision = job.decide(&list);
    let (mut helpers, mut limitations) = (Vec::new(), Vec::new());
    if decision.decision == Way::Spawn {
        for step in &decision.plan {
            if step.action != Way::Spawn || is_exact[step.index] {
                continue;
            }
            let why = "independent analysis, run in parallel";
            match job.help(Wanted::new(DATA_PART, parts[step.index].clone(), why)) {
                Ok(helper) => helpers.push((step.index, helper)),
                Err(refused) => limitations.push(refused.reasons.join("; ")),
            }
        }
    }
    // While they work, it does the rest itself.
    let mut rows: Vec<Option<Row>> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if helpers.iter().any(|(at, _)| *at == i) {
            rows.push(None);
            continue;
        }
        let made = own(job, part).await?;
        rows.push(Some(Row {
            status: State::Completed,
            summary: made.summary,
            why: String::new(),
            sure: made.confidence,
            limitations: made.limitations,
            data: Value::Null,
            agent: job.agent(),
        }));
    }
    let here = rows.iter().flatten().count();
    let list: Vec<_> = helpers.iter().map(|(_, helper)| helper.clone()).collect();
    for ((i, _), done) in helpers.iter().zip(job.wait(&list).await) {
        rows[*i] = Some(Row {
            status: done.status,
            summary: done.summary.clone(),
            why: done.why().to_owned(),
            sure: done.confidence,
            limitations: done.limitations.clone(),
            data: Value::Object(done.data.clone()),
            agent: done.agent_id.clone(),
        });
    }
    let rows: Vec<Row> = rows.into_iter().flatten().collect();
    let lines: Vec<String> = rows
        .iter()
        .zip(&parts)
        .enumerate()
        .map(|(i, (row, part))| {
            let said = match (row.status == State::Completed, row.why.is_empty()) {
                (true, _) => row.summary.clone(),
                (false, true) => format!("not done ({})", row.status.low()),
                (false, false) => format!("not done ({}: {})", row.status.low(), row.why),
            };
            format!("{}. {part}: {said}", i + 1)
        })
        .collect();
    let good: Vec<f64> = rows
        .iter()
        .filter(|row| row.status == State::Completed)
        .map(|row| row.sure)
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let share = good.len() as f64 / rows.len() as f64;
    let sure = good.iter().copied().reduce(f64::min).unwrap_or(0.0) * share;
    let missed = rows.iter().filter(|row| row.status != State::Completed);
    limitations.extend(missed.map(|row| format!("{} {}", row.agent, row.status.low())));
    limitations.extend(rows.iter().flat_map(|row| row.limitations.clone()));
    let told: Vec<Value> = rows
        .iter()
        .zip(&parts)
        .map(|(row, part)| {
            let mut told = json!({"part": part, "status": row.status, "summary": row.summary});
            if !row.data.is_null() {
                told["data"] = row.data.clone();
            }
            told
        })
        .collect();
    let made = Made::new(lines.join("\n"), sure).but(limitations);
    Ok(made.with(json!({"parts": told, "workers": helpers.len(), "doneHere": here})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_is_known_from_words() {
        for (task, wanted) in [
            ("What is 15% of 240?", Some("15/100*240")),
            ("calculate (2+3) times 4", Some("(2+3) * 4")),
            ("square root of 16 plus 2", Some("sqrt(16) + 2")),
            ("summarise the errors in yesterday's log", None),
            ("what is 2 + 2 and also delete my files", None),
            ("what is seven", None),
        ] {
            assert_eq!(arithmetic(task).as_deref(), wanted, "{task}");
        }
        assert_eq!(listed("average of 3, -5 and 10.5"), Some(vec![3.0, -5.0, 10.5]));
        assert_eq!(listed("open 3 tabs and 5 windows"), None);
        assert_eq!(listed("the average of 3"), None);
    }
}
