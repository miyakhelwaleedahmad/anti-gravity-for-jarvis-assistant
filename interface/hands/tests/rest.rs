//! Documents, the specialists' models, full control mode and what JARVIS can do,
//! held against tests/recordings/rest.jsonl; and all tools in one registry.

mod desk;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use desk::{Desk, args, recorded};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_guard::question::Source;
use jarvis_hands::all::{Around, FROM_OTHERS, Hands};
use jarvis_hands::documents::{Documents, FindIn, TakeIn, pieces};
use jarvis_hands::eyes::ThisCamera;
use jarvis_hands::looks::ThisPc;
use jarvis_hands::own::{DeepSearch, ModelSettings, Parts, SwitchOn};
use jarvis_hands::steer::ThisDesktop;
use jarvis_hands::web::WebSearch;
use jarvis_memory::index::{Index, Near};
use jarvis_memory::likings::Likings;
use jarvis_memory::notes::Notes;
use jarvis_models::selection::{Selection, Told};
use jarvis_models::talk::Later;
use jarvis_models::usage::Usage;
use jarvis_tools::{Look, Tool};
use serde_json::{Value, json};

/// The search by meaning, as a step of the recording wants it.
#[derive(Default)]
struct Script {
    /// `None`: nobody answers.
    near: Mutex<Option<Vec<Near>>>,
    kept: Mutex<Vec<Value>>,
    /// The owner says stop while the first piece is taken in.
    stops: Mutex<Option<Stop>>,
}

impl Index for Script {
    fn search<'a>(&'a self, _: &'a str, most: usize) -> Later<'a, Result<Vec<Near>, String>> {
        self.kept.lock().unwrap().push(json!({ "most": most }));
        let near = self.near.lock().unwrap().clone().ok_or("nobody answers".to_owned());
        Box::pin(async { near })
    }
    fn add<'a>(&'a self, text: &'a str, id: &'a str) -> Later<'a, Result<(), String>> {
        if text.contains("refused") {
            return Box::pin(async { Err("not running".into()) });
        }
        self.kept.lock().unwrap().push(json!({"id": id, "text": text}));
        if let Some(stop) = &*self.stops.lock().unwrap() {
            stop.stop("stop");
        }
        Box::pin(async { Ok(()) })
    }
    fn remove<'a>(&'a self, _: &'a str) -> Later<'a, String> {
        Box::pin(async { String::new() })
    }
}

fn cases(is_it: impl Fn(&Value) -> bool) -> Vec<(Value, Value)> {
    let all = recorded("rest.jsonl").into_iter();
    all.filter(|case| is_it(&case["in"]))
        .map(|case| (case["in"].clone(), case["out"].clone()))
        .collect()
}

async fn did(desk: &Desk, tool: Arc<dyn Tool>, given: &Value) -> String {
    did_until(desk, tool, given, &Stop::new()).await
}

async fn did_until(desk: &Desk, tool: Arc<dyn Tool>, given: &Value, stop: &Stop) -> String {
    let given = args(given);
    let work = desk.let_through("data_tools", &given, &Who::default(), stop).await;
    tool.run(work.unwrap())
        .await
        .unwrap_or_else(|why| format!("threw: {why}"))
}

#[test]
fn a_text_is_cut_as_before() {
    let mut seen = 0;
    for (input, was) in cases(|input| input["text"].is_string()) {
        seen += 1;
        let text = input["text"].as_str().unwrap();
        let now = pieces(text).into_iter().enumerate();
        let now: Value = now.map(|(n, text)| json!({"text": text, "index": n})).collect();
        assert_eq!(now, was, "{}", jarvis_base::text::first(text, 60));
    }
    assert_eq!(seen, 11);
}

#[tokio::test]
async fn documents_are_kept_and_found_as_before() {
    let desk = Desk::new("documents");
    // The same files as in the recording.
    let long: Vec<String> = (0..500).map(|n| format!("entry{n}")).collect();
    for (name, text) in [
        (
            "docs/tea.md",
            "# Tea\n\nGreen tea needs 80 degrees.\n\n```js\nlet secret = 1;\n```\n\n## Time\nThree minutes.",
        ),
        ("docs/deep/log.txt", &format!("Start\n\n{}", long.join(" "))),
        ("docs/data.JSON", "{\"a\": 1}"),
        ("docs/empty.csv", " \n"),
        ("docs/.hidden.md", "no"),
        ("docs/node_modules/x.md", "no"),
        ("docs/passwords.txt", "no"),
        ("docs/paper.pdf", "%PDF"),
        ("docs/run.exe", "MZ"),
        ("nothing/x.pdf", "%PDF"),
        ("refused/bad.md", "this one is refused"),
        ("plain.txt", "a plain text"),
    ] {
        desk.put(&format!("documents/{name}"), text);
    }
    let script = Arc::new(Script::default());
    let documents = Arc::new(Documents::new(script.clone(), &desk.data()));
    let manifest = desk.data().join("rag").join("manifest.json");
    let mut seen = 0;
    for (input, was) in cases(|input| input["tool"].as_str().is_some_and(|tool| tool.ends_with("_documents"))) {
        seen += 1;
        let kept: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap_or_default()).unwrap_or_default();
        let id = |name: &str| {
            let (file, n) = match name {
                "tea" => ("tea.md", 0),
                "log" => ("log.txt", 0),
                _ => ("log.txt", 1),
            };
            let all = kept["chunks"].as_object().into_iter().flatten();
            let is_it = |piece: &&Value| piece["source"].as_str().unwrap().ends_with(file) && piece["chunkIndex"] == n;
            all.map(|(_, piece)| piece)
                .find(is_it)
                .map(|piece| piece["factId"].as_str().unwrap().to_owned())
        };
        let near = input["near"].as_array().map(|all| {
            let one = |near: &Value| {
                let name = near[0].as_str().unwrap();
                Near {
                    text: name.into(),
                    id: match name {
                        "fact" => None,
                        "unknown" => Some("doc:000000000000:0".into()),
                        name => id(name),
                    },
                    score: near[1].as_f64().unwrap(),
                }
            };
            all.iter().map(one).collect()
        });
        *script.near.lock().unwrap() = near;
        let mut given = input["args"].clone();
        if let Some(path) = given["path"]
            .as_str()
            .filter(|path| !path.is_empty() && !path.starts_with(".."))
        {
            given["path"] = format!("documents/{path}").into();
        }
        if given["path"].is_null() {
            given.as_object_mut().unwrap().remove("path");
        }
        let tool: Arc<dyn Tool> = match input["tool"].as_str().unwrap() {
            "ingest_documents" => Arc::new(TakeIn(documents.clone())),
            _ => Arc::new(FindIn(documents.clone())),
        };
        let mut got = did(&desk, tool, &given).await;
        if was["got"] == "Error: nothing could be ingested." {
            // Now with the reason, when it was one file.
            let is_told = [
                ("paper.pdf: .pdf is not supported", "docs/paper.pdf"),
                ("run.exe: Unsupported file type \".exe\".", "docs/run.exe"),
                ("passwords.txt: JARVIS does not read", "docs/passwords.txt"),
                ("bad.md#0: embedding failed: not running", "refused"),
            ];
            let (why, _) = is_told.iter().find(|(_, path)| input["args"]["path"] == *path).unwrap();
            assert!(got.contains(why), "{got}");
            got = "Error: nothing could be ingested.".into();
        }
        assert_eq!(json!(got), was["got"], "{input}");
        let kept = std::mem::take(&mut *script.kept.lock().unwrap());
        assert_eq!(json!(kept), was["kept"], "{input}");
    }
    assert_eq!(seen, 21);
    let was = &cases(|input| input == "what is kept of the documents")[0].1;
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    let by_id = |piece: &Value| piece["factId"].as_str().unwrap().to_owned();
    let mut now: Vec<Value> = kept["chunks"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .map(Value::take)
        .collect();
    for piece in &mut now {
        assert!(piece.as_object_mut().unwrap().remove("ingestedAt").unwrap().is_u64());
    }
    now.sort_by_key(by_id);
    let mut before = was["chunks"].as_array().unwrap().clone();
    before.sort_by_key(by_id);
    assert_eq!((&kept["version"], now), (&was["version"], before));
    #[cfg(unix)]
    {
        // A link that leads out of JARVIS's folder is not followed.
        let outside = desk
            .work
            .parent()
            .unwrap()
            .join(format!("outside-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("x.md"), "far away").unwrap();
        std::os::unix::fs::symlink(&outside, desk.work.join("documents/nothing/link")).unwrap();
        std::os::unix::fs::symlink(outside.join("x.md"), desk.work.join("documents/nothing/x.md")).unwrap();
        for path in ["documents/nothing", "documents/nothing/link", "documents/nothing/x.md"] {
            let got = did(&desk, Arc::new(TakeIn(documents.clone())), &json!({ "path": path })).await;
            assert!(got.starts_with("Error: "), "{path}: {got}");
        }
        assert!(script.kept.lock().unwrap().is_empty());
        std::fs::remove_dir_all(outside).unwrap();
    }
}

#[tokio::test]
async fn what_is_left_out_of_the_documents_is_said() {
    let desk = Desk::new("left-out");
    let script = Arc::new(Script::default());
    let documents = Arc::new(Documents::new(script.clone(), &desk.data()));
    let take: Arc<dyn Tool> = Arc::new(TakeIn(documents.clone()));
    let find: Arc<dyn Tool> = Arc::new(FindIn(documents));
    let limit = take.needs(&args(&json!({})));
    assert!(limit.unwrap() >= std::time::Duration::from_secs(300));

    // One that is too large is not even read.
    desk.put("large/x.txt", "");
    let large = std::fs::File::options().write(true).open(desk.work.join("large/x.txt"));
    large.unwrap().set_len((16 << 20) + 1).unwrap();
    let got = did(&desk, take.clone(), &json!({"path": "large"})).await;
    assert_eq!(got, "Error: large/x.txt: larger than 16 MB");

    // A long list is cut, a piece that is refused is named, and the others are kept.
    for n in 0..7 {
        desk.put(&format!("many/empty{n}.txt"), " ");
    }
    let long = "a word ".repeat(250);
    desk.put("many/two.txt", &format!("{long}\n\n{long} refused"));
    let got = did(&desk, take.clone(), &json!({"path": "many"})).await;
    assert!(
        got.starts_with("Ingested 1 chunk(s) from 1 file(s), sir.\nSkipped 8:\n  - many/empty0.txt: empty"),
        "{got}"
    );
    assert_eq!(got.lines().count(), 7, "{got}");

    // A stop ends it, and what was taken in stays.
    let stop = Stop::new();
    *script.stops.lock().unwrap() = Some(stop.clone());
    desk.put("stopped/a.txt", &format!("{long}\n\n{long}"));
    desk.put("stopped/b.txt", "more");
    script.kept.lock().unwrap().clear();
    let got = did_until(&desk, take, &json!({"path": "stopped"}), &stop).await;
    assert!(
        got.contains("Ingested 1 chunk(s)") && got.contains("a.txt: stopped before its end"),
        "{got}"
    );
    assert_eq!(script.kept.lock().unwrap().len(), 1);

    // More than 20 answers are never asked for.
    *script.near.lock().unwrap() = Some(Vec::new());
    script.kept.lock().unwrap().clear();
    let got = did(&desk, find.clone(), &json!({"query": "tea", "topK": 500})).await;
    assert_eq!(got, "Nothing in the 2 ingested document(s) matched that, sir.");
    assert_eq!(*script.kept.lock().unwrap(), [json!({"most": 60})]);
    // A list from another time is not read as if it were of today.
    let manifest = std::fs::read_to_string(desk.data().join("rag/manifest.json")).unwrap();
    desk.put(
        "data/rag/manifest.json",
        &manifest.replace("\"version\": 1", "\"version\": 2"),
    );
    let got = did(&desk, find, &json!({"query": "tea"})).await;
    assert!(got.starts_with("No documents have been ingested yet"), "{got}");
}

#[test]
fn a_damaged_choice_of_models_is_said_and_the_list_of_changes_stays_short() {
    let desk = Desk::new("choices");
    let selection = Selection::new(Settings::default(), &desk.data());
    let file = "data/models/model-selection.json";
    for (text, why) in [
        (r#"{"schemaVersion": 1, "selections": 5}"#, "it holds something else"),
        (r#"{"schemaVersion": 2, "selections": {}}"#, "schema version 2"),
    ] {
        desk.put(file, text);
        let status = selection.status();
        assert!(status["problem"].as_str().unwrap().contains(why), "{status}");
    }
    std::fs::remove_file(desk.work.join(file)).unwrap();
    let list = selection.list("camera").unwrap();
    let names: Vec<&str> = list["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect();
    assert!(names.len() > 1, "{list}");
    for n in 0..25 {
        let told = selection.set("camera", names[n % 2], "cli");
        assert!(told.ok, "{told:?}");
    }
    let kept: Value = serde_json::from_slice(&std::fs::read(desk.work.join(file)).unwrap()).unwrap();
    assert_eq!(kept["changes"].as_array().unwrap().len(), 20);
}

fn plain(desk: &Desk, value: &Value) -> Value {
    let text = desk.tidy(value).to_string();
    // The words of the two languages for a damaged file are not the same.
    let text = jarvis_base::pattern::Pattern::fixed(r"could not be read \([^)]*\)", "g")
        .replace(&text, "could not be read (why)");
    let text = jarvis_base::pattern::Pattern::fixed(r"bad-[\dT:.-]+Z", "g").replace(&text, "bad-<when>");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn the_models_of_the_specialists_are_shown_and_chosen_as_before() {
    let desk = Desk::new("selection");
    let file = desk.data().join("models").join("model-selection.json");
    let mut seen = 0;
    for (input, was) in cases(|input| input["tool"] == "model_settings") {
        seen += 1;
        if !input["file"].is_null() {
            let text = input["file"]
                .as_str()
                .map_or_else(|| input["file"].to_string(), str::to_owned);
            desk.put("data/models/model-selection.json", &text);
        }
        let mut settings = vec![
            ("JARVIS_BRAIN_MODEL", "brain-model"),
            ("JARVIS_FAST_MODEL", "fast-model"),
            ("JARVIS_LLM_PROVIDER", input["primary"].as_str().unwrap_or("groq")),
        ];
        let more = input["env"].as_object().into_iter().flatten();
        settings.extend(more.map(|(name, value)| (name.as_str(), value.as_str().unwrap())));
        let selection = Arc::new(Selection::new(Settings::of(settings), &desk.data()));
        let given = &input["args"];
        let word = |name: &str| given[name].as_str().unwrap_or_default();
        let action = word("action").to_lowercase();
        let got = if input["owner"] == true && matches!(action.as_str(), "set" | "reset") {
            // The owner's own command.
            let Told { ok, changed, text } = match action.as_str() {
                "set" => selection.set(word("specialist"), word("model"), "cli"),
                _ => selection.reset(word("specialist"), "cli"),
            };
            json!({"ok": ok, "changed": changed, "text": text})
        } else {
            let tool = Arc::new(ModelSettings(selection));
            let got = did(&desk, tool.clone(), given).await;
            let look = tool.look(&args(given), &got).await.unwrap().unwrap();
            assert_eq!(look, Look::Verified("read only, nothing to check".into()));
            got.strip_prefix("threw: ")
                .map_or_else(|| json!(got), |why| json!({ "threw": why }))
        };
        let kept = std::fs::read_to_string(&file).map_or(Value::Null, Value::from);
        assert_eq!(plain(&desk, &got), plain(&desk, &was["got"]), "{input}");
        assert_eq!(plain(&desk, &kept), plain(&desk, &was["file"]), "{input}");
    }
    assert_eq!(seen, 30);
    let bad = std::fs::read_dir(file.parent().unwrap()).unwrap().flatten();
    let bad = bad
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bad-"))
        .count();
    assert_eq!(bad, 1, "the damaged file is kept");
}

struct AllThere;

impl Parts for AllThere {
    fn now(&self) -> Later<'_, Value> {
        Box::pin(async { json!({"vectorMemory": "online"}) })
    }
}

/// JARVIS's hands with everything they need, on this PC.
fn hands(desk: &Desk, ran: &Arc<AtomicBool>, windows: bool) -> Hands {
    let data = desk.data();
    let (time, world) = (desk.clock.clone(), desk.world());
    let time: jarvis_memory::store::Time = Arc::new(move || time.load(Ordering::SeqCst));
    let notes = Arc::new(Notes::new(&desk.settings, &data, time.clone()));
    let ran = ran.clone();
    let around = Around {
        guard: desk.guard.clone(),
        data: data.clone(),
        settings: desk.settings.clone(),
        windows,
        wire: desk.server.clone(),
        usage: Arc::new(Usage::new(&data, &desk.settings)),
        index: Arc::new(Script::default()),
        keeper: desk.keeper(),
        diary: desk.diary(),
        likings: Arc::new(Likings::new(notes.clone(), time)),
        notes,
        world,
        errors: None,
        pc: Arc::new(ThisPc),
        desktop: Arc::new(ThisDesktop),
        camera: Arc::new(ThisCamera::new(Path::new("/nowhere"))),
        say: Arc::new(|_| {}),
        parts: Arc::new(AllThere),
        cancel: Arc::new(move || ran.swap(false, Ordering::SeqCst)),
        watch: None,
        more: Vec::new(),
    };
    Hands::new(around).unwrap()
}

async fn call(hands: &Hands, tool: &str, given: Value) -> (bool, String) {
    let who = Who {
        request: Some("please do it".into()),
        source: Some(Source::Cli),
        ..Who::default()
    };
    let done = hands.registry.execute(tool, &args(&given), &who, &Stop::new()).await;
    (done.success, done.output)
}

#[tokio::test]
async fn every_tool_of_the_list_is_there_but_those_of_the_next_phase() {
    let desk = Desk::new("all");
    let ran = Arc::new(AtomicBool::new(true));
    let hands = hands(&desk, &ran, true);
    let there: Vec<&str> = hands.registry.names().collect();
    assert_eq!(there.len(), 80);
    assert!(FROM_OTHERS.iter().all(|name| !there.contains(name)));

    // What JARVIS can do is told as before, without what is not there yet.
    let mut seen = 0;
    for (input, mut was) in cases(|input| input.get("list_capabilities").is_some()) {
        seen += 1;
        let category = &input["list_capabilities"];
        let given = if category.is_null() {
            json!({})
        } else {
            json!({ "category": category })
        };
        let (good, got) = call(&hands, "list_capabilities", given).await;
        if category == "NOTHING" {
            assert!(!good && got.contains("must be one of"), "{got}");
            continue;
        }
        for group in was.as_array_mut().unwrap() {
            let tools = group["tools"].as_array_mut().unwrap();
            tools.retain(|tool| !FROM_OTHERS.contains(&tool["name"].as_str().unwrap()));
        }
        assert_eq!(serde_json::from_str::<Value>(&got).unwrap(), was, "{input}");
    }
    assert_eq!(seen, 5);

    // The guard is told of what the hands have seen: a name nobody gave is refused.
    for (tool, given) in [
        ("browser_click", json!({"ref": "e1"})),
        ("ui_action", json!({"action": "invoke", "ref": "u1"})),
    ] {
        let (good, got) = call(&hands, tool, given).await;
        assert!(!good && got.contains("safety policy"), "{tool}: {got}");
    }
    let (good, got) = call(&hands, "open_app", json!({"target": "notepad", "dryRun": true})).await;
    assert!(good && got.contains("notepad.exe"), "{got}");
    for wanted in [
        "Cancelled current running action.",
        "Nothing is running that I could stop, sir.",
    ] {
        assert_eq!(call(&hands, "cancel_current_action", json!({})).await.1, wanted);
    }
    let (good, got) = call(&hands, "get_jarvis_service_status", json!({})).await;
    assert!(good && got.contains("vectorMemory"), "{got}");
    // The windows of this PC: read on Windows, and said to be not read elsewhere.
    let (good, got) = call(&hands, "get_pc_state", json!({})).await;
    assert_eq!(good, cfg!(windows), "{got}");
    let (good, got) = call(&hands, "get_system_state", json!({})).await;
    let state: Value = serde_json::from_str(&got).unwrap();
    assert!(good && state["chrome"]["running"] == false, "{got}");
    assert_eq!(state["openApps"].is_array(), cfg!(windows), "{got}");
    assert_eq!(state["windowsUnavailable"].is_string(), !cfg!(windows), "{got}");
}

/// Whether every part of a system is there is asked of the parts; what it runs on is known.
#[tokio::test]
async fn on_another_system_the_tools_of_windows_are_told_as_missing() {
    let desk = Desk::new("elsewhere");
    let hands = hands(&desk, &Arc::default(), false);
    let (_, got) = call(&hands, "list_capabilities", json!({})).await;
    let groups: Vec<Value> = serde_json::from_str(&got).unwrap();
    let tools = groups.iter().flat_map(|group| group["tools"].as_array().unwrap());
    let missing: Vec<&Value> = tools.filter(|tool| tool["available"] == false).collect();
    assert!(missing.iter().any(|tool| tool["name"] == "control_window"), "{got}");
    let why = |tool: &&Value| {
        tool["unavailableBecause"]
            .as_str()
            .is_some_and(|why| why.contains("needs Windows"))
    };
    assert!(missing.iter().all(why), "{got}");
}

#[tokio::test]
async fn the_owners_choice_of_models_is_the_one_that_is_used() {
    let desk = Desk::new("chosen").set(Settings::of([
        ("JARVIS_LEVEL2_POLICY", "ask"),
        ("OPENROUTER_API_KEY", "k"),
    ]));
    let before = Selection::new(desk.settings.clone(), &desk.data());
    let list = before.list("camera").unwrap();
    let usual = hands(&desk, &Arc::default(), true).eyes.online.models();
    let other = list["choices"].as_array().unwrap().iter();
    let mut other = other.map(|one| one["id"].as_str().unwrap());
    let other = other.find(|id| *id != usual[0]).unwrap();
    assert!(before.set("camera", other, "cli").changed);
    let now = hands(&desk, &Arc::default(), true).eyes.online.models();
    assert_eq!(now[0], other);
}

#[tokio::test]
async fn a_deep_search_without_a_topic_asks_nobody() {
    let desk = Desk::new("deep");
    let web = Arc::new(WebSearch(desk.web(Settings::default())));
    let got = did(&desk, Arc::new(DeepSearch(web)), &json!({"topic": " "})).await;
    assert_eq!(got, "Error: topic is required for deep_search.");
    assert!(desk.server.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn more_time_for_full_control_mode_is_a_new_yes() {
    let desk = Desk::new("renew");
    let hands = hands(&desk, &Arc::default(), true);
    let said = |given: Value| {
        let hands = &hands;
        async move {
            let who = Who {
                request: Some("full control".into()),
                source: Some(Source::Voice),
                ..Who::default()
            };
            let tool = "enable_full_control_session";
            let done = hands.registry.execute(tool, &args(&given), &who, &Stop::new()).await;
            done.output
        }
    };
    let asked = || std::mem::take(&mut *desk.owner.asked.lock().unwrap()).len();
    let got = said(json!({"action": "renew"})).await;
    assert!(got.contains("No active full control session to renew."), "{got}");
    // Never longer than half an hour.
    let got = said(json!({"durationMinutes": 500})).await;
    assert!(got.contains("(30m 0s remaining"), "{got}");
    let got = said(json!({"action": "status"})).await;
    assert!(
        got.contains("Activated by: voice") && got.contains("Session: ps_"),
        "{got}"
    );
    asked();
    *desk.owner.yes.lock().unwrap() = false;
    let got = said(json!({"action": "renew", "durationMinutes": 5})).await;
    assert!(!got.contains("renewed"), "{got}");
    assert!(asked() > 0, "the owner is asked again");
    *desk.owner.yes.lock().unwrap() = true;
    // Let through without a question: that is no yes to more time.
    let left = desk.guard.session.left().unwrap();
    let got = did(
        &desk,
        Arc::new(SwitchOn),
        &json!({"action": "renew", "durationMinutes": 30}),
    )
    .await;
    assert_eq!(got, "Error: more time for full control mode needs your yes, sir.");
    assert!(desk.guard.session.left().unwrap() <= left);
    let got = said(json!({"action": "disable"})).await;
    assert!(got.ends_with("Level 1: Safe Control"), "{got}");
    assert!(!desk.guard.session.is_on());
}

#[tokio::test]
async fn full_control_mode_needs_the_owners_yes_and_ends_without_one() {
    let desk = Desk::new("control");
    let hands = hands(&desk, &Arc::default(), true);
    let on = || call(&hands, "enable_full_control_session", json!({"durationMinutes": 5}));
    *desk.owner.yes.lock().unwrap() = false;
    let (good, got) = on().await;
    assert!(!good, "{got}");
    let level = async || call(&hands, "get_permission_status", json!({})).await.1;
    assert_eq!(level().await, "Current Permission Level: Level 1: Safe Control");
    *desk.owner.yes.lock().unwrap() = true;
    desk.owner.asked.lock().unwrap().clear();
    let (good, got) = on().await;
    assert!(
        good && got.contains("Level 2: Full Control Session (5m 0s remaining"),
        "{got}"
    );
    assert_eq!(desk.owner.asked.lock().unwrap().len(), 1, "asked once");
    assert!(level().await.contains("Level 2"));
    let (_, got) = call(&hands, "disable_full_control_session", json!({})).await;
    assert_eq!(got, "Current Permission Level: Level 1: Safe Control");
}
