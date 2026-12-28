//! Every tool and action, held against tests/recordings/risk.jsonl: for each
//! asker, setting and session level.

#[path = "recording/disk.rs"]
mod disk;

use disk::{Furnished, folders, here, plain};
use jarvis_base::settings::Settings;
use jarvis_guard::files::Files;
use jarvis_guard::projects::{Projects, Scripts, roots};
use jarvis_guard::risk::{Asker, Decision, PageElement, Policy, Risk, Seen, WindowElement, assess, decide};
use jarvis_guard::trust::without_asking;
use serde_json::{Value, json};

/// What JARVIS had looked at just before the call.
struct Looked<'a>(&'a Value);

fn text(value: &Value) -> String {
    value.as_str().unwrap_or("").to_owned()
}

impl Seen for Looked<'_> {
    fn page_element(&self, reference: &str) -> Option<PageElement> {
        let e = self.0.get("element").filter(|_| reference == "e1")?;
        let is = |name: &str| e[name] == json!(true);
        Some(PageElement {
            kind: text(&e["kind"]),
            label: text(&e["label"]),
            field: e["type"].as_str().map(str::to_owned),
            page: "https://shop.example.com/a".into(),
            downloads: is("download"),
            submits: is("submits"),
            in_sign_in: is("passwordForm"),
            in_form: is("inForm"),
            credential: is("credential"),
            search: is("search"),
        })
    }

    fn window_element(&self, reference: &str) -> Option<WindowElement> {
        let ui = self.0.get("ui").filter(|_| reference == "u1")?;
        Some(WindowElement {
            name: text(&ui["name"]),
            kind: ui["type"].as_str().unwrap_or("Button").into(),
            password: ui["password"] == json!(true),
            window: text(&ui["window"]["title"]),
            window_text: text(&ui["text"]),
            program: text(&ui["window"]["process"]),
        })
    }

    fn served(&self, _: u16) -> bool {
        false
    }

    fn is_own_server(&self, _: u64) -> bool {
        false
    }

    fn push_target(&self, _: &str) -> String {
        "origin/main".into()
    }

    fn scripts(&self, project: &str) -> Scripts {
        let scripts = if project.ends_with("app") {
            json!({"test": "node --test", "dev": "vite", "start": "npm run boot", "boot": "tsx jarvis.ts", "deploy": "scp x y"})
        } else {
            json!({"test": "node --test", "dev": "tsx jarvis.ts"})
        };
        scripts.as_object().unwrap().clone()
    }

    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

/// As the registry asks: below a tool's floor, the setting "session" refuses
/// before the risk is judged.
fn decided(risk: &Risk, policy: Policy, floor: u8, trusted: bool) -> String {
    let at = |session: u8| {
        let below = session < floor;
        if below && (policy == Policy::Session || floor > 2) {
            return "below the floor".to_owned();
        }
        let stands = |level: u8| {
            if level > 0 {
                format!(", stands for level {level}")
            } else {
                String::new()
            }
        };
        match decide(
            risk,
            session,
            policy,
            if below { floor } else { 0 },
            policy == Policy::Trust && trusted,
        ) {
            Decision::Run => "run".into(),
            Decision::RunByRule { stands_for } => format!("run by rule{}", stands(stands_for)),
            Decision::Ask { stands_for } => format!("ask{}", stands(stands_for)),
            Decision::NeedsSession(_) => "PERMISSION_DENIED".into(),
            Decision::Refuse(_) => "RISK_REFUSED".into(),
        }
    };
    [0, 1, 2].map(at).join(" | ")
}

#[test]
fn every_call_is_judged_as_before() {
    let folders = folders();
    let files = Files {
        folders: &folders,
        disk: &Furnished,
    };
    let settings = Settings::of([("JARVIS_PROJECT_DIRS", format!(r"{}\projects", disk::WORK))]);
    let roots = roots(&files, &settings);
    assert_eq!(roots.len(), 1);
    let projects = Projects {
        files: &files,
        roots: &roots,
    };
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/recordings/risk.jsonl");
    let recording = std::fs::read_to_string(path).unwrap();
    let (mut cases, mut different) = (0, Vec::new());
    for line in recording.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        cases += 1;
        let call = &case["in"];
        let mut args = here(&call["args"]).as_object().unwrap().clone();
        if call.get("element").is_some() {
            args.insert("ref".into(), "e1".into());
        }
        if call.get("ui").is_some() {
            args.insert("ref".into(), "u1".into());
        }
        let tool = call["tool"].as_str().unwrap();
        let level = |name: &str| u8::try_from(call[name].as_u64().unwrap()).unwrap();
        let say = Some(call["say"].as_str().unwrap_or("do it"));
        let agent = Some("Research Agent › Browser Worker");
        for (name, request, agent, direct) in [
            ("alone", None, None, false),
            ("owner", say, None, true),
            ("repair", say, None, false),
            ("agent", say, agent, false),
        ] {
            let asker = Asker { request, agent, direct };
            let risk = assess(tool, &args, level("base"), &asker, &files, &projects, &Looked(call));
            let trusted = without_asking(tool, &args, &asker, &risk, &files);
            let all = |policy| decided(&risk, policy, level("floor"), trusted);
            let mut now = json!({
                "level": risk.level, "why": risk.reasons, "needs": risk.needs_session,
                "session": all(Policy::Session), "ask": all(Policy::Ask), "trust": all(Policy::Trust),
            });
            for (name, value) in [
                ("target", risk.target),
                ("refused", risk.refused),
                ("askOwner", risk.ask_owner.map(str::to_owned)),
            ] {
                if let Some(value) = value {
                    now[name] = value.into();
                }
            }
            let now = plain(&now);
            let was = case["out"].get(name).unwrap_or(&case["out"]["alone"]);
            if now != *was {
                different.push(format!("{name}: {call}\n   was {was}\n   now {now}"));
            }
        }
    }
    assert!(cases >= 668, "only {cases} cases were read");
    assert!(
        different.is_empty(),
        "{} answers differ:\n{}",
        different.len(),
        different[..different.len().min(8)].join("\n")
    );
}
