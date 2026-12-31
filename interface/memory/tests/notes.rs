//! The notes in the vault, held against tests/recordings/notes.jsonl and
//! vault.jsonl: the same steps, and every file after every step.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use jarvis_base::settings::Settings;
use jarvis_memory::likings::Likings;
use jarvis_memory::notes::{Keep, Lesson, Notes, kind_of};
use jarvis_memory::spaces::NewSpace;
use jarvis_memory::vault::{Head, Vault, Waiting, Written, parse, path_problem, render, safe_name};
use serde_json::{Map, Value, json};

/// 2026-12-28, 12:00 UTC.
const NOON: i64 = 1_798_459_200_000;
const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;

fn recorded(name: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(name);
    let text = std::fs::read_to_string(file).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// 5 and 5.0 are the same number.
fn whole(value: Value) -> Value {
    match value {
        #[allow(clippy::cast_possible_truncation)]
        Value::Number(n) if n.as_f64().is_some_and(|x| x.fract() == 0.0) => json!(n.as_f64().unwrap() as i64),
        Value::Array(list) => list.into_iter().map(whole).collect(),
        Value::Object(fields) => fields.into_iter().map(|(k, v)| (k, whole(v))).collect(),
        other => other,
    }
}

struct Life {
    work: PathBuf,
    clock: Arc<AtomicI64>,
    settings: Settings,
    notes: Arc<Notes>,
    likings: Likings,
}

impl Drop for Life {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

fn parts(work: &Path, settings: &Settings, clock: &Arc<AtomicI64>) -> (Arc<Notes>, Likings) {
    let time = clock.clone();
    let now: jarvis_memory::store::Time = Arc::new(move || time.load(Ordering::SeqCst));
    let notes = Arc::new(Notes::new(settings, work, now.clone()));
    let likings = Likings::new(notes.clone(), now);
    (notes, likings)
}

impl Life {
    fn new(name: &str) -> Self {
        let work = std::env::temp_dir().join(format!("jarvis-notes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("vault/.obsidian")).unwrap();
        let work = std::fs::canonicalize(work).unwrap();
        // Windows puts its own sign before a real path.
        let work = PathBuf::from(work.to_str().unwrap().trim_start_matches(r"\\?\"));
        let clock = Arc::new(AtomicI64::new(NOON));
        let settings = Settings::of([("JARVIS_OBSIDIAN_VAULT", work.join("vault").to_str().unwrap())]);
        let (notes, likings) = parts(&work, &settings, &clock);
        Self {
            work,
            clock,
            settings,
            notes,
            likings,
        }
    }

    fn again(&mut self) {
        (self.notes, self.likings) = parts(&self.work, &self.settings, &self.clock);
    }

    fn file(&self, path: &str) -> PathBuf {
        path.split('/').fold(self.work.join("vault"), |at, part| at.join(part))
    }

    fn put(&self, path: &str, text: &str) {
        let file = self.file(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn named(&self, value: Value) -> Value {
        match value {
            Value::String(text) => {
                let text = text.replace(self.work.to_str().unwrap(), "<work>");
                json!(text.replace(r"<work>\", "<work>/").replace(r"vault\a.md", "vault/a.md"))
            }
            Value::Array(list) => list.into_iter().map(|v| self.named(v)).collect(),
            Value::Object(fields) => fields.into_iter().map(|(k, v)| (k, self.named(v))).collect(),
            other => whole(other),
        }
    }

    /// Every file of the vault and of JARVIS's own folder, as the recording has them.
    fn files(&self) -> BTreeMap<String, Value> {
        fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out)
                } else {
                    out.push(path)
                }
            }
        }
        let mut files = Vec::new();
        walk(&self.work.join("vault"), &mut files);
        walk(&self.work.join("brain"), &mut files);
        let files = files.into_iter().map(|file| {
            let name = file
                .strip_prefix(&self.work)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&file).unwrap();
            let value = if name.ends_with(".jsonl") {
                let lines = text.lines().map(|line| {
                    let mut line: Map<String, Value> = serde_json::from_str(line).unwrap();
                    line.remove("at");
                    self.named(line.into())
                });
                lines.collect()
            } else if name.ends_with(".json") {
                self.named(serde_json::from_str(&text).unwrap())
            } else {
                json!(text)
            };
            (name, value)
        });
        files.collect()
    }

    fn step(&mut self, step: &[Value]) -> Value {
        let word = |i: usize| step.get(i).and_then(Value::as_str);
        let one = word(1).unwrap_or_default();
        let given = step.get(1).cloned().unwrap_or_default();
        let answer = |done: Result<Value, String>| done.unwrap_or_else(|why| json!({ "threw": why }));
        match step[0].as_str().unwrap() {
            "start" => json!(self.notes.begin()),
            "remember" => answer(keep(&self.notes, &given)),
            "forget" => answer(self.notes.forget(one).map(|done| json!(done))),
            "find" => found(&self.notes, one),
            "context" => json!(self.notes.for_a_task(one)),
            "organize" => answer(self.notes.tidy().map(|done| {
                let mut done = json!(done);
                done["inbox"] = json!(self.notes.in_the_inbox());
                done
            })),
            "space" => {
                let more = step.get(2).cloned().unwrap_or_default();
                let words = more["keywords"].as_array().into_iter().flatten();
                let wish = NewSpace {
                    description: more["description"].as_str(),
                    keywords: words.map(|word| word.as_str().unwrap().to_owned()).collect(),
                    kind: more["type"].as_str(),
                    discovered: false,
                    reason: "asked by the owner",
                };
                answer(self.notes.new_space(one, &wish).map(|space| json!(space.folder)))
            }
            "lesson" => {
                let place = &given["sourceLocation"];
                let place = match place["status"].as_str() {
                    Some("KNOWN") => format!("{}:{}", place["file"].as_str().unwrap(), place["line"]),
                    other => other.unwrap_or("UNKNOWN").to_owned(),
                };
                let text = |name: &str| given[name].as_str().unwrap();
                let checked = &given["verification"];
                let lesson = Lesson {
                    issue: text("issueId"),
                    signature: text("signature"),
                    component: text("component"),
                    summary: text("summary"),
                    category: text("category"),
                    came_back: given["recurrenceCount"].as_u64().unwrap(),
                    evidence: checked["evidence"].as_str().filter(|_| checked["passed"] == true),
                    place: &place,
                };
                answer(self.notes.learn(&lesson).map(|done| {
                    let mut done = json!(done);
                    done["known"] = json!(self.notes.lessons(5).len());
                    done
                }))
            }
            "did" => answer(self.notes.log(one, word(2).unwrap(), word(3)).map(|()| Value::Null)),
            "status" => json!(self.notes.status()),
            "sync" => {
                let (written, left, why) = self.notes.catch_up();
                let mut done = json!({"written": written, "left": left});
                if let Some(why) = why {
                    done["error"] = json!(why);
                }
                done
            }
            "learn" => answer(self.likings.learn(one, false).map(|done| json!(done))),
            "recall" => json!(self.likings.recall(one)),
            "unlike" => answer(self.likings.forget(one, word(2)).map(|done| json!(done))),
            "likings" => json!(self.likings.for_a_model(one)),
            "tidy" => answer(self.likings.tidy().map(|done| json!(done))),
            other => {
                match other {
                    "days" => {
                        self.clock.fetch_add(given.as_i64().unwrap() * DAY, Ordering::SeqCst);
                    }
                    "again" => {}
                    "owner" => self.put(one, word(2).unwrap()),
                    "remove" => std::fs::remove_file(self.file(one)).unwrap(),
                    "away" => std::fs::rename(self.work.join("vault"), self.work.join("vault-away")).unwrap(),
                    "back" => std::fs::rename(self.work.join("vault-away"), self.work.join("vault")).unwrap(),
                    "off" => self.settings = Settings::default().with("JARVIS_OBSIDIAN_VAULT", " "),
                    "bare" => std::fs::remove_dir(self.file(".obsidian")).unwrap(),
                    "note" => {
                        std::fs::create_dir(self.file(".obsidian")).unwrap();
                        self.put("a.md", "x");
                        let note = self.file("a.md");
                        self.settings = Settings::of([("JARVIS_OBSIDIAN_VAULT", note.to_str().unwrap())]);
                    }
                    other => panic!("no step {other}"),
                }
                self.again();
                Value::Null
            }
        }
    }
}

fn keep(notes: &Notes, given: &Value) -> Result<Value, String> {
    let text = |name: &str| given[name].as_str();
    let long = "x".repeat(20_001);
    let tags: Vec<&str> = given["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let new = Keep {
        text: text("text")
            .map(|t| if t == "20,001 letters x" { &long } else { t })
            .unwrap(),
        title: text("title"),
        kind: text("type"),
        source: text("source"),
        evidence: text("evidence"),
        tags: &tags,
        explicit: given["explicit"] == true,
    };
    notes.keep(&new).map(|kept| json!(kept))
}

fn found(notes: &Notes, question: &str) -> Value {
    let found = notes.search(question, 5).into_iter().map(|mut found| {
        found.score = (found.score * 1000.0).round() / 1000.0;
        json!(found)
    });
    whole(found.collect())
}

/// The old brain linked a new liking to the note it replaces, and wrote it a
/// second time in the same moment to take that link out. This one writes once.
fn written_once(text: &Value) -> Value {
    let Some(text) = text.as_str() else {
        return whole(text.clone());
    };
    let head = parse(text).0;
    let updated = format!("updated: \"{}\"\n", head.text("updated"));
    let text = text.replacen(&updated, "", 1);
    // So the time of the last change also stands in another line of the head.
    let again = head.get("updated").is_some() && head.get("updated") != head.get("created");
    json!(if again { format!("{updated}{text}") } else { text })
}

/// The first question on a slow disk was answered without the notes.
#[test]
fn notes_read_ahead_are_known_without_the_disk() {
    let life = Life::new("ahead");
    life.put("Mine/Garden.md", "The roses need water");
    let swap = || {
        // The same size and time: who knows the note already does not read it again.
        let file = life.file("Mine/Garden.md");
        let time = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::fs::write(&file, "The xxxxx need water").unwrap();
        let file = std::fs::File::options().write(true).open(file).unwrap();
        file.set_modified(time).unwrap();
    };
    life.notes.read_ahead();
    swap();
    assert_eq!(life.notes.search("what do the roses need", 5).len(), 1);
    // A note that has changed since is read again.
    life.put("Mine/Garden.md", "The tulips are in the cellar now");
    assert!(life.notes.search("roses", 5).is_empty());
    assert_eq!(life.notes.search("tulips", 5).len(), 1);
}

#[test]
fn a_short_word_finds_its_note() {
    let life = Life::new("short");
    let keep = |text| {
        let new = Keep {
            text,
            explicit: true,
            ..Keep::default()
        };
        life.notes.keep(&new).unwrap();
    };
    keep("Green tea is bought in the shop at the corner");
    keep("The team meets on Mondays");
    keep("The red car needs new tyres");
    let first = |question: &str| {
        let found = life.notes.search(question, 5);
        (
            found.len(),
            found.first().map(|one| one.title.clone()).unwrap_or_default(),
        )
    };
    let (n, title) = first("where do I buy tea");
    assert!(n == 1 && title.starts_with("Green tea"), "{n} {title}");
    let (n, title) = first("what about my car?");
    assert!(n == 1 && title.starts_with("The red car"), "{n} {title}");
    assert_eq!(
        first("say it now, one day"),
        (0, String::new()),
        "words that say nothing"
    );
}

#[test]
fn every_life_of_a_vault_is_as_before() {
    let mut life: Option<(String, Life, BTreeMap<String, Value>)> = None;
    let (mut lives, mut steps) = (0, 0);
    let mut over: Option<String> = None;
    for case in recorded("vault.jsonl") {
        let about = case["in"]["life"].as_str().unwrap();
        // On purpose: the old brain cannot read its own quotes back
        // (`quotes_in_a_liking_come_back_as_they_were`).
        if about == "a liking with quotes in it" {
            continue;
        }
        if life.as_ref().is_none_or(|(name, ..)| name != about) {
            lives += 1;
            life = Some((about.to_owned(), Life::new(&format!("life{lives}")), BTreeMap::new()));
        }
        let (_, life, before) = life.as_mut().unwrap();
        life.clock.fetch_add(MINUTE, Ordering::SeqCst);
        let step = case["in"]["step"].as_array().unwrap();
        let got = life.step(step);
        let was = &case["out"];
        // On purpose: every fact about the owner begins with "User", and the old brain
        // took that for a subject. From here on this life goes another way.
        if was["got"]["newCategory"] == "User" {
            assert_eq!((&got["category"], &got["newCategory"]), (&json!("inbox"), &Value::Null));
            assert!(
                life.files()
                    .keys()
                    .all(|name| !name.contains("/User/") && !name.contains("User Index"))
            );
            over = Some(about.to_owned());
        }
        if over.as_deref() == Some(about) {
            continue;
        }
        assert_eq!(life.named(got), whole(was["got"].clone()), "{about}: {step:?}");
        steps += 1;
        let after = life.files();
        if !matches!(step[0].as_str(), Some("away" | "back")) {
            let changed: Vec<&String> = after
                .iter()
                .filter(|(k, v)| before.get(*k) != Some(v))
                .map(|(k, _)| k)
                .collect();
            let files = was["files"].as_object().cloned().unwrap_or_default();
            for (name, text) in &files {
                let now = after.get(name).unwrap_or(&Value::Null);
                assert_eq!(written_once(now), written_once(text), "{about}: {step:?}: {name}");
            }
            assert_eq!(changed, files.keys().collect::<Vec<_>>(), "{about}: {step:?}");
            let gone: Value = before
                .keys()
                .filter(|name| !after.contains_key(*name))
                .map(|n| json!(n))
                .collect();
            let were = was["gone"].as_array().cloned().unwrap_or_default();
            assert_eq!(gone, Value::from(were), "{about}: {step:?}");
        }
        *before = after;
    }
    assert!(lives >= 13 && steps > 160, "{lives} {steps}");
}

#[test]
fn notes_names_and_paths_are_as_before() {
    let life = Life::new("notes");
    life.put("my own note.md", "I wrote this about bananas and routers.\n");
    let time = jarvis_base::pattern::Pattern::fixed(r"\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b", "g");
    let mut seen = 0;
    for case in recorded("notes.jsonl") {
        let (input, was) = (&case["in"], &case["out"]);
        let text = |name: &str| input[name].as_str();
        let answer = |done: Result<Value, String>| done.unwrap_or_else(|why| json!({ "threw": why }));
        let now =
            if input.get("start").is_some() {
                life.named(json!(life.notes.begin()))
            } else if input.get("files").is_some() {
                let files = life.files().into_keys();
                files
                    .filter_map(|name| name.strip_prefix("vault/").map(|name| json!(name)))
                    .collect()
            } else if let Some(note) = input.get("remember") {
                life.clock.fetch_add(MINUTE, Ordering::SeqCst);
                let given = |name: &str| note[name].as_str();
                let long = "x".repeat(20_001);
                let words = given("text")
                    .map(|t| if t == "20,001 letters x" { &*long } else { t })
                    .unwrap();
                let name = given("title").unwrap_or_default();
                let (space, score, reason) = life.notes.classify(words, name, given("type"));
                answer(keep(&life.notes, note).map(
                    |kept| json!({"fits": {"category": space.id, "score": score, "reason": reason}, "result": kept}),
                ))
            } else if let Some(file) = text("file").or(text("owners")) {
                let text = std::fs::read_to_string(life.file(file)).unwrap();
                json!(if text.contains("jarvis_id") {
                    time.replace(&text, "<time>")
                } else {
                    text
                })
            } else if let Some(question) = text("find") {
                json!({"found": found(&life.notes, question), "forTheModel": life.notes.for_a_task(question)})
            } else if let Some(fact) = text("forget") {
                answer(life.notes.forget(fact).map(|done| json!(done)))
            } else if let Some(name) = text("fileName") {
                answer(safe_name(name, 80).map(|name| json!(name)))
            } else if let Some(path) = text("notePath") {
                json!(path_problem(path))
            } else {
                let (head, body) = parse(text("note").unwrap());
                json!({"meta": head, "body": body, "again": render(&head, &body)})
            };
        assert_eq!(whole(now), whole(was.clone()), "{input}");
        seen += 1;
    }
    assert_eq!(seen, 52);
}

#[test]
fn quotes_in_a_liking_come_back_as_they_were() {
    let mut life = Life::new("quotes");
    let mut learn = |said: &str| {
        life.clock.fetch_add(MINUTE, Ordering::SeqCst);
        life.step(&[json!("learn"), json!(said)])
    };
    assert_eq!(learn("I like \"dark\" stories")["status"], "saved");
    assert_eq!(learn("I like \"dark\" stories")["status"], "unchanged");
    assert_eq!(learn("I don't like \"dark\" stories")["status"], "superseded");
    assert!(life.likings.for_a_model("story").contains("Dislikes: \"dark\" stories"));
    let folder = life.file("JARVIS/03 Preferences");
    // Two notes, the index, and no third one.
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 3);

    // What a person wrote by hand is taken as it is.
    let (head, _) = parse("---\na: \"C:\\dir\"\nb: \"it's\"\n---\n");
    assert_eq!((head.text("a").as_str(), head.text("b").as_str()), ("C:\\dir", "it's"));
    let head = Head::default().with("a", "one \\ \"two\"\nthree");
    assert_eq!(parse(&render(&head, "x")), (head, "x".into()));
}

#[test]
fn the_vault_itself_refuses_what_is_not_ours() {
    let life = Life::new("refuses");
    let vault = life.notes.vault.open().unwrap();
    let at = &life.notes.vault;
    let write = |path: &str, id: &str, body: &str| at.write(&vault, path, id, &Head::default(), body);
    write("A.md", "a", "one").unwrap();
    assert!(
        write("A.md", "b", "two").unwrap_err().contains("did not write"),
        "another note of ours"
    );
    assert_eq!(write("A.md", "a", "one"), Ok(Written::Same));
    write("Key.md", "k", "my password: correct-horse-battery").unwrap();
    assert!(
        !std::fs::read_to_string(life.file("JARVIS/Key.md"))
            .unwrap()
            .contains("correct-horse")
    );
    let large = "word ".repeat(110_000);
    assert!(
        write("Large.md", "l", &large)
            .unwrap_err()
            .contains("larger than 512 KB")
    );
    life.put("JARVIS/Mine.md", "mine");
    assert!(
        at.shift(&vault, "Mine.md", "B.md")
            .unwrap_err()
            .contains("not a JARVIS note")
    );
    assert!(
        at.shift(&vault, "A.md", "Mine.md")
            .unwrap_err()
            .contains("already exists")
    );
    let waits = Waiting {
        op: "write".into(),
        path: "C.md".into(),
        content: "my password: correct-horse-battery".into(),
        meta: None,
        id: None,
        at: String::new(),
    };
    at.wait(waits).unwrap();
    let text = std::fs::read_to_string(life.work.join("brain/outbox.jsonl")).unwrap();
    assert!(!text.contains("correct-horse"));
}

#[cfg(unix)]
#[test]
fn a_vault_nobody_may_write_is_said_to_be_so() {
    use std::os::unix::fs::PermissionsExt as _;
    let life = Life::new("readonly");
    let vault = life.work.join("vault");
    std::fs::set_permissions(&vault, std::fs::Permissions::from_mode(0o555)).unwrap();
    let why = life.notes.vault.open().unwrap_err().why;
    std::fs::set_permissions(&vault, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(why.contains("permissions"), "{why}");
}

fn own_space(life: &Life, name: &str, words: &[&str]) -> Result<String, String> {
    let wish = NewSpace {
        keywords: words.iter().map(|word| (*word).to_owned()).collect(),
        reason: "a test",
        ..NewSpace::default()
    };
    life.notes.new_space(name, &wish).map(|space| space.folder)
}

#[test]
fn spaces_have_their_limits() {
    let life = Life::new("limits");
    // The inbox is for what has no space, and is never chosen by its name.
    assert_eq!(life.notes.classify("my memory of the inbox", "", None).0.id, "inbox");
    assert_eq!(life.notes.classify("my memory of the inbox", "", None).1, 0.0);
    let many: Vec<String> = (0..30).map(|i| format!("word{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    own_space(&life, "Number zero", &many).unwrap();
    assert_eq!(life.notes.space("number_zero").unwrap().keywords.len(), 20);
    for i in 1..40 {
        let letter = |i: usize| char::from(b'a' + u8::try_from(i).unwrap());
        let name = format!("Subj{}{}", letter(i / 26), letter(i % 26));
        own_space(&life, &name, &[]).unwrap();
    }
    assert!(own_space(&life, "Another", &[]).unwrap_err().contains("limit of 40"));
}

#[test]
fn the_smaller_of_two_spaces_goes_into_the_larger() {
    let life = Life::new("merge");
    own_space(&life, "Boats", &["boats", "sails", "ropes"]).unwrap();
    own_space(&life, "Yachts", &["sails", "ropes", "boats"]).unwrap();
    for text in ["Boats need sails and ropes.", "New sails and ropes for boats."] {
        let new = Keep {
            text,
            ..Keep::default()
        };
        assert_eq!(life.notes.keep(&new).unwrap().category.as_deref(), Some("boats"));
    }
    assert_eq!(life.notes.tidy().unwrap().merged, ["Yachts → Boats"]);
}

#[test]
fn a_list_of_spaces_from_a_later_jarvis_is_not_read_as_ours() {
    let life = Life::new("later");
    let folder = life.work.join("brain");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("registry.json"),
        r#"{"schemaVersion":2,"categories":[],"initializedAt":"x"}"#,
    )
    .unwrap();
    assert!(!life.notes.has_begun());
}

#[test]
fn of_the_decisions_the_last_five_hundred_are_kept() {
    let life = Life::new("decisions");
    let folder = life.work.join("brain");
    std::fs::create_dir_all(&folder).unwrap();
    let one = |i| json!({"at": "", "kind": "moved", "subject": format!("{i}"), "reason": ""});
    let list: Value = (0..600).map(one).collect();
    let text = json!({"schemaVersion": 1, "categories": [], "decisions": list, "fromLater": true});
    std::fs::write(folder.join("registry.json"), text.to_string()).unwrap();
    assert!(life.notes.begin().ok);
    let text = std::fs::read_to_string(folder.join("registry.json")).unwrap();
    let now: Value = serde_json::from_str(&text).unwrap();
    let list = now["decisions"].as_array().unwrap();
    assert_eq!((list.len(), &list[0]["subject"]), (500, &json!("101")));
    assert_eq!(now["fromLater"], true);
}

#[test]
fn forgetting_keeps_the_note_that_says_the_opposite() {
    let life = Life::new("opposite");
    // A note from before the "not" was part of its number.
    let id = jarvis_memory::vault::number_of("mem", "user vegetarian");
    let note = format!(
        "---\njarvis_kind: memory\njarvis_managed: true\njarvis_id: {id}\n---\n# A\n\nThe user is not vegetarian\n"
    );
    life.put("JARVIS/08 Memory Inbox/A.md", &note);
    assert_eq!(life.notes.forget("User IS vegetarian").unwrap().status, "none");
    assert_eq!(life.notes.forget("User IS_NOT vegetarian").unwrap().status, "forgotten");
}

#[test]
fn the_log_of_a_day_and_the_text_for_a_model_have_an_end() {
    let life = Life::new("ends");
    for i in 0..205 {
        life.notes.log(&format!("task {i}"), "success", None).unwrap();
    }
    let log = std::fs::read_to_string(life.file("JARVIS/07 Daily Logs/2026-12-28.md")).unwrap();
    assert_eq!(log.matches("\n- ").count(), 200);
    for i in 0..4 {
        life.put(&format!("Harbour {i}.md"), &format!("harbour {}", "long ".repeat(200)));
    }
    let text = life.notes.for_a_task("harbour");
    assert!(
        text.matches("- Harbour").count() == 4 && text.len() < 1_600,
        "{}",
        text.len()
    );
    // A note the owner changes is read again.
    life.put("Harbour 0.md", "nothing about water, but a lighthouse");
    assert!(
        life.notes
            .search("lighthouse", 5)
            .iter()
            .any(|found| found.path == "Harbour 0.md")
    );
}

#[test]
fn what_is_said_about_stories_is_stronger_than_what_is_said_about_all() {
    let life = Life::new("stronger");
    let note = |subject: &str, stance: &str, phrase: &str| {
        format!(
            "---\ntype: preference\nmemory_domain: creative\nsubject: {subject}\nstance: {stance}\ntopic: horror\nphrase: {phrase}\nstatus: active\n---\nx\n"
        )
    };
    life.put("JARVIS/03 Preferences/A.md", &note("creative", "like", "horror"));
    life.put(
        "JARVIS/03 Preferences/B.md",
        &note("story", "dislike", "horror stories"),
    );
    let view = life.likings.view("story");
    assert_eq!(
        (view.likes.len(), view.dislikes, view.unclear.len()),
        (0, vec!["horror stories".to_owned()], 0)
    );
    assert_eq!(life.likings.view("poem").likes, ["horror"]);
    // "Remember" is a yes to every question.
    let learned = life.likings.learn("I love science fiction", true).unwrap();
    assert_eq!(learned.status, "saved");
    let text = std::fs::read_to_string(life.file("JARVIS/03 Preferences/Likes science fiction.md")).unwrap();
    assert!(text.contains("saved (asked to remember)") && text.contains("**Confidence:** 1\n"));
}

#[test]
fn a_note_too_large_to_read_is_not_ours_and_stays() {
    let life = Life::new("large");
    let large = "My long diary.\n".repeat(20_000);
    life.put("JARVIS/08 Memory Inbox/Memory Inbox Index.md", &large);
    assert!(life.notes.begin().ok);
    let text = std::fs::read_to_string(life.file("JARVIS/08 Memory Inbox/Memory Inbox Index.md")).unwrap();
    assert_eq!(text, large);
}

#[test]
fn a_damaged_line_of_what_waits_does_not_stop_the_others() {
    let life = Life::new("waits");
    let line = r#"{"op":"write","path":"08 Memory Inbox/A.md","content":"A","id":"mem-1","at":""}"#;
    std::fs::create_dir_all(life.work.join("brain")).unwrap();
    let file = life.work.join("brain/outbox.jsonl");
    std::fs::write(&file, format!("{{half\n{line}\n")).unwrap();
    let (written, left, why) = life.notes.catch_up();
    assert_eq!((written, left), (1, 1));
    assert!(why.unwrap().contains("damaged"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{half\n");
    assert!(life.file("JARVIS/08 Memory Inbox/A.md").exists());
}

#[test]
fn nothing_is_read_or_written_outside_the_vault() {
    let life = Life::new("outside");
    let vault = life.notes.vault.open().unwrap();
    std::fs::write(life.work.join("secret.md"), "harbour secret").unwrap();
    for path in ["../secret.md", "a/../../secret.md", "/etc/hosts"] {
        assert!(life.notes.vault.any(&vault, path).is_none(), "{path}");
        assert!(life.notes.vault.place(&vault, path).is_err(), "{path}");
    }
}

/// Links are made without special rights only here.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_vault_is_not_followed() {
    use std::os::unix::fs::symlink;
    let head = Head::default();
    let life = Life::new("links");
    let vault = life.notes.vault.open().unwrap();
    let out = life.work.join("out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("secret.md"), "harbour").unwrap();
    symlink(&out, vault.join("elsewhere")).unwrap();
    symlink(out.join("secret.md"), vault.join("one.md")).unwrap();
    assert!(life.notes.vault.any(&vault, "elsewhere/secret.md").is_none());
    assert!(life.notes.vault.any(&vault, "one.md").is_none());
    assert!(life.notes.search("harbour", 5).is_empty());

    std::fs::create_dir(vault.join("JARVIS")).unwrap();
    symlink(&out, vault.join("JARVIS/03 Preferences")).unwrap();
    let done = life
        .notes
        .vault
        .write(&vault, "03 Preferences/new/A.md", "x", &head, "A");
    assert!(done.unwrap_err().contains("a link out of the JARVIS folder"));
    std::fs::remove_file(vault.join("JARVIS/03 Preferences")).unwrap();
    std::fs::remove_dir(vault.join("JARVIS")).unwrap();
    symlink(&out, vault.join("JARVIS")).unwrap();
    let began = life.notes.begin();
    assert!(!began.ok && began.message.contains("a link out of the vault"));
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
}

#[test]
fn a_vault_that_is_a_link_itself_is_used() {
    let life = Life::new("same");
    let named = life.work.join("vault").join("..").join("vault");
    let vault = Vault::new(
        &Settings::of([("JARVIS_OBSIDIAN_VAULT", named.to_str().unwrap())]),
        &life.work,
    );
    assert_eq!(vault.open().unwrap(), life.work.join("vault"));
}

#[test]
fn only_facts_of_some_weight_from_the_right_place_go_to_the_vault() {
    assert_eq!(kind_of("conversation", 5.0), Some(None));
    assert_eq!(kind_of("lesson", 8.0), Some(Some("experience")));
    assert_eq!(kind_of("agents", 5.0), Some(Some("knowledge")));
    assert_eq!((kind_of("owner", 4.9), kind_of("agent_failure", 9.0)), (None, None));
}
