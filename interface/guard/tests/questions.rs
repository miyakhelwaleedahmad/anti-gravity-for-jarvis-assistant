//! Questions, answers and what a yes covers, held against questions.jsonl,
//! answers.jsonl and covered.jsonl.

mod recording;

use jarvis_base::settings::Settings;
use jarvis_guard::permit::{covers, same};
use jarvis_guard::question::{About, AgentIds, Goal, Heard, Question, Source, Undo, VoiceLimit, heard, shown_parts};
use serde_json::{Value, json};

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or("")
}

fn question(input: &Value) -> Question {
    let ids = |v: &Value, names: [&str; 3]| names.map(|n| text(v, n).to_owned());
    Question::new(About {
        tool: input["tool"].as_str(),
        action: input["action"].as_str(),
        title: input["title"].as_str(),
        target: text(input, "target"),
        request: text(input, "request"),
        reason: text(input, "reason"),
        // As the old brain rounds what is no level.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        risk: input["risk"].as_f64().unwrap().round().clamp(0.0, 4.0) as u8,
        risk_detail: text(input, "riskDetail"),
        args: None,
        caller: None,
        effect: text(input, "effect"),
        undo: match text(input, "reversible") {
            "yes" => Undo::Yes,
            "partial" => Undo::Partial,
            "no" => Undo::No,
            _ => Undo::Unknown,
        },
        source: if text(input, "source") == "voice" {
            Source::Voice
        } else {
            Source::Cli
        },
        agent: input["agent"].as_str(),
        agent_ids: input.get("agentIds").map(|v| {
            let [agent, task, root_task] = ids(v, ["agentId", "taskId", "rootTaskId"]);
            AgentIds { agent, task, root_task }
        }),
        goal: input.get("goal").map(|v| {
            let [id, task, title] = ids(v, ["goalId", "goalTaskId", "title"]);
            Goal { id, task, title }
        }),
    })
}

/// The code stands in the shown question only.
fn code(shown: &str) -> Option<String> {
    let at = shown.find("Type APPROVE ")? + "Type APPROVE ".len();
    shown
        .get(at..at + 4)
        .filter(|c| c.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(str::to_owned)
}

#[test]
fn every_question_is_asked_as_before() {
    let usual = VoiceLimit::of(&Settings::default());
    recording::hold("questions.jsonl", 31, |input| {
        let q = question(input);
        let shown = q.shown(60, usual);
        let code = code(&shown).filter(|_| q.is_strong());
        let hide = |s: &str| {
            let s = s.replace(&q.id, "<id>");
            code.as_ref().map_or(s.clone(), |c| s.replace(c, "<code>"))
        };
        let mut asked = json!({
            "action": q.action, "why": q.why, "target": q.target, "expectedEffect": q.effect, "risk": q.risk,
            "reversibility": q.undo.word(), "source": q.source, "strong": q.is_strong(),
        });
        let ids = q.agent_ids.clone().unwrap_or_default();
        let goal = q.goal.clone().unwrap_or_default();
        for (name, value) in [
            ("tool", q.tool.clone()),
            ("riskDetail", q.risk_detail.clone()),
            ("agent", q.agent.clone()),
            ("agentId", Some(ids.agent)),
            ("taskId", Some(ids.task)),
            ("rootTaskId", Some(ids.root_task)),
            ("goalId", Some(goal.id)),
            ("goalTaskId", Some(goal.task)),
            ("goalTitle", Some(goal.title)),
        ] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                asked[name] = value.into();
            }
        }
        let typed = [
            "approve",
            "APPROVE",
            " yes ",
            "Yes",
            "confirm",
            "y",
            "ok",
            "",
            "no",
            "approve it",
            "APPROVE <code>",
            "approve  <code>",
            "approve <CODE>x",
            "<code>",
            "approve abcd",
        ];
        let with_code = |t: &str| {
            let code = code.as_deref().unwrap_or("NONE");
            t.replacen("<code>", code, 1).replacen("<CODE>", code, 1)
        };
        let limit = |max: &str| VoiceLimit::of(&Settings::of([("JARVIS_VOICE_APPROVAL_MAX_RISK", max)]));
        let limits = ["0", "1", "2", "3", "4", "x", ""];
        let by_voice: Vec<_> = limits.iter().filter(|max| limit(max).may_approve(&q)).collect();
        let by_hand: Vec<_> = typed.iter().filter(|t| q.is_approved_by(&with_code(t))).collect();
        json!({
            "asked": asked, "hasCode": code.is_some(), "shown": hide(&shown), "said": hide(&q.said(usual)),
            "voiceMayApprove": by_voice, "typedApproves": by_hand,
            "parts": shown_parts(&q.target).map(|(start, end)| json!({"start": start, "end": end})),
        })
    });
}

#[test]
fn every_answer_is_read_as_before() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/recordings/answers.jsonl");
    let mut cases = 0;
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let Some(said) = case["in"].as_str() else { continue };
        cases += 1;
        let now = match heard(said) {
            Heard::Yes => "approve",
            Heard::No => "deny",
            Heard::Other => "other",
        };
        assert_eq!(now, case["out"], "{said:?}");
    }
    assert!(cases > 60, "only {cases} answers were read");
}

#[test]
fn a_yes_covers_what_it_covered_before() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/recordings/covered.jsonl");
    let mut cases = 0;
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        cases += 1;
        let approved = &case["in"]["approved"];
        let args = approved["args"].as_object().unwrap();
        let now = if let Some(again) = case["in"].get("again") {
            again["tool"] == approved["tool"] && same(args, again["args"].as_object().unwrap())
        } else {
            let asked = &case["in"]["request"];
            // A tool's own question, and a second one, are looked at in gate.rs.
            if asked.get("tool").is_some() || approved.get("nestedAnswered").is_some() {
                continue;
            }
            covers(args, approved["target"].as_str(), text(asked, "target"))
        };
        assert_eq!(json!(now), case["out"], "{}", case["in"]);
    }
    assert_eq!(cases, 22);
}
