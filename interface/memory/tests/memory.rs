//! The memory, held against tests/recordings/facts.jsonl and memory.jsonl: the
//! same lives of facts, with a clock the script moves.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use jarvis_base::settings::Settings;
use jarvis_core::words::delegation::Clock;
use jarvis_core::words::liking;
use jarvis_memory::context::{Depth, Wish, context};
use jarvis_memory::index::{Index, Near};
use jarvis_memory::likings::Likings;
use jarvis_memory::notes::Notes;
use jarvis_memory::polarity::{are_opposite, says_no};
use jarvis_memory::rules;
use jarvis_memory::store::{Fact, Forgotten, New, Store};
use jarvis_models::talk::Later;
use serde_json::{Value, json};

/// 2026-12-28, 12:00 UTC.
const NOON: i64 = 1_798_459_200_000;
const DAY: i64 = 86_400_000;

fn recorded(name: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(name);
    let text = std::fs::read_to_string(file).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// Numbers as the recording rounds them; 5 and 5.0 are the same.
fn rounded(x: f64, digits: i32) -> Value {
    let unit = 10f64.powi(digits);
    whole(json!((x * unit).round() / unit))
}

fn whole(value: Value) -> Value {
    match value {
        #[allow(clippy::cast_possible_truncation)]
        Value::Number(n) if n.as_f64().is_some_and(|x| x.fract() == 0.0) => json!(n.as_f64().unwrap() as i64),
        Value::Array(list) => list.into_iter().map(whole).collect(),
        Value::Object(fields) => fields.into_iter().map(|(k, v)| (k, whole(v))).collect(),
        other => other,
    }
}

#[test]
fn every_rule_about_facts_is_as_before() {
    let cases = recorded("facts.jsonl");
    let facts: Vec<&str> = cases.iter().filter_map(|case| case["in"]["fact"].as_str()).collect();
    assert!(facts.len() > 25);
    let (mut seen, mut pairs, mut opposites) = (0, 0, 0);
    for case in &cases {
        let (input, was) = (&case["in"], &case["out"]);
        let text = |name: &str| input[name].as_str();
        let now = if let Some(fact) = text("fact") {
            let about = rules::subjects(fact).into_iter().map(|(word, group)| match group {
                Some(group) => format!("{word} #{group}"),
                None => word,
            });
            json!({
                "one": rules::one(fact), "about": about.collect::<Vec<_>>(),
                "says": if says_no(fact) { "not" } else { "is" },
            })
        } else if let Some(newer) = text("newer") {
            pairs += 1;
            json!(rules::changes(newer, text("older").unwrap()))
        } else if let Some(pair) = input["opposite"].as_array() {
            opposites += 1;
            json!(are_opposite(pair[0].as_str().unwrap(), pair[1].as_str().unwrap()))
        } else if let Some(question) = text("question") {
            let fits = facts
                .iter()
                .map(|fact| ((*fact).to_owned(), rules::fits(question, fact)));
            let fits = fits.filter(|(_, n)| *n != 0.0).map(|(f, n)| (f, rounded(n, 6)));
            json!({"needs": rounded(rules::least_fit(question), 6), "fits": fits.collect::<serde_json::Map<_, _>>()})
        } else {
            whole(json!(liking::detect(text("said").unwrap())))
        };
        assert_eq!(now, *was, "{input}");
        seen += 1;
    }
    assert_eq!(seen, cases.len());
    // Pairs that are not in the recording change nothing.
    let each = || {
        facts
            .iter()
            .flat_map(|a| facts.iter().map(move |b| (*a, *b)))
            .filter(|(a, b)| a != b)
    };
    assert_eq!(each().filter(|(a, b)| rules::changes(a, b).is_some()).count(), pairs);
    assert_eq!(each().filter(|(a, b)| a < b && are_opposite(a, b)).count(), opposites);
}

/// The index as the script has it, and what it was told to remove.
#[derive(Default)]
struct Script {
    near: Mutex<Vec<Near>>,
    removed: Mutex<Vec<String>>,
}

impl Index for Script {
    fn search<'a>(&'a self, _: &'a str, _: usize) -> Later<'a, Result<Vec<Near>, String>> {
        Box::pin(async { Ok(self.near.lock().unwrap().clone()) })
    }
    fn add<'a>(&'a self, _: &'a str, _: &'a str) -> Later<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn remove<'a>(&'a self, text: &'a str) -> Later<'a, String> {
        self.removed.lock().unwrap().push(text.to_owned());
        Box::pin(async { "removed".into() })
    }
}

struct Life {
    store: Arc<Store>,
    index: Arc<Script>,
    clock: Arc<AtomicI64>,
    folder: PathBuf,
}

impl Drop for Life {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Life {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("jarvis-memory-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self::again(folder, NOON).unwrap()
    }

    fn again(folder: PathBuf, now: i64) -> std::io::Result<Self> {
        let clock = Arc::new(AtomicI64::new(now));
        let index = Arc::<Script>::default();
        let time = clock.clone();
        let store = Store::open(
            &folder,
            index.clone(),
            Arc::new(move || time.load(Ordering::SeqCst)),
            &Settings::default(),
        )?;
        Ok(Self {
            store: Arc::new(store),
            index,
            clock,
            folder,
        })
    }

    async fn ask(&self, question: &str) -> Value {
        let found = self.store.search(question, 5).await;
        found
            .iter()
            .map(|(fact, score)| json!([fact.fact, rounded(*score, 3)]))
            .collect()
    }

    async fn step(&self, step: &[Value]) -> Value {
        let word = |i: usize| step.get(i).and_then(Value::as_str).unwrap_or_default();
        let options = step.get(2).cloned().unwrap_or_default();
        match word(0) {
            "remember" => {
                let new = New {
                    fact: word(1),
                    source: options["source"].as_str().unwrap_or("conversation"),
                    importance: options["importance"].as_f64().unwrap_or(5.0),
                    confirmed: options["confirmed"] == true,
                };
                match self.store.remember(&new) {
                    Ok(()) => Value::Null,
                    Err(why) => json!({ "threw": why }),
                }
            }
            "ask" => {
                let near = options.as_array().into_iter().flatten().map(|near| Near {
                    text: near[0].as_str().unwrap().into(),
                    id: None,
                    score: near[1].as_f64().unwrap(),
                });
                *self.index.near.lock().unwrap() = near.collect();
                self.ask(word(1)).await
            }
            "past" => {
                let before = self.store.before(word(1), 3);
                let days = |b: &jarvis_memory::store::Before| rounded((b.until - b.from) as f64 / DAY as f64, 3);
                before
                    .iter()
                    .map(|b| json!({"fact": b.fact, "days": days(b)}))
                    .collect()
            }
            "plan" => {
                self.index.near.lock().unwrap().clear();
                json!(self.store.for_planning(word(1), 8).await)
            }
            "days" => {
                self.clock.fetch_add(step[1].as_i64().unwrap() * DAY, Ordering::SeqCst);
                Value::Null
            }
            "fade" => {
                let (faded, gone) = self.store.fade();
                json!({"decayed": faded, "removed": gone})
            }
            "forget" => match self.store.forget(None, word(1), 5).await {
                Forgotten::TooMany(n) => json!({ "tooMany": n }),
                Forgotten::Gone(gone) => {
                    let facts: Vec<&str> = gone.iter().map(|gone| gone.fact.as_str()).collect();
                    let index: Vec<&str> = gone.iter().map(|gone| gone.index.as_str()).collect();
                    json!({"removed": facts, "vectorIndex": index})
                }
            },
            "likes" => {
                let (facts, _) = self.store.all();
                let ids: Vec<String> = facts.into_iter().filter(|f| f.fact == word(1)).map(|f| f.id).collect();
                self.store.judge(&ids, options.as_f64().unwrap());
                Value::Null
            }
            _ => {
                self.store.say(word(1), word(2), false);
                Value::Null
            }
        }
    }
}

fn short(fact: &Fact) -> Value {
    let mut short = json!({
        "fact": fact.fact, "from": fact.source, "origin": fact.origin(), "importance": rounded(fact.importance, 3),
        "used": fact.access_count,
    });
    if fact.confirmed == Some(true) {
        short["confirmed"] = true.into();
    }
    short
}

#[tokio::test]
async fn every_life_of_facts_is_as_before() {
    let mut lives = 0;
    for (i, case) in recorded("memory.jsonl").iter().enumerate() {
        let Some(steps) = case["in"]["steps"].as_array() else {
            continue;
        };
        lives += 1;
        let (about, was) = (&case["in"]["about"], &case["out"]);
        // On purpose: the old brain kept what the web said beside the owner's own
        // word, and told both (`the_owners_own_word_stands_alone`).
        if about == "the web may not change what the owner said" {
            continue;
        }
        let life = Life::new(&i.to_string());
        for (n, step) in steps.iter().enumerate() {
            let step = step.as_array().unwrap();
            let got = life.step(step).await;
            if was["seen"].is_array() {
                let facts: Value = life.store.all().0.iter().map(short).collect();
                let before = &was["seen"][n];
                assert_eq!(whole(got), before["got"], "{about}, step {}", n + 1);
                assert_eq!(facts, before["facts"], "{about}, step {}", n + 1);
            }
        }
        let archived = life.store.all().1;
        let archived: Value = archived
            .iter()
            .map(|f| json!({"fact": f.fact, "reason": f.reason}))
            .collect();
        assert_eq!(archived, was["archived"], "{about}");
        let talk = life.store.lines(100);
        let talk: Value = talk
            .iter()
            .map(|l| json!(format!("{}: {}", l.role, jarvis_base::text::first(&l.content, 60))))
            .collect();
        // On purpose: what is put into the summary goes out of the talk. The old
        // brain took it out of the file, and kept it in its memory until the next start.
        if about == "a talk too long to keep" {
            let all = was["talk"].as_array().unwrap();
            assert_eq!(
                talk.as_array().unwrap()[..],
                all[all.len() - talk.as_array().unwrap().len()..]
            );
        } else {
            assert_eq!(talk, was["talk"], "{about}");
        }
        let summary = life.store.summary();
        let summary = summary.map(|s| jarvis_base::text::first(&s, 200).to_owned());
        assert_eq!(json!(summary), was["summary"], "{about}");
        assert_eq!(json!(life.store.in_short()), was["told"], "{about}");
    }
    assert!(lives >= 9, "{lives}");
}

#[tokio::test]
async fn the_owners_own_word_stands_alone() {
    let life = Life::new("own");
    let own = |fact| New {
        confirmed: true,
        ..New::said(fact)
    };
    let from = |source, fact| New {
        source,
        ..New::said(fact)
    };
    let facts = || -> Vec<String> { life.store.all().0.into_iter().map(|f| f.fact).collect() };
    life.store.remember(&own("User IS vegetarian")).unwrap();
    life.store.remember(&own("User LIVES_IN Lahore")).unwrap();
    for source in ["web", "agent", "goal_learning"] {
        for fact in ["User IS_NOT vegetarian", "User LIVES_IN Karachi"] {
            let why = life.store.remember(&from(source, fact)).unwrap_err();
            assert!(why.contains("the owner's own word is"), "{source}: {why}");
        }
    }
    assert_eq!(facts(), ["User IS vegetarian", "User LIVES_IN Lahore"]);
    // What does not say the opposite is kept, and the owner may change their mind.
    life.store
        .remember(&from("web", "User LIVES_IN Lahore, Pakistan"))
        .unwrap();
    life.store.remember(&own("User IS_NOT vegetarian")).unwrap();
    assert_eq!(
        facts(),
        [
            "User LIVES_IN Lahore",
            "User LIVES_IN Lahore, Pakistan",
            "User IS_NOT vegetarian"
        ]
    );
    // Said by the owner in passing: both stay until one is confirmed.
    life.store.remember(&New::said("User IS vegetarian")).unwrap();
    assert_eq!(facts().len(), 4);
}

#[tokio::test]
async fn the_context_for_a_model_is_as_before() {
    let facts: Vec<String> = recorded("facts.jsonl")
        .iter()
        .filter_map(|case| case["in"]["fact"].as_str().map(str::to_owned))
        .collect();
    let mut seen = 0;
    for case in recorded("memory.jsonl") {
        let Some(about) = case["in"]["context"].as_str() else {
            continue;
        };
        seen += 1;
        let life = Life::new(&format!("context{seen}"));
        for fact in &facts[4..24] {
            life.store.remember(&New::said(fact)).unwrap();
        }
        for i in 0..16 {
            let (role, what) = if i % 2 == 1 {
                ("assistant", "answer")
            } else {
                ("user", "question")
            };
            let text = format!("{what} {i} about tea {}", "and more ".repeat(i * 3));
            life.store.say(role, &text, i % 4 == 3);
        }
        let options = &case["in"]["options"];
        let wish = Wish {
            facts: options["includeHeavy"] == true,
            depth: match options["depthHint"].as_str() {
                Some("fast") => Depth::Fast,
                Some("deep") => Depth::Deep,
                _ => Depth::Balanced,
            },
            room: options["budgetOverride"]
                .as_u64()
                .map_or(Wish::default().room, |n| n as usize),
        };
        let clock = Clock {
            now_ms: NOON,
            zone: "UTC".into(),
        };
        let now = context(&life.store, "", &clock, "do I like tea", wish).await;
        let was = &case["out"];
        assert_eq!(json!(now.talk), was["shortTerm"], "{about}");
        assert_eq!(json!(now.facts), was["longTermFacts"], "{about}");
        let day = jarvis_base::pattern::Pattern::fixed(r"now=\w+ [\d-]+", "").replace(&now.whole, "now=<day>");
        let time = jarvis_base::pattern::Pattern::fixed(r"\b\d{1,2}:\d{2}\b", "g").replace(&day, "<time>");
        let sum = jarvis_base::pattern::Pattern::fixed(r"Total: \d+", "").replace(&time, "Total: <n>");
        assert_eq!(json!(sum), was["mergedContext"], "{about}");
    }
    assert_eq!(seen, 5);
}

// ── The file, and what a recording does not show ─────────────────────────────

fn file(life: &Life) -> PathBuf {
    life.folder.join("memory/jarvis_memory.json")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A file with everything the old brain writes, and more than this version knows.
const OLD: &str = include_str!("../../../tests/recordings/memory-file.json");

fn with_file(name: &str, text: &str) -> std::io::Result<Life> {
    let folder = std::env::temp_dir().join(format!("jarvis-memory-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("memory")).unwrap();
    std::fs::write(folder.join("memory/jarvis_memory.json"), text).unwrap();
    Life::again(folder, NOON)
}

#[tokio::test]
async fn a_file_of_the_old_brain_comes_back_as_it_was() {
    let life = with_file("old", OLD).unwrap();
    life.store.write().await;
    assert_eq!(whole(read(&file(&life))), whole(serde_json::from_str(OLD).unwrap()));
    // The way back: the file as it was before the first writing, made once.
    let copy = life.folder.join("memory/jarvis_memory.json.before-rust");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), OLD);
    life.store.remember(&New::said("User LIKES mangoes")).unwrap();
    life.store.write().await;
    let again = Life::again(life.folder.clone(), NOON).unwrap();
    assert_eq!(again.store.all().0.last().unwrap().fact, "User LIKES mangoes");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), OLD);
}

#[tokio::test]
async fn an_entry_nobody_can_read_is_kept_and_a_broken_file_is_not_touched() {
    let strange = json!({"longTerm": [{"id": "a", "fact": "User LIKES tea", "timestamp": NOON}, {"id": 5}, "x"], "shortTerm": null, "other": [1]});
    let life = with_file("strange", &strange.to_string()).unwrap();
    assert_eq!(life.ask("do I like tea").await[0][0], "User LIKES tea");
    life.store.write().await;
    let now = read(&file(&life));
    assert_eq!(now["longTerm"][1], json!({"id": 5}));
    assert_eq!((&now["longTerm"][2], &now["other"]), (&json!("x"), &json!([1])));

    for broken in ["{\"longTerm\": [", "", "[]"] {
        let folder = std::env::temp_dir().join(format!("jarvis-memory-broken-{}", std::process::id()));
        assert!(with_file("broken", broken).is_err(), "{broken}");
        let path = folder.join("memory/jarvis_memory.json");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

#[tokio::test]
async fn contradictions_of_an_old_file_are_cleared_and_the_newer_one_stays() {
    let fact = |id: &str, fact: &str, at: i64, source: &str| json!({"id": id, "fact": fact, "timestamp": at, "source": source});
    let old = json!({"longTerm": [
        fact("a", "User LIVES_IN Lahore", 1, "conversation"), fact("b", "User LIVES_IN Karachi", 2, "conversation"),
        fact("c", "User LIKES tea", 3, "conversation"), fact("d", "User DISLIKES tea", 4, "web"),
    ]});
    let life = with_file("sides", &old.to_string()).unwrap();
    let (facts, archive) = life.store.all();
    let names = |facts: &[Fact]| facts.iter().map(|f| f.id.clone()).collect::<String>();
    assert_eq!((names(&facts).as_str(), names(&archive).as_str()), ("bcd", "a"));
    assert_eq!(archive[0].reason.as_deref(), Some("a newer home (found at start)"));
    assert_eq!(archive[0].superseded_by.as_deref(), Some("b"));
}

/// Work that goes on beside the test has as long as a busy computer needs.
async fn soon(done: impl Fn() -> bool) -> bool {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !done() && std::time::Instant::now() < until {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    done()
}

#[tokio::test(start_paused = true)]
async fn it_is_written_when_it_is_quiet_and_at_the_end() {
    let life = Life::new("quiet");
    let stop = jarvis_base::stop::Stop::new();
    let (store, ends) = (life.store.clone(), stop.clone());
    let keeper = tokio::spawn(async move { store.keep(&ends).await });
    let wait = async |ms| tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    let written = || {
        std::fs::read_to_string(file(&life))
            .unwrap_or_default()
            .matches("\"fact\"")
            .count()
    };
    life.store.remember(&New::said("User LIKES tea")).unwrap();
    wait(1_900).await;
    assert_eq!(written(), 0);
    life.store.remember(&New::said("User OWNS a car")).unwrap();
    wait(1_900).await;
    assert_eq!(written(), 0, "it was not quiet");
    wait(400).await;
    tokio::time::resume(); // the disk has the real clock
    assert!(soon(|| written() == 2).await, "{} are written", written());
    life.store.remember(&New::said("User HAS a dog")).unwrap();
    stop.stop("the end");
    keeper.await.unwrap();
    assert_eq!(written(), 3);
}

#[tokio::test]
async fn the_same_in_other_words_makes_the_older_one_stronger() {
    let life = Life::new("same");
    life.store.remember(&New::said("User ENJOYS cricket")).unwrap();
    let stop = jarvis_base::stop::Stop::new();
    let (store, ends) = (life.store.clone(), stop.clone());
    let keeper = tokio::spawn(async move { store.keep(&ends).await });
    let near = |score| {
        vec![Near {
            text: "User ENJOYS cricket".into(),
            id: None,
            score,
        }]
    };
    for (fact, score, kept) in [
        ("User LOVES watching cricket", 0.96, 1),
        ("User HATES cricket now", 0.99, 2), // near, and yet the opposite
        ("User PLAYS cricket", 0.94, 3),
    ] {
        *life.index.near.lock().unwrap() = near(score);
        let new = New {
            confirmed: score == 0.96,
            ..New::said(fact)
        };
        life.store.remember(&new).unwrap();
        // Long enough to see one that is joined by mistake.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        soon(|| life.store.all().0.len() == kept).await;
        let facts = life.store.all().0;
        assert_eq!(facts.len(), kept, "{fact}: {facts:?}");
        if score == 0.96 {
            assert_eq!(facts[0].fact, "User ENJOYS cricket");
            assert!((facts[0].importance - 6.0).abs() < 1e-9 && facts[0].confirmed == Some(true));
        }
    }
    stop.stop("the end");
    keeper.await.unwrap();
}

#[tokio::test]
async fn the_least_important_goes_when_there_is_no_room() {
    let life = Life::new("room");
    for i in 0..500 {
        let fact = format!("Thing number{i} stands in the cellar");
        let new = New {
            importance: if i == 7 { 1.0 } else { 5.0 },
            confirmed: i == 9,
            ..New::said(&fact)
        };
        life.store.remember(&new).unwrap();
    }
    assert_eq!(life.store.all().0.len(), 500);
    life.store.remember(&New::said("User LIKES tea")).unwrap();
    let facts = life.store.all().0;
    assert_eq!(facts.len(), 500);
    assert!(!facts.iter().any(|f| f.fact.contains("number7 ")));
    assert!(
        facts[0].fact.contains("number9 "),
        "what the owner confirmed comes first"
    );
}

#[tokio::test]
async fn forgetting_never_takes_more_than_was_meant_and_is_written_at_once() {
    let life = Life::new("forget");
    for i in 0..6 {
        life.store.remember(&New::said(&format!("Cup {i} is blue"))).unwrap();
    }
    life.store.write().await;
    assert!(matches!(
        life.store.forget(None, "is blue", 5).await,
        Forgotten::TooMany(6)
    ));
    assert_eq!(life.store.all().0.len(), 6);
    assert!(matches!(life.store.forget(None, "Cup 3", 5).await, Forgotten::Gone(gone) if gone.len() == 1));
    let facts = read(&file(&life))["longTerm"].as_array().unwrap().len();
    assert_eq!(facts, 5, "a power cut now would bring it back");
}

#[tokio::test]
async fn what_an_agent_failed_at_is_not_told_as_a_fact() {
    let life = Life::new("failed");
    let new = New {
        source: "agent_failure",
        ..New::said("The printer in the cellar did not answer")
    };
    life.store.remember(&new).unwrap();
    assert_eq!(life.ask("printer cellar").await, json!([]));
}

#[tokio::test]
async fn what_was_true_before_is_told_from_the_latest_back() {
    let life = Life::new("before");
    for (city, importance) in [("Lahore", 10.0), ("Karachi", 1.0), ("Quetta", 5.0)] {
        let fact = format!("User LIVES_IN {city}");
        let new = New {
            importance,
            ..New::said(&fact)
        };
        life.store.remember(&new).unwrap();
        life.clock.fetch_add(DAY, Ordering::SeqCst);
    }
    let before = life.store.before("where do I live", 3);
    let before: Vec<&str> = before.iter().map(|b| b.fact.as_str()).collect();
    assert_eq!(before, ["User LIVES_IN Karachi", "User LIVES_IN Lahore"]);
}

#[tokio::test]
async fn the_index_finds_a_fact_by_its_number_when_its_words_have_changed() {
    let life = Life::new("number");
    life.store.remember(&New::said("User OWNS a red bicycle")).unwrap();
    let near = |id| {
        vec![Near {
            text: "User OWNS a bike".into(),
            id,
            score: 0.8,
        }]
    };
    *life.index.near.lock().unwrap() = near(None);
    assert_eq!(life.ask("what do I ride").await, json!([]));
    *life.index.near.lock().unwrap() = near(Some(life.store.all().0[0].id.clone()));
    assert_eq!(life.ask("what do I ride").await[0][0], "User OWNS a red bicycle");
}

#[tokio::test]
async fn a_deep_question_gets_more_facts_and_each_part_keeps_a_little_room() {
    let life = Life::new("deep");
    for i in 0..9 {
        life.store.remember(&New::said(&format!("Tea {i} is good"))).unwrap();
    }
    life.store.say("user", &"word ".repeat(100), false);
    let clock = Clock {
        now_ms: NOON,
        zone: "UTC".into(),
    };
    let wish = |depth, room| Wish {
        facts: true,
        depth,
        room,
    };
    for (depth, facts) in [(Depth::Deep, 8), (Depth::Balanced, 5)] {
        let now = context(&life.store, "", &clock, "is tea good", wish(depth, 2_400)).await;
        assert_eq!(now.facts.matches("• ").count(), facts);
    }
    let small = context(&life.store, "", &clock, "is tea good", wish(Depth::Fast, 10)).await;
    assert_eq!(small.talk.len(), 320 + "... [TRUNCATED]".len());
}

#[tokio::test]
async fn a_fact_is_in_the_archive_once() {
    let fact =
        |id: &str, fact: &str, at: i64| json!({"id": id, "fact": fact, "timestamp": at, "source": "conversation"});
    let (lahore, karachi) = (
        fact("a", "User LIVES_IN Lahore", 1),
        fact("b", "User LIVES_IN Karachi", 2),
    );
    let old = json!({"longTerm": [lahore, karachi], "superseded": [lahore]});
    let life = with_file("once", &old.to_string()).unwrap();
    let (facts, archive) = life.store.all();
    assert_eq!((facts.len(), archive.len()), (1, 1));
}

#[test]
fn two_noes_are_a_yes() {
    assert!(says_no("User DISLIKES tea") && !says_no("I do not dislike tea"));
    // Nothing in them says what they are about.
    assert!(!are_opposite("no", "yes"));
}

#[test]
fn the_diary_knows_the_tasks_of_a_day() {
    use jarvis_memory::diary::{Diary, day};
    use jiff::tz::TimeZone;
    let folder = std::env::temp_dir().join(format!("jarvis-diary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let clock = Arc::new(AtomicI64::new(NOON - DAY));
    let time = clock.clone();
    let diary = Diary::new(&folder, Arc::new(move || time.load(Ordering::SeqCst)));
    let zone = TimeZone::get("Asia/Karachi").unwrap();
    diary.write(
        "task_complete",
        "x",
        json!({"goal": "open notepad", "outcome": "success"}),
        4,
    );
    diary.write("user_input", "password: correct-horse-battery", json!({}), 3);
    // 19:30 UTC is after midnight for the owner.
    clock.store(NOON - DAY + 27_000_000, Ordering::SeqCst);
    diary.write(
        "task_failed",
        "x",
        json!({"goal": "find my keys", "outcome": "failure"}),
        8,
    );
    std::fs::OpenOptions::new()
        .append(true)
        .open(folder.join("episodes.jsonl"))
        .and_then(|mut f| std::io::Write::write_all(&mut f, b"{half a line\n"))
        .unwrap();
    let on = |text: &str| {
        let day = day(text, NOON, &zone).unwrap();
        let tasks = diary.tasks(Some(&day), None, 50, &zone);
        tasks
            .into_iter()
            .map(|t| format!("{} {}", t.asked, t.ended))
            .collect::<Vec<_>>()
    };
    assert_eq!(on("today"), ["find my keys failure"]);
    assert_eq!(on(" Yesterday"), ["open notepad success"]);
    assert_eq!(on("2026-12-24"), [""; 0]);
    assert_eq!(day("2026-13-24", NOON, &zone), None);
    assert_eq!(diary.tasks(None, Some("notepad"), 50, &zone).len(), 1);
    assert_eq!(diary.tasks(None, None, 1, &zone)[0].asked, "find my keys");
    let text = std::fs::read_to_string(folder.join("episodes.jsonl")).unwrap();
    assert!(!text.contains("correct-horse"));
    std::fs::remove_dir_all(folder).unwrap();
}

/// A little server in the place of the Python program.
fn serve(answers: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{Read as _, Write as _};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut asked = Vec::new();
        for (status, body) in answers {
            let (mut caller, _) = server.accept().unwrap();
            let mut text = String::new();
            let mut buffer = [0; 4096];
            loop {
                let n = caller.read(&mut buffer).unwrap();
                text.push_str(&String::from_utf8_lossy(&buffer[..n]));
                let length = text.to_lowercase();
                let length = length
                    .split("content-length: ")
                    .nth(1)
                    .and_then(|l| l.lines().next()?.parse::<usize>().ok());
                let body = text.split("\r\n\r\n").nth(1).map_or(0, str::len);
                if n == 0 || length.is_some_and(|length| body >= length) {
                    break;
                }
            }
            asked.push(text);
            let _ = write!(
                caller,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
        asked
    });
    (address, thread)
}

#[tokio::test]
async fn the_index_is_asked_with_the_word_both_know() {
    use jarvis_memory::index::Service;
    let folder = std::env::temp_dir().join(format!("jarvis-index-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let (address, server) = serve(vec![
        (
            200,
            r#"{"results":[{"text":"User LIKES tea","fact_id":"a","score":0.8},{"text":"x"}]}"#,
        ),
        (200, r#"{"embedding":[0.1]}"#),
        (200, r#"{"remaining":3}"#),
        (200, r#"{"error":"not there"}"#),
        (503, "{}"),
        (200, "no json"),
    ]);
    let index = Service::at(&address, &folder, &Settings::default());
    let near = index.near("tea", 3).await;
    assert_eq!((near.len(), near[0].id.as_deref(), near[0].score), (1, Some("a"), 0.8));
    assert_eq!(index.add("User LIKES tea", "a").await, Ok(()));
    assert_eq!(index.remove("x").await, "deleted");
    assert_eq!(index.remove("x").await, "error: not there");
    assert!(index.remove("x").await.starts_with("not reachable: "));
    assert!(index.near("tea", 3).await.is_empty());
    let asked = server.join().unwrap();
    // Nobody is there now.
    assert!(index.near("tea", 3).await.is_empty());

    let token = std::fs::read_to_string(index.token_file()).unwrap();
    assert_eq!(token.len(), 64);
    assert!(
        asked
            .iter()
            .all(|text| text.to_lowercase().contains(&format!("x-jarvis-token: {token}")))
    );
    assert!(asked[0].starts_with("POST /search ") && asked[0].ends_with(r#"{"query":"tea","top_k":3}"#));
    // The next program finds the same word.
    let again = Service::at(&address, &folder, &Settings::default());
    assert_eq!(std::fs::read_to_string(again.token_file()).unwrap(), token);
    std::fs::remove_dir_all(folder).unwrap();
}

struct Pc(Arc<AtomicI64>);

impl jarvis_core::request::around::World for Pc {
    fn clock(&self) -> Clock {
        Clock {
            now_ms: self.0.load(Ordering::SeqCst),
            zone: "Asia/Karachi".into(),
        }
    }
}

#[tokio::test]
async fn a_request_finds_the_talk_the_facts_and_the_tasks() {
    use jarvis_core::request::around::{End, Memory};
    use jarvis_memory::diary::Diary;
    use jarvis_memory::keeper::Keeper;
    use jarvis_models::talk::Role;
    let life = Life::new("keeper");
    let time = life.clock.clone();
    let diary = Arc::new(Diary::new(&life.folder, Arc::new(move || time.load(Ordering::SeqCst))));
    std::fs::create_dir_all(life.folder.join("vault/.obsidian")).unwrap();
    std::fs::write(life.folder.join("vault/Shop.md"), "The tea shop opens at nine.").unwrap();
    let vault = life.folder.join("vault");
    let settings = Settings::of([("JARVIS_OBSIDIAN_VAULT", vault.to_str().unwrap())]);
    let time = life.clock.clone();
    let now: jarvis_memory::store::Time = Arc::new(move || time.load(Ordering::SeqCst));
    let notes = Arc::new(Notes::new(&settings, &life.folder, now.clone()));
    let likings = Arc::new(Likings::new(notes.clone(), now));
    let world = Arc::new(Pc(life.clock.clone()));
    let memory = Arc::new(Keeper::new(life.store.clone(), diary, notes, likings, world));
    memory.remember(&New::said("User LIKES green tea")).unwrap();
    memory.add(Role::User, "do I like tea", false);
    memory.add(Role::Assistant, "You do, sir.", true);
    let lines = memory.lines(5);
    assert_eq!((lines.len(), lines[1].from_tools, lines[1].at), (2, true, NOON));
    assert!(lines[0].role == Role::User && lines[1].role == Role::Assistant);
    let long = memory.context("do I like tea", true).await;
    assert!(
        long.contains("[assistant, from tool results] You do, sir.") && long.contains("from you] User LIKES green tea")
    );
    assert!(long.contains("now=Monday 2026-12-28 17:00 local time (UTC+05:00, Asia/Karachi)"));
    assert!(
        memory
            .context("do I like tea", false)
            .await
            .contains("Skipped (fast/simple query).")
    );

    // The notes: found for a long answer, and written while JARVIS works.
    let long = memory.context("which shop has tea", true).await;
    assert!(long.contains("[SECOND BRAIN NOTES]") && long.contains("The tea shop opens at nine."));
    let stop = jarvis_base::stop::Stop::new();
    let (keeper, ends) = (memory.clone(), stop.clone());
    let work = tokio::spawn(async move { keeper.keep_notes(&ends).await });
    // The fact, and the folders: they are made as soon as there is a vault.
    for part in ["08 Memory Inbox/User LIKES green tea.md", "09 Templates"] {
        let part = vault.join("JARVIS").join(part);
        assert!(soon(|| part.exists()).await, "{} is in the vault", part.display());
    }
    memory.ended("open the door", &End::Failed("it is locked".into()));
    memory.ended("what is this", &End::AskedBack);
    memory.ended("open the window", &End::Done);
    // What is asked for before the end is still written.
    stop.stop("the end");
    work.await.unwrap();
    let log = std::fs::read_to_string(vault.join("JARVIS/07 Daily Logs/2026-12-28.md")).unwrap();
    assert!(
        log.contains("failed: open the door — it is locked\n- 12:00 done: open the window\n"),
        "{log}"
    );
    assert!(!log.contains("what is this"));
    memory.likings.learn("I like funny stories", false).unwrap();
    assert!(memory.likings("story").contains("Likes: funny stories"));
    assert_eq!(memory.tasks("today"), ["open the window", "open the door"]);
    assert!(memory.tasks("yesterday").is_empty() && memory.tasks("some day").is_empty());
}
