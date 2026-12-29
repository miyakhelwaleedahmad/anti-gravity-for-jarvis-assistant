//! What only somebody inside can try: a wish for a helper that may not be, an
//! end while others still work, and the small rules a whole task seldom shows.

#[path = "../tests/bench/mod.rs"]
mod bench;

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_guard::risk::Args;
use jarvis_models::fault::{ModelFault, Rule, Why};
use serde_json::{Value, json};

use bench::{Place, Script, noon};

use crate::board::{Board, By, Finding, Settled, Source};
use crate::crew::{Begun, Cause, Crew, Order, State, StoppedBy, Trouble, Wanted};
use crate::limits::Spent;
use crate::roles;
use crate::scope::{Scope, may};
use crate::split::{Around, Part, decide};

/// A crew whose models take a minute to answer.
struct Slow(
    #[allow(dead_code, reason = "it is there until the end")] Place,
    Arc<Crew>,
);

fn slow(name: &str, settings: &[(&str, &str)]) -> Slow {
    let place = Place::new(name);
    let script = Script::slow(
        place.registry(),
        json!({"model": [{"says": "Fine."}]}),
        Duration::from_secs(60),
    );
    let crew = Crew::new(Settings::of(settings.iter().copied()), script.clone(), &place.0, noon());
    crew.equip(script);
    Slow(place, crew)
}

impl Slow {
    fn begin(&self, more: Order) -> Begun {
        let order = Order {
            request: "look at the windows".into(),
            specialist: roles::PC.into(),
            ..more
        };
        self.1.begin(order).unwrap()
    }

    /// Why there is no such helper.
    fn refused(&self, root: &str, task: &str, wanted: Wanted) -> (String, String) {
        let refused = self.1.help(root, task, wanted).unwrap_err();
        (refused.code.to_owned(), refused.reasons.join(" | "))
    }
}

fn look_at(what: &str) -> Wanted {
    Wanted::new(roles::PC_LOOK, format!("look at the {what}"), "a part of it")
}

#[tokio::test(start_paused = true)]
async fn a_helper_that_may_not_be_is_refused_with_the_reason() {
    let usual = slow("refused", &[]);
    let begun = usual.begin(Order::default());
    let (root, task) = (begun.root.as_str(), begun.task.as_str());
    for (of, wanted, code, why) in [
        (
            root,
            look_at("disk"),
            "ROLE_NOT_ALLOWED",
            "JARVIS delegates only to specialists",
        ),
        (
            task,
            Wanted::new(roles::BROWSER, "read a page", ""),
            "ROLE_NOT_ALLOWED",
            "only JARVIS delegates to it",
        ),
        (
            task,
            Wanted::new(roles::PAGE, "read a page", ""),
            "ROLE_NOT_ALLOWED",
            "may not create \"browser_page_worker\" (allowed: ",
        ),
        (
            task,
            look_at("windows"),
            "DELEGATES_WHOLE_TASK",
            "the parent must split it",
        ),
        (
            task,
            Wanted::new("cook", "soup", ""),
            "UNKNOWN_ROLE",
            "No agent role \"cook\"",
        ),
        ("task-0", look_at("disk"), "UNKNOWN_ROLE", "No agent role"),
        (
            task,
            Wanted {
                dependencies: vec!["task-0".into()],
                ..look_at("disk")
            },
            "BAD_DEPENDENCY",
            "task-0 is not a task of this root",
        ),
    ] {
        let (is, said) = usual.refused(root, of, wanted);
        assert!(is == code && said.contains(why), "{code}: {is} {said}");
    }
    // A helper of the helper is one too deep.
    let helper = usual.1.help(root, task, look_at("disk")).unwrap();
    let (code, why) = usual.refused(root, &helper.task, look_at("fan"));
    assert!(
        code == "ROLE_NOT_ALLOWED" && why.contains("so it must do the work itself"),
        "{why}"
    );

    usual.1.stop(root, "enough", StoppedBy::User);
    let (code, why) = usual.refused(root, task, look_at("sound"));
    assert!(code == "PARENT_STOPPED" && why.contains("being cancelled"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn the_owners_limits_hold_for_helpers() {
    for (name, code, words) in [
        (
            "JARVIS_AGENT_MAX_CHILDREN",
            "CHILD_LIMIT",
            "already has 1 active children",
        ),
        ("JARVIS_AGENT_MAX_ACTIVE", "ACTIVE_LIMIT", "1 agents are active"),
    ] {
        let few = slow(name, &[(name, "1")]);
        let begun = few.begin(Order::default());
        few.1.help(&begun.root, &begun.task, look_at("disk")).unwrap();
        let (is, why) = few.refused(&begun.root, &begun.task, look_at("fan"));
        assert!(is == code && why.contains(words), "{is} {why}");
    }
    for (name, code) in [
        ("JARVIS_AGENT_MAX_DEPTH", "DEPTH_LIMIT"),
        ("JARVIS_AGENT_MAX_TASK_DEPTH", "TASK_DEPTH_LIMIT"),
    ] {
        let flat = slow(name, &[(name, "1")]);
        let begun = flat.begin(Order::default());
        let (is, why) = flat.refused(&begun.root, &begun.task, look_at("disk"));
        assert!(is == code && why.contains(name), "{is} {why}");
    }
    let once = slow("retries", &[("JARVIS_AGENT_MAX_RETRIES", "1")]);
    let begun = once.begin(Order::default());
    let again = |of: &str| Wanted {
        retry_of: Some(of.to_owned()),
        ..look_at("disk")
    };
    let first = once.1.help(&begun.root, &begun.task, look_at("disk")).unwrap();
    let second = once.1.help(&begun.root, &begun.task, again(&first.task)).unwrap();
    let (code, why) = once.refused(&begun.root, &begun.task, again(&second.task));
    assert!(
        code == "RETRY_LIMIT" && why.contains("this would be attempt 3"),
        "{why}"
    );

    let poor = slow("poor", &[]).1.begin(Order {
        request: "look at the windows".into(),
        specialist: roles::PC.into(),
        budget: Some(Spent::default()),
        ..Order::default()
    });
    assert_eq!(poor.err().unwrap().code, "BUDGET_EXHAUSTED");
}

#[tokio::test(start_paused = true)]
async fn nobody_gets_more_time_or_more_to_spend_than_there_is() {
    let slow = slow("short", &[]);
    let begun = slow.begin(Order {
        within: Some(Duration::from_secs(5)),
        budget: Some(Spent {
            llm_calls: 3,
            tool_calls: u64::MAX,
            tokens: u64::MAX,
        }),
        ..Order::default()
    });
    let helper = slow.1.help(&begun.root, &begun.task, look_at("disk")).unwrap();
    let whole = slow.1.limits.root_budget;
    let (mine, left) = slow
        .1
        .look(&begun.root, |run| {
            let of = |id: &str| run.task(id).unwrap().deadline;
            assert!(of(&helper.task) <= of(&begun.root), "it ends with the whole");
            (of(&begun.root) - bench::NOON, run.left(&begun.root))
        })
        .unwrap();
    assert_eq!(mine, 5_000);
    assert_eq!((left.llm_calls, left.tool_calls), (3, whole.tool_calls));
    // Nor more than the settings allow.
    let long = slow.begin(Order {
        within: Some(Duration::from_secs(1_000_000)),
        ..Order::default()
    });
    let mine = slow
        .1
        .look(&long.root, |run| run.tasks[0].deadline - bench::NOON)
        .unwrap();
    assert_eq!(u128::try_from(mine).unwrap(), slow.1.limits.lifetime().as_millis());
}

#[tokio::test(start_paused = true)]
async fn nobody_goes_on_for_one_who_failed() {
    let slow = slow("alone", &[]);
    let begun = slow.begin(Order::default());
    let helper = slow.1.help(&begun.root, &begun.task, look_at("disk")).unwrap();
    let (root, task) = (begun.root.clone(), begun.task.clone());
    tokio::task::yield_now().await;
    let fault = Trouble::Other("it broke".into()).failure();
    slow.1.finish(&root, &task, State::Failed, None, Some(fault), false);
    let answer = begun.answer().await;
    assert_eq!(answer.status, State::Failed);
    assert!(answer.confidence <= 0.4);
    // When the answer is there, everybody has stopped.
    let (state, why) = slow
        .1
        .look(&root, |run| {
            let helper = run.task(&helper.task).unwrap();
            (helper.status, helper.cancellation.reason.clone())
        })
        .unwrap();
    assert_eq!((state, why.as_str()), (State::Cancelled, "parent failed"));
}

#[test]
fn a_call_is_held_against_the_scope_in_small_letters_and_by_its_risk() {
    let scope = Scope {
        tools: vec!["files:list".into(), "run_command".into()],
        max_risk: 2,
        can_spawn: false,
    };
    let args = |action: &str| -> Args { json!({ "action": action }).as_object().unwrap().clone() };
    assert_eq!(may(&scope, "files", &args("LIST"), || 1), Ok(1));
    assert_eq!(
        may(&scope, "files", &args("delete"), || 1).unwrap_err().0,
        "AGENT_SCOPE_DENIED"
    );
    assert_eq!(may(&scope, "run_command", &Args::new(), || 2), Ok(2));
    let (code, why) = may(&scope, "run_command", &Args::new(), || 3).unwrap_err();
    assert_eq!(code, "AGENT_RISK_DENIED");
    assert_eq!(why, "run_command is risk 3; this agent may make calls up to risk 2");
}

#[test]
fn helpers_do_not_help_when_only_one_may_work() {
    let part = |words: &str| Part {
        description: words.into(),
        role: roles::WEB.into(),
        estimated_units: 2,
        ..Part::default()
    };
    let around = |concurrency: usize| Around {
        own_task: "compare laptops".into(),
        can_spawn: true,
        child_slots_left: 5,
        global_slots_left: 5,
        concurrency,
        llm_calls_left: 10,
        tool_calls_left: 10,
        allowed_child_roles: vec![roles::WEB.into()],
        known_roles: vec![roles::WEB.into()],
        ..Around::default()
    };
    let parts = [part("prices of A"), part("reviews of B")];
    assert!(decide(&parts, &around(2)).questions.parallelism_helps);
    assert!(!decide(&parts, &around(1)).questions.parallelism_helps);
}

fn by(agent: &str) -> By {
    By {
        agent: agent.into(),
        task: String::new(),
        at: 0,
    }
}

#[test]
fn the_board_knows_what_is_the_same() {
    let mut board = Board::default();
    let one = board.source(Source::new("https://www.Example.com/a/?x=1", "A", "web", 0.5), &by("a"));
    let two = board.source(Source::new("http://example.com/a#b", "A", "web", 0.5), &by("b"));
    assert_eq!(one.id, two.id);
    // Found again and again it is surer, and never certain.
    for agent in ["a", "b", "c", "d", "e"] {
        board.finding(Finding::new("Tea is green", 0.9, "x"), &by(agent));
    }
    assert_eq!(board.findings.len(), 1);
    assert!((board.findings[0].confidence - 0.95).abs() < 1e-9);
    // "1,200" and "1200" are one number.
    board.claim("a/b", "stars", "1,200", "s1", 0.9, &by("a"));
    board.claim("a/b", "stars", "1200", "s2", 0.9, &by("b"));
    assert!(board.conflicts.is_empty());
    board.claim("a/b", "stars", "13", "s3", 0.9, &by("c"));
    assert_eq!(board.conflicts[0].status, Settled::Open);
}

#[test]
fn a_model_that_had_to_answer_and_did_not_is_told_as_that() {
    let code = |rule: Rule, why: Why| Trouble::Model(ModelFault::of(why, "x").by(rule)).failure().code;
    assert_eq!(code(Rule::Strict, Why::Server), "MODEL_UNAVAILABLE");
    assert_eq!(code(Rule::WaitedTooLong, Why::Timeout), "MODEL_UNAVAILABLE");
    assert_eq!(code(Rule::Strict, Why::OtherModel), "MODEL_IDENTITY_UNCONFIRMED");
    let plain = Trouble::Model(ModelFault::of(Why::Server, "x"));
    assert_eq!(plain.failure().code, "AGENT_ERROR");
}

#[test]
fn each_cause_is_told_once_and_the_one_to_act_on_first() {
    use crate::crew::Failure;
    let of = |code: &str| Failure {
        code: code.into(),
        message: String::new(),
        budget: None,
        causes: Vec::new(),
    };
    let (spent, gone, other) = (of("BUDGET_EXCEEDED"), of("MODEL_UNAVAILABLE"), of("AGENT_ERROR"));
    let all = [Some(&spent), Some(&gone), Some(&other), None];
    let causes = crate::work::causes(all.into_iter());
    let codes: Vec<&str> = causes.iter().map(|cause: &Cause| cause.code.as_str()).collect();
    assert_eq!(codes, ["MODEL_UNAVAILABLE", "BUDGET_EXCEEDED"]);
}

#[test]
fn what_a_result_is_checked_for() {
    let good = json!({
        "specialistRole": "research_agent", "status": "COMPLETED", "answer": "Take A.", "confidence": 0.7,
        "findings": [{"sourceIds": ["s1"], "confidence": 0.9}], "sources": [{"id": "s1", "url": "https://a.example"}],
        "conflicts": [], "limitations": [],
    });
    let check = |change: Value| {
        let mut given = good.clone();
        for (name, value) in change.as_object().unwrap() {
            given[name] = value.clone();
        }
        crate::work::verify::looked(&given)
    };
    let nothing: Vec<String> = Vec::new();
    assert_eq!(check(json!({})), ("verified", nothing));
    for (change, verdict, name) in [
        (json!({"status": "FAILED"}), "unverified", "finished"),
        (json!({"answer": "Not done: x"}), "issues", "answered"),
        (
            json!({"findings": [{"sourceIds": ["s9"], "confidence": 0.1}]}),
            "issues",
            "citations",
        ),
        (
            json!({"findings": [{"sourceIds": [], "confidence": 0.7}]}),
            "issues",
            "sourced",
        ),
        (
            json!({"conflicts": [{"subject": "a/b", "attribute": "licence", "status": "open"}]}),
            "issues",
            "conflicts",
        ),
        (
            json!({"confidence": 0.8, "findings": [], "sources": []}),
            "issues",
            "confidence",
        ),
        (
            json!({"confidence": 0.8, "limitations": ["Tool refused or failed: x"]}),
            "issues",
            "failures weighed",
        ),
    ] {
        assert_eq!(check(change), (verdict, vec![name.to_owned()]));
    }
    // Rules instead of a model are no failure of a tool, and a lower sureness allows for one.
    for line in ["the model failed; rules were used instead", "Tool refused or failed: x"] {
        let sure = if line.contains("rules") { 0.9 } else { 0.7 };
        let seen = check(json!({"confidence": sure, "limitations": [line]}));
        assert_eq!(seen.0, "verified", "{line}");
    }
    let empty = check(json!({"confidence": 0.7, "findings": [], "sources": []}));
    assert_eq!(empty.0, "verified");
}

/// Ids by their order, without times, and without what is empty.
fn tidy(value: &Value, names: &mut Vec<(String, String)>) -> Value {
    match value {
        Value::Object(all) => {
            let kept = all
                .iter()
                .filter(|(name, one)| !name.ends_with("At") && *name != "at" && !one.is_null());
            kept.map(|(name, one)| (name.clone(), tidy(one, names))).collect()
        }
        // A claim without a source has none, and not one without a name.
        Value::Array(all) => {
            let kept = all.iter().filter(|one| *one != "");
            kept.map(|one| tidy(one, names)).collect()
        }
        Value::String(text) => {
            let is_id = text.len() == 12
                && ["src-", "fnd-", "clm-", "cfl-"]
                    .iter()
                    .any(|kind| text.starts_with(kind));
            if !is_id {
                return value.clone();
            }
            if let Some((_, name)) = names.iter().find(|(id, _)| id == text) {
                return json!(name);
            }
            let kind = &text[..3];
            let n = names.iter().filter(|(_, name)| name.starts_with(kind)).count() + 1;
            names.push((text.clone(), format!("{kind} {n}")));
            json!(format!("{kind} {n}"))
        }
        // One digit less than there is: the sums are made in another order.
        Value::Number(n) => json!((n.as_f64().unwrap() * 1e9).round() / 1e9),
        other => other.clone(),
    }
}

/// What agents write down for each other: held against tests/recordings/research.jsonl.
#[test]
fn the_board_is_the_same_as_before() {
    let recorded = bench::recorded("research.jsonl");
    let mut board = Board::default();
    let mut names = Vec::new();
    let mut old_names = Vec::new();
    let mut n = 0;
    let mut same = |board: &Board, about: &str, told: crate::board::Told, got: Option<Value>| {
        let (_, was) = recorded.iter().find(|(asked, _)| asked == about).unwrap();
        let told: Vec<Value> = told
            .into_iter()
            .map(|(kind, mut data)| {
                data["type"] = kind.into();
                data
            })
            .collect();
        if let Some(got) = got {
            assert_eq!(tidy(&got, &mut names), tidy(&was["got"], &mut old_names), "{about}");
        }
        let told = tidy(&json!(told), &mut names);
        assert_eq!(told, tidy(&was["told"], &mut old_names), "{about}");
        let _ = board;
        n += 1;
    };
    let agent = |agent: &str, task: &str| By {
        task: task.into(),
        ..by(agent)
    };
    let (a, b) = (agent("a", "t1"), agent("b", "t2"));
    let source = |one: &Source, again: bool| Some(json!({"source": one, "duplicate": again}));

    let long = "https://Example.com/a/?utm_source=x#top";
    let one = board.source(Source::new(long, "Test A", "web", 0.9), &a);
    same(&board, "a source", None, source(&one, false));
    let mut better = Source::new("https://example.com/a", "Test A again", "web", 2.0);
    better.metadata.insert("x".into(), json!(1));
    let again = board.source(better, &b);
    same(
        &board,
        "the same address, written another way, better",
        None,
        source(&again, true),
    );
    let poor = board.source(Source::new("", "A forum", "forum", 0.2), &b);
    same(&board, "a poor source", None, source(&poor, false));

    let finding = |text: &str, sure: f64, from: &[&str], tags: &[&str]| Finding {
        source_ids: from.iter().map(|id| (*id).to_owned()).collect(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        ..Finding::new(text, sure, "")
    };
    for (about, new, by, is_known) in [
        (
            "a finding",
            finding(" Laptop A has 16 GB of memory. ", 0.7, &[&one.id], &["memory"]),
            &a,
            false,
        ),
        (
            "the same finding by another agent",
            finding("laptop a has 16 gb of memory", 0.4, &[&poor.id], &[]),
            &b,
            true,
        ),
        (
            "the same finding by the same agent",
            finding("Laptop A has 16 GB of memory", 0.1, &[], &[]),
            &a,
            true,
        ),
    ] {
        let told = board.finding(new, by);
        let got = json!({"finding": board.findings[0], "duplicate": is_known});
        same(&board, about, told, Some(got));
    }

    let told = board.claim("Laptop A", "price", "900", &one.id, 0.9, &a);
    let got = json!({"claim": board.claims[0]});
    same(&board, "a claim", told, Some(got));
    let told = board.claim("laptop a", "Price", " 900 ", "", 0.5, &b);
    let got = json!({"claim": board.claims.last()});
    same(&board, "the same claim", told, Some(got));
    let told = board.claim("Laptop A", "price", "1200", &poor.id, 0.5, &b);
    let got = json!({"claim": board.claims.last(), "conflict": board.conflicts.last()});
    same(&board, "another price", told, Some(got));
    let price = board.conflicts[0].id.clone();
    for about in ["settled by the better source", "settled again"] {
        let told = board.settle(&price, 0.2, false, &a);
        let got = json!(board.conflict(&price));
        same(&board, about, told, Some(got));
    }
    assert_eq!(board.claim("Laptop B", "weight", "1 kg", "", 0.5, &a), None);
    let told = board.claim("Laptop B", "weight", "2 kg", "", 0.5, &b);
    let got = json!({"claim": board.claims.last(), "conflict": board.conflicts.last()});
    same(&board, "two weights", told, Some(got));
    let weight = board.conflicts[1].id.clone();
    for (about, open) in [("nobody knows better, left open", true), ("nobody knows better", false)] {
        let told = board.settle(&weight, 0.2, open, &a);
        let got = json!(board.conflict(&weight));
        same(&board, about, told, Some(got));
    }
    assert_eq!(
        (board.sources.len(), board.findings.len(), board.claims.len()),
        (2, 1, 5)
    );
    // The rest is places (`places`), Jev's settings and the PC in words, each tested where it is.
    assert_eq!((n, recorded.len()), (14, 21));
}
