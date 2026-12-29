//! The four tools about JARVIS itself, through the real list and the real guard.

mod bench;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use bench::Place;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_health::check::{Agents, Before, Service, Waiting, Whole, permission};
use jarvis_health::first::FirstWords;
use jarvis_health::hand::{Checks, Improve, Myself, SelfCheck, SelfRepair, SpeakFirst};
use jarvis_health::heal::{Later, Runs, Voice, Voices, Waits};
use jarvis_health::improve::Improvements;
use jarvis_health::ledger::{Did, Ledger, Part};
use jarvis_health::mirror::Nowhere;
use jarvis_health::own::Own;
use jarvis_health::problems::{Failure, Problems};
use jarvis_tools::Registry;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const NOON: i64 = 1_798_459_200_000;

struct Silent;

impl Voices for Silent {
    fn restart(&self, _: Voice) -> Later<'_, Result<(), String>> {
        Box::pin(async { Err("JARVIS did not start it".into()) })
    }
    fn is_connected(&self, _: Voice) -> bool {
        false
    }
    fn check(&self, _: &str) {}
    fn tell(&self, _: &str) {}
}

struct Me;

impl Myself for Me {
    fn connected(&self) -> Option<Vec<String>> {
        Some(vec!["tts".into()])
    }
    fn permission(&self) -> String {
        permission(1, None)
    }
    fn whole(&self) -> Later<'_, Whole> {
        Box::pin(async {
            Whole {
                services: vec![Service {
                    name: "tools".into(),
                    status: "online".into(),
                    ..Service::default()
                }],
                desktop: Some(Err("it is locked".into())),
                ..Whole::default()
            }
        })
    }
    fn before(&self) -> Option<Before> {
        Some(Before {
            at: NOON,
            state: "EXECUTING".into(),
            ..Before::default()
        })
    }
    fn goals(&self) -> Vec<Waiting> {
        vec![Waiting {
            title: "the news".into(),
            status: "blocked".into(),
            why: None,
        }]
    }
    fn agents(&self) -> Agents {
        Agents::default()
    }
}

struct Bench {
    place: Place,
    problems: Arc<Problems>,
    checks: Arc<Checks>,
    improve: Arc<Improvements>,
    first: Arc<FirstWords>,
    registry: Registry,
}

fn bench(name: &str) -> Bench {
    let place = Place::new(name);
    let clock = Arc::new(AtomicI64::new(NOON));
    let now = Arc::new(move || clock.load(Ordering::SeqCst));
    let settings = Settings::default();
    let problems = Problems::open(place.0.join("repairs"), &place.0, Arc::new(Nowhere), now.clone());
    let ledger = Arc::new(Ledger::default());
    let voices = Arc::new(Silent);
    let runs = Runs::open(problems.clone(), ledger.clone(), voices, &settings, Waits::default());
    let own = Own::new(runs, Arc::new(Nowhere), &settings);
    let checks = Arc::new(Checks {
        own,
        ledger,
        me: Arc::new(Me),
    });
    let mind = place.0.join("mind");
    let improve = Arc::new(Improvements::open(&mind, problems.clone(), |_| true));
    let first = Arc::new(FirstWords::open(&mind, now, TimeZone::UTC));
    let mut registry = place.registry();
    bench::add(&mut registry, "self_check", Arc::new(SelfCheck(checks.clone())));
    bench::add(&mut registry, "self_repair", Arc::new(SelfRepair(checks.clone())));
    bench::add(&mut registry, "improvements", Arc::new(Improve(improve.clone())));
    bench::add(&mut registry, "speak_first", Arc::new(SpeakFirst(first.clone())));
    Bench {
        place,
        problems,
        checks,
        improve,
        first,
        registry,
    }
}

impl Bench {
    async fn says(&self, tool: &str, args: Value, who: &Who) -> (Value, bool) {
        let done = self
            .registry
            .execute(tool, args.as_object().unwrap(), who, &Stop::new())
            .await;
        let told = serde_json::from_str(&done.output).unwrap_or(json!(done.output));
        (told, done.success)
    }

    fn breaks(&self, part: &str) {
        self.problems.note(&Failure {
            part: part.into(),
            message: "it broke".into(),
            pipeline: Part::named(part).map(|part| part.name().to_owned()),
            ..Failure::default()
        });
    }
}

#[tokio::test]
async fn jarvis_looks_at_itself() {
    let bench = bench("look");
    let owner = bench::owner();
    let mut told = Vec::new();
    for mode in ["quick", "full", "report", "stuck"] {
        let (report, ok) = bench.says("self_check", json!({"mode": mode}), &owner).await;
        assert!(ok && report["mode"] == mode, "{report}");
        told.push(report["spoken"].as_str().unwrap().to_owned());
    }
    assert!(
        told[0].starts_with("Self-check: 0 of 5 checks verified, 2 blocked"),
        "{}",
        told[0]
    );
    assert!(
        told[1].contains("1 of 8 checks verified") && told[1].contains("desktop control"),
        "{}",
        told[1]
    );
    assert!(told[2].starts_with("No repair run has been recorded."), "{}", told[2]);
    assert!(told[3].contains("I was executing; no step was running."), "{}", told[3]);
    assert!(told[3].contains("1 background goal is waiting or blocked; the first: the news (blocked)."));
    // Without a word about the mode it is the quick one.
    assert_eq!(bench.says("self_check", json!({}), &owner).await.0["mode"], "quick");
    assert_eq!(
        bench.checks.how(),
        "Not fully well, sir: my wake word is not connected and my hearing is not connected. Say \"check yourself\" \
         for details."
    );
    bench.checks.ledger.note(Did {
        pipeline: Part::ToolExecution,
        ok: true,
        cause: "files ran".into(),
        correlation_id: None,
        at: NOON - 2_000,
        backup: false,
    });
    let (report, _) = bench.says("self_check", json!({}), &owner).await;
    assert_eq!(
        report["items"][4],
        json!({"name": "last tool call", "state": "VERIFIED", "detail": "files ran 2 s ago; not a check of what the tools can do"})
    );
}

#[tokio::test]
async fn jarvis_repairs_itself_when_it_is_asked() {
    let bench = bench("repair");
    let owner = bench::owner();
    let (told, _) = bench.says("self_repair", json!({"action": "heal"}), &owner).await;
    let said = told["spoken"].as_str().unwrap();
    assert!(said.contains("nothing to repair, sir. Self-check: 0 of 5"), "{said}");
    bench.breaks("brain_to_tts");
    let (told, _) = bench.says("self_repair", json!({"action": "last"}), &owner).await;
    assert_eq!(told["status"], "REPAIRING");
    while bench.checks.own.runs.active().is_some() {
        tokio::task::yield_now().await;
    }
    let run = bench.checks.own.runs.latest().unwrap();
    assert_eq!((run.scope.as_str(), run.source.as_deref()), ("last", Some("cli")));
    let (told, _) = bench.says("self_repair", json!({"action": "explain"}), &owner).await;
    assert!(
        told["spoken"].as_str().unwrap().contains("JARVIS did not start it"),
        "{told}"
    );
    // The console prints the whole report later; here nobody waits for it.
    let reply = bench
        .checks
        .own
        .answer("self-heal now", jarvis_health::own::Said::Typed)
        .unwrap();
    assert!(reply.later.unwrap().await.unwrap().contains("Still open: 1 issue"));
}

#[tokio::test]
async fn only_the_owner_decides_what_is_improved_and_who_speaks_first() {
    let bench = bench("owner");
    let owner = bench::owner();
    let agent = Who {
        agent: Some("Research Agent".into()),
        ..bench::owner()
    };
    bench.breaks("brain_to_llm");
    let id = bench.problems.all()[0].issue_id.clone();
    bench
        .improve
        .accept(&json!([{"issue": id, "why": "often"}]), &json!([]))
        .unwrap();
    let (told, ok) = bench.says("improvements", json!({"action": "list"}), &agent).await;
    assert!(ok && told["items"][0]["id"] == id.as_str(), "{told}");
    for (tool, action) in [
        ("improvements", "not_now"),
        ("improvements", "write"),
        ("speak_first", "speak"),
    ] {
        let (told, _) = bench.says(tool, json!({"action": action}), &agent).await;
        assert!(!told["success"].as_bool().unwrap_or(false), "{told}");
    }
    assert_eq!(bench.first.view().mode, jarvis_health::first::Mode::Show);

    // What the owner decides is looked at on the disk.
    for (tool, action) in [
        ("improvements", "write"),
        ("improvements", "done"),
        ("improvements", "not_now"),
        ("speak_first", "speak"),
        ("speak_first", "off"),
    ] {
        let (told, ok) = bench.says(tool, json!({"action": action}), &owner).await;
        assert!(ok && told["success"] == true, "{tool} {action}: {told}");
    }
    let (told, _) = bench
        .says("improvements", json!({"action": "write", "id": "iss-1"}), &owner)
        .await;
    assert_eq!(told["error"], "There is no such proposal.");
    // When the disk does not take it, it is not told as done.
    let mind = bench.place.0.join("mind");
    std::fs::remove_dir_all(&mind).unwrap();
    std::fs::write(&mind, "a file and no folder").unwrap();
    let (_, ok) = bench.says("speak_first", json!({"action": "show"}), &owner).await;
    assert!(!ok);
}
