//! What JARVIS knows of now, and when it speaks first: held against
//! tests/recordings/now.jsonl, on a clock that is turned by hand.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_base::pattern::Pattern;
use jarvis_health::Time;
use jarvis_health::first::{Failing, FirstWords, Goal, Kind, Moment, words};
use jarvis_health::hand::speak_first;
use jarvis_health::heal::Later;
use jarvis_health::now::{Eyes, OpenGoal, Owner, Part, Scene, Seen, World, in_order};
use jarvis_mind::facts::{Picture, Proof, Standing, ToolPicture};
use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

const NOON: i64 = 1_798_459_200_000;

/// The PC and the owner, as the script wants them.
#[derive(Default)]
struct Stage {
    clock: AtomicI64,
    reads: Mutex<Map<String, Value>>,
    scene: Mutex<Option<Scene>>,
    goals: Mutex<Vec<Value>>,
    failing: Mutex<Vec<ToolPicture>>,
    approval: Mutex<Option<String>>,
    is_asked: AtomicBool,
    is_busy: AtomicBool,
    said: Mutex<Vec<String>>,
}

fn some(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

impl Stage {
    fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn open_goals(&self) -> Vec<OpenGoal> {
        let goals = self.goals.lock().unwrap();
        let open = goals.iter().filter(|goal| {
            let is_over = matches!(
                goal["status"].as_str().unwrap(),
                "completed" | "failed" | "cancelled" | "expired"
            );
            goal["kind"] != "request" && !is_over
        });
        in_order(
            open.map(|goal| OpenGoal {
                title: some(&goal["description"]).unwrap(),
                status: some(&goal["status"]).unwrap(),
                due: goal["policy"]["deadline"].as_i64(),
                next_run: goal["nextRunAt"].as_i64(),
                waiting_for: some(&goal["blockedReason"])
                    .or_else(|| some(&goal["waitingFor"]).filter(|what| what != "schedule")),
            })
            .collect(),
        )
    }

    fn words(&self, kind: Kind, about: &str, since: Option<i64>) -> Option<String> {
        let goals = self.goals.lock().unwrap();
        let goals = goals.iter().filter(|goal| goal["kind"] != "request").map(|goal| Goal {
            id: some(&goal["id"]).unwrap(),
            title: some(&goal["description"]).unwrap(),
            status: some(&goal["status"]).unwrap(),
            due: goal["policy"]["deadline"].as_i64(),
            blocked: some(&goal["blockedReason"]),
            waiting_for: some(&goal["waitingFor"]),
            ended: goal["completedAt"].as_i64().or(goal["updatedAt"].as_i64()).unwrap(),
        });
        let failing = self.failing.lock().unwrap();
        let failing = failing.iter().map(|tool| Failing {
            name: tool.name.clone(),
            in_a_row: tool.failures_in_row,
            why: String::new(),
        });
        let (goals, failing): (Vec<Goal>, Vec<Failing>) = (goals.collect(), failing.collect());
        words(kind, about, since, &goals, &failing, self.now())
    }
}

impl Eyes for Stage {
    fn read(&self, part: Part) -> Later<'_, Result<(Seen, Option<i64>), String>> {
        Box::pin(async move {
            Ok(match part {
                Part::You => {
                    let scene = self.scene.lock().unwrap().clone();
                    let at = scene.as_ref().map(|scene| scene.at);
                    (Seen::You(scene), at)
                }
                Part::Goals => (Seen::Goals(self.open_goals()), None),
                _ => {
                    let reads = self.reads.lock().unwrap();
                    let it = reads.get(part.name()).filter(|it| *it != "fails").ok_or("no")?;
                    (Seen::Told(it.clone()), it["readAt"].as_i64().map(|ms| self.now() + ms))
                }
            })
        })
    }
}

impl Moment for Stage {
    fn is_good(&self) -> bool {
        self.scene.lock().unwrap().as_ref().is_some_and(Scene::is_a_good_moment)
    }

    fn is_asked(&self) -> bool {
        self.is_asked.load(Ordering::SeqCst)
    }

    fn words(&self, kind: Kind, about: &str, since: Option<i64>) -> Option<String> {
        self.words(kind, about, since)
    }

    fn speak<'a>(&'a self, text: &'a str) -> Later<'a, bool> {
        Box::pin(async move {
            // Two proposals at the same moment must not both pass.
            tokio::time::sleep(Duration::from_millis(1)).await;
            let is_free = !self.is_busy.load(Ordering::SeqCst);
            if is_free {
                self.said.lock().unwrap().push(text.to_owned());
            }
            is_free
        })
    }
}

fn picture(stage: &Stage) -> Picture {
    Picture {
        v: 1,
        boot: "b".into(),
        parts: Vec::new(),
        tools: stage.failing.lock().unwrap().clone(),
    }
}

fn kind(name: &Value) -> Kind {
    serde_json::from_value(name.clone()).unwrap()
}

fn folder(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

fn clock(stage: &Arc<Stage>) -> Time {
    let at = stage.clone();
    Arc::new(move || at.now())
}

fn open(root: &Path, stage: &Arc<Stage>) -> FirstWords {
    FirstWords::open(root, clock(stage), TimeZone::UTC)
}

async fn step(step: &Value, stage: &Arc<Stage>, world: &World, first: &mut FirstWords, root: &Path) -> Option<Value> {
    let text = |name: &str| step[name].as_str();
    let ago = |ms: &Value| ms.as_i64().map(|ms| stage.now() - ms);
    if let Some(ms) = step["wait"].as_i64() {
        stage.clock.fetch_add(ms, Ordering::SeqCst);
        return None;
    }
    if let Some(all) = step["parts"].as_array() {
        let names = |text: &Value| {
            let parts = Part::of(text.as_str().unwrap());
            parts.into_iter().map(Part::name).collect::<Vec<_>>()
        };
        return Some(all.iter().map(|text| json!(names(text))).collect());
    }
    if let Some(it) = step.get("scene") {
        stage.clock.fetch_add(1, Ordering::SeqCst);
        *stage.scene.lock().unwrap() = Some(Scene {
            app: some(&it["app"]),
            private: it["private"] == true,
            owner: match it["owner"].as_str().unwrap() {
                "here" => Owner::Here,
                "away" => Owner::Away,
                _ => Owner::Locked,
            },
            full_screen: it["fullScreen"] == true,
            app_since: it["appSince"].as_i64().map(|ms| stage.now() - ms),
            owner_since: it["ownerSince"].as_i64().map(|ms| stage.now() - ms),
            at: stage.now(),
        });
        return None;
    }
    if let Some(reads) = step["reads"].as_object() {
        stage.reads.lock().unwrap().extend(reads.clone());
        return None;
    }
    if let Some(goals) = step["goals"].as_array() {
        stage.clock.fetch_add(1, Ordering::SeqCst);
        stage.goals.lock().unwrap().clone_from(goals);
        return None;
    }
    if let Some(question) = text("ask") {
        world.look(&Part::of(question), false).await;
        let told = world.about(question, Some(&picture(stage)));
        return Some(if told.is_empty() { Value::Null } else { json!(told) });
    }
    if let Some(task) = step["task"].as_array() {
        let plan: Vec<&str> = task[1].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        world.begin(task[0].as_str().unwrap(), &plan);
        return None;
    }
    if let Some(name) = text("step") {
        world.step(name);
        return None;
    }
    if let Some(name) = text("ended") {
        world.stepped(name, step["ok"] == true);
        return None;
    }
    if step["over"] == true {
        world.over();
        return None;
    }
    if let Some(what) = step.get("approval") {
        *stage.approval.lock().unwrap() = some(what);
        return None;
    }
    if step["state"] == true {
        return Some(json!(world.task()));
    }
    if let Some(tools) = step["failing"].as_array() {
        let tool = |tool: &Value| ToolPicture {
            name: some(&tool["name"]).unwrap(),
            standing: Standing::Fails,
            ok: tool["ok"].as_u64().unwrap(),
            failed: 4,
            failures_in_row: tool["failuresInRow"].as_u64().unwrap(),
            proof: Proof::Little,
        };
        *stage.failing.lock().unwrap() = tools.iter().map(tool).collect();
        return None;
    }
    if step["now"] == true {
        let scene = stage.scene.lock().unwrap().clone();
        return Some(json!({"facts": world.facts(scene.as_ref()), "goals": stage.open_goals()}));
    }
    if let Some(name) = step.get("offer") {
        let since = ago(&step["since"]);
        let about = text("about").unwrap();
        return Some(first.offer(kind(name), about, since, &**stage).await.as_json());
    }
    if step["view"] == true {
        return Some(json!(first.view()));
    }
    if step["again"] == true {
        *first = open(root, stage);
        return None;
    }
    if step["status"] == true {
        return Some(speak_first(first, "status", "", true));
    }
    if let Some(action) = text("say") {
        return Some(speak_first(first, action, "", true));
    }
    if let Some(verdict) = text("judge") {
        let id = first.view().words[0].id.clone();
        return Some(speak_first(first, verdict, &id, true));
    }
    if let Some(is) = step["waits"].as_bool() {
        stage.is_asked.store(is, Ordering::SeqCst);
        return None;
    }
    if let Some(is) = step["busy"].as_bool() {
        stage.is_busy.store(is, Ordering::SeqCst);
        return None;
    }
    if step["said"] == true {
        return Some(json!(*stage.said.lock().unwrap()));
    }
    if let Some(name) = step.get("words") {
        let told = stage.words(kind(name), text("about").unwrap_or_default(), ago(&step["since"]));
        return Some(json!(told));
    }
    if let Some(file) = text("file") {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join("first_words.json"), file).unwrap();
        *first = open(root, stage);
        return None;
    }
    panic!("an unknown step: {step}");
}

fn plain(value: &Value) -> Value {
    let mut text = value.to_string();
    for (rule, with) in [
        ("fw_[0-9a-z]+_[0-9a-z]+", "<fw>"),
        // The old one opens its file when it is first asked, a moment later.
        (r#""since":17984592000\d\d"#, r#""since":0"#),
        // The old one said "undefined/undefined GB" when it did not know, and "1 times".
        ("undefined/undefined GB", "?/? GB"),
        ("it failed 1 times in a row", "it failed the last time"),
    ] {
        text = Pattern::fixed(rule, "g").replace(&text, with);
    }
    serde_json::from_str(&text).unwrap()
}

#[tokio::test(start_paused = true)]
async fn now_is_told_the_same_way() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/now.jsonl");
    let mut bad = 0;
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let story: Value = serde_json::from_str(line).unwrap();
        let about = story["in"]["about"].as_str().unwrap();
        let root = folder("now");
        let stage = Arc::new(Stage::default());
        stage.clock.store(NOON, Ordering::SeqCst);
        let asked = stage.clone();
        let waiting = Arc::new(move || asked.approval.lock().unwrap().clone());
        let world = World::new(clock(&stage), stage.clone(), waiting);
        let mut first = open(&root, &stage);
        let mut old = story["out"].as_array().unwrap().iter();
        for one in story["in"]["steps"].as_array().unwrap() {
            let Some(new) = step(one, &stage, &world, &mut first, &root).await else {
                continue;
            };
            let (old, new) = (plain(old.next().unwrap()), plain(&new));
            if old != new {
                bad += 1;
                println!("## {about}: {one}\n   old {old}\n   new {new}");
            }
        }
        assert!(old.next().is_none(), "{about}");
        let _ = std::fs::remove_dir_all(&root);
    }
    assert_eq!(bad, 0, "answers that are other ones");
}

/// Counts its looks. Each takes a second.
#[derive(Default)]
struct Slow {
    looks: AtomicUsize,
}

impl Eyes for Slow {
    fn read(&self, _: Part) -> Later<'_, Result<(Seen, Option<i64>), String>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            self.looks.fetch_add(1, Ordering::SeqCst);
            Ok((Seen::Told(json!({ "openApps": [] })), None))
        })
    }
}

#[tokio::test(start_paused = true)]
async fn whoever_asks_meanwhile_gets_the_same_look() {
    let eyes = Arc::new(Slow::default());
    let began = tokio::time::Instant::now();
    let now: Time = Arc::new(move || NOON + i64::try_from(began.elapsed().as_millis()).unwrap());
    let world = World::new(now, eyes.clone(), Arc::new(|| None));
    let looks = || eyes.looks.load(Ordering::SeqCst);
    // The parts are read side by side, and each once for all who ask.
    let all = [Part::Apps, Part::System, Part::Browser];
    tokio::join!(world.look(&all, false), world.look(&all, false), world.look(&all, true));
    assert_eq!((looks(), began.elapsed()), (3, Duration::from_secs(1)));
    // Fresh enough, unless it must be a new look.
    world.look(&all, false).await;
    assert_eq!(looks(), 3);
    tokio::time::sleep(Duration::from_secs(5)).await;
    world.look(&[Part::Apps], true).await;
    assert_eq!(looks(), 4);
    // Something older never takes the place of what is known.
    world.know(Part::Apps, Seen::Told(json!({"unavailable": "old"})), NOON);
    assert!(!world.about("which windows are open", None).contains("old"));
    // What was read has no key in it.
    let key = "gsk_abcdefghijklmnopqrstuvwxyz0123";
    world.know(Part::Apps, Seen::Told(json!({"unavailable": key})), NOON + 60_000);
    let told = world.about("which windows are open", None);
    assert!(told.contains("not readable") && !told.contains(key), "{told}");
}

/// Seen on the owner's PC, 2027-01-02: "I don't have a self-aware layer, sir", while it was open.
#[test]
fn jarvis_knows_that_it_has_a_self_aware_layer() {
    let stage = Arc::new(Stage::default());
    let world = World::new(clock(&stage), stage.clone(), Arc::new(|| None));
    let picture = picture(&stage);
    for question in [
        "do you have a self-aware layer",
        "Are you self aware?",
        "tell me about your self awareness",
        "what are your parts",
        "what are you made of",
    ] {
        let told = world.about(question, Some(&picture));
        assert!(
            told.contains("self-aware layer") && told.contains("is running now"),
            "{question}: {told}"
        );
        assert!(told.contains("not consciousness"), "{told}");
        // Its last report may only be old: that it does not run is not known.
        assert!(
            world.about(question, None).contains("has not reported lately"),
            "{question}"
        );
    }
    for question in [
        "what are the parts of a car",
        "is a dog aware of itself",
        "tell me a story",
    ] {
        assert_eq!(world.about(question, Some(&picture)), "", "{question}");
    }
}

#[tokio::test(start_paused = true)]
async fn two_at_once_are_not_both_the_last_of_the_day() {
    let root = folder("two");
    let stage = Arc::new(Stage::default());
    stage.clock.store(NOON, Ordering::SeqCst);
    let goal = |id: &str| json!({"id": id, "kind": "temporary", "description": id, "status": "blocked", "blockedReason": "x", "updatedAt": NOON});
    *stage.goals.lock().unwrap() = vec![goal("a"), goal("b")];
    *stage.scene.lock().unwrap() = Some(Scene {
        app: None,
        private: false,
        owner: Owner::Here,
        full_screen: false,
        app_since: None,
        owner_since: None,
        at: NOON,
    });
    let first = open(&root, &stage);
    speak_first(&first, "speak", "", true);
    let offer = |id: &'static str| first.offer(Kind::GoalNeedsYou, id, None, &*stage);
    let (a, b) = tokio::join!(offer("a"), offer("b"));
    assert_eq!(a.as_json()["taken"], true);
    assert_eq!(b.as_json()["why"], "too soon after the last one");
    assert_eq!(stage.said.lock().unwrap().len(), 1);

    // On the disk: what kind and when, and not what was said.
    let file = std::fs::read_to_string(root.join("first_words.json")).unwrap();
    assert!(!file.contains("stuck"), "{file}");
    let id = first.view().words[0].id.clone();
    // An agent may ask, and nothing more.
    assert_eq!(speak_first(&first, "status", "", false)["mode"], "speak");
    for action in ["off", "unwanted"] {
        assert_eq!(speak_first(&first, action, &id, false)["success"], false);
    }
    assert_eq!(first.on_disk(&id).unwrap().1, None);
    // The night is the owner's night, wherever that is.
    let there = TimeZone::get("Asia/Karachi").unwrap();
    let first = FirstWords::open(&folder("night"), clock(&stage), there);
    stage.clock.store(NOON + 4 * 3_600_000 + 59 * 60_000, Ordering::SeqCst);
    let at_ten = first.offer(Kind::GoalNeedsYou, "a", None, &*stage).await;
    assert_eq!(at_ten.as_json()["taken"], true);
    stage.clock.store(NOON + 6 * 3_600_000, Ordering::SeqCst);
    let later = first.offer(Kind::GoalNeedsYou, "b", None, &*stage).await;
    assert_eq!(later.as_json()["why"], "quiet hours");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(start_paused = true)]
async fn a_locked_pc_does_not_tell_what_is_in_front() {
    let stage = Arc::new(Stage::default());
    let world = World::new(clock(&stage), stage.clone(), Arc::new(|| None));
    let scene = |owner| Scene {
        app: Some("chrome".into()),
        private: false,
        owner,
        full_screen: false,
        app_since: None,
        owner_since: None,
        at: NOON,
    };
    let told = |owner| json!(world.facts(Some(&scene(owner)))).to_string();
    assert!(told(Owner::Here).contains("chrome"));
    let locked = told(Owner::Locked);
    assert!(locked.contains("locked") && !locked.contains("chrome"), "{locked}");
    let private = Scene {
        private: true,
        ..scene(Owner::Here)
    };
    let private = json!(world.facts(Some(&private))).to_string();
    assert!(
        private.contains("A private program") && !private.contains("chrome"),
        "{private}"
    );
}

#[tokio::test(start_paused = true)]
async fn only_the_last_first_words_are_kept() {
    let root = folder("kept");
    let word = |n: i64| json!({"id": format!("fw_{n}"), "kind": "goal_needs_you", "about": "a", "at": NOON - 90 * 86_400_000 + n, "how": "shown", "verdict": null});
    let words: Vec<Value> = (0..205).map(word).collect();
    let file = json!({"v": 1, "mode": "show", "since": NOON, "words": words});
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("first_words.json"), file.to_string()).unwrap();
    let stage = Arc::new(Stage::default());
    stage.clock.store(NOON, Ordering::SeqCst);
    let first = open(&root, &stage);
    let kept = || {
        let file = std::fs::read_to_string(root.join("first_words.json")).unwrap();
        let file: Value = serde_json::from_str(&file).unwrap();
        file["words"].as_array().unwrap().len()
    };
    first.set(jarvis_health::first::Mode::Speak);
    assert_eq!(kept(), 200);
}
