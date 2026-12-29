//! What a story does not show: files of another time, very many problems, and
//! what happens at the same moment.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_health::heal::{Later, Runs, Status, Voice, Voices, Waits};
use jarvis_health::improve::named_in;
use jarvis_health::ledger::{Did, Ledger, Part};
use jarvis_health::mirror::{Mirror, Mirrored, Notes, Nowhere};
use jarvis_health::own::{Looked, Mode, Own, Said};
use jarvis_health::place::{Code, Where};
use jarvis_health::problems::{Failure, Problem, Problems, State, With};
use serde_json::{Value, json};

const NOON: i64 = 1_798_459_200_000;
const DAY: i64 = 24 * 3_600_000;

fn folder(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("problems-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn clock() -> (Arc<AtomicI64>, jarvis_health::Time) {
    let clock = Arc::new(AtomicI64::new(NOON));
    let at = clock.clone();
    (clock, Arc::new(move || at.load(Ordering::SeqCst)))
}

fn broke(part: &str, why: &str) -> Failure {
    Failure {
        part: part.into(),
        message: why.into(),
        pipeline: Part::named(part).map(|part| part.name().to_owned()),
        ..Failure::default()
    }
}

fn file(root: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(root.join("issues.json")).unwrap()).unwrap()
}

#[test]
fn a_file_of_todays_brain_stays_what_it_is() {
    let root = folder("today");
    let recorded = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/health.jsonl");
    let recorded = std::fs::read_to_string(recorded).unwrap();
    let story = recorded
        .lines()
        .find(|line| line.contains("many things at once"))
        .unwrap();
    let story: Value = serde_json::from_str(&story.replace("<time>", "10:00")).unwrap();
    let mut issues = story["out"].as_array().unwrap().last().unwrap().clone();
    issues[0]["environment"] = json!({"platform": "win32", "node": "v24", "commit": "abc"});
    issues[0]["diagnosis"]["something"] = json!([1]);
    let whole = json!({"schemaVersion": 1, "issues": issues});
    std::fs::write(root.join("issues.json"), whole.to_string()).unwrap();
    let (_, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    assert_eq!(problems.trouble(), None);
    let new = problems.note(&broke("orchestrator", "something new"));
    assert!(new.is_new);
    problems.save();
    let after = file(&root);
    let count = issues.as_array().unwrap().len();
    assert_eq!(
        after["issues"].as_array().unwrap()[..count],
        issues.as_array().unwrap()[..]
    );
    assert_eq!(after["issues"].as_array().unwrap().len(), count + 1);
}

#[test]
fn a_file_that_cannot_be_read_is_never_lost() {
    let root = folder("broken");
    let (_, now) = clock();
    let open = || Problems::open(root.clone(), &root, Arc::new(Nowhere), now.clone());
    for text in [
        "{\"schemaVersion\":1,\"iss",
        "[]",
        "{\"schemaVersion\":1,\"issues\":[{\"issueId\":5}]}",
    ] {
        std::fs::write(root.join("issues.json"), text).unwrap();
        let problems = open();
        assert!(
            problems
                .trouble()
                .unwrap()
                .contains("it was moved to issues.json.corrupt-")
        );
        assert_eq!(
            std::fs::read_to_string(root.join(format!("issues.json.corrupt-{NOON}"))).unwrap(),
            text
        );
        problems.note(&broke("x", "it broke"));
        problems.save();
        assert_eq!(file(&root)["issues"].as_array().unwrap().len(), 1);
    }
    // One of a later JARVIS is not touched at all.
    let later = "{\"schemaVersion\":2,\"issues\":[]}";
    std::fs::write(root.join("issues.json"), later).unwrap();
    let problems = open();
    assert!(problems.trouble().unwrap().contains("schema version 2"));
    problems.note(&broke("x", "it broke"));
    problems.save();
    assert_eq!(problems.active().len(), 1);
    assert_eq!(std::fs::read_to_string(root.join("issues.json")).unwrap(), later);
}

#[test]
fn it_does_not_grow_for_ever() {
    let root = folder("large");
    let (clock, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let id = problems.note(&broke("x", "it broke")).issue.issue_id;
    for n in 0..60 {
        clock.fetch_add(1_000, Ordering::SeqCst);
        let request = Some(format!("req-{n}"));
        let one = Failure {
            request,
            ..broke("x", "it broke")
        };
        problems.note(&one);
        let _ = problems.turn(&id, State::Blocked, "a", &With::default());
        let _ = problems.turn(&id, State::Open, "b", &With::default());
    }
    let issue = problems.get(&id).unwrap();
    assert_eq!((issue.occurrence_count, issue.recent.len()), (61, 20));
    assert_eq!((issue.correlation_ids.len(), issue.history.len()), (50, 100));
    assert_eq!(issue.correlation_ids.last().unwrap(), "req-59");
    // More than one sentence of a very long error is not kept.
    let long = problems.note(&broke("y", &"word ".repeat(500))).issue;
    assert_eq!(long.recent[0].message.chars().count(), 500);

    // Of what is over, the oldest goes.
    let mut names = Vec::new();
    for n in 0..1_003 {
        clock.fetch_add(1_000, Ordering::SeqCst);
        let part = format!(
            "part-{}",
            ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"][n % 10].repeat(n / 10 + 1)
        );
        let id = problems.note(&broke(&part, "it broke")).issue.issue_id;
        problems.turn(&id, State::Cancelled, "x", &With::default()).unwrap();
        names.push(id);
    }
    problems.save();
    assert!(problems.get(&names[2]).is_none() && problems.get(&names[3]).is_some());
    assert!(problems.get(&id).is_some(), "an open one stays");

    // The long list is put aside when it is too long, and the last ten are kept.
    for n in 0..12 {
        std::fs::write(root.join(format!("occurrences-{n:02}.jsonl")), "old").unwrap();
    }
    std::fs::write(root.join("occurrences.jsonl"), "x".repeat(2 * 1024 * 1024 + 1)).unwrap();
    problems.note(&broke("x", "it broke"));
    assert_eq!(problems.times(&id).len(), 1, "a new list has begun");
    let old = std::fs::read_dir(&root).unwrap().flatten();
    let old = old.filter(|one| one.file_name().to_str().unwrap().starts_with("occurrences-"));
    assert_eq!(old.count(), 10);
    assert!(!root.join("occurrences-02.jsonl").exists() && root.join("occurrences-03.jsonl").exists());
}

#[test]
fn how_bad_it_is_and_whose_request_it_was() {
    let root = folder("bad");
    let (_, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let severity = |why: &str, times: usize| {
        for _ in 1..times {
            problems.note(&broke("x", why));
        }
        problems.note(&broke("x", why)).issue.severity.name()
    };
    assert_eq!(severity("not approved", 1), "low");
    assert_eq!(
        severity("not approved", 2),
        "medium",
        "the third time it counts for more"
    );
    assert_eq!(severity("it hung", 2), "medium");
    assert_eq!(severity("TypeError: x is not a function", 1), "high");
    let of_a_goal = Failure {
        goal: Some("goal_1".into()),
        task: Some("task_1".into()),
        severity: Some(jarvis_health::problems::Severity::Low),
        ..broke("goal_task", "it hung")
    };
    for _ in 0..3 {
        problems.note(&of_a_goal);
    }
    let issue = problems.note(&broke("goal_task", "it hung")).issue;
    assert_eq!(
        (
            issue.severity.name(),
            issue.goal_id.as_deref(),
            issue.task_id.as_deref()
        ),
        ("low", Some("goal_1"), Some("task_1"))
    );
}

struct Counts(Mutex<Vec<String>>);

impl Mirror for Counts {
    fn write(&self, issue: &Problem, at: &str) -> Mirrored {
        self.0.lock().unwrap().push(issue.issue_id.clone());
        Mirrored {
            sync_status: "synced".into(),
            at: Some(at.into()),
            ..Mirrored::default()
        }
    }
    fn search(&self, _: &str) -> Result<Vec<jarvis_health::problems::Hint>, String> {
        Ok(Vec::new())
    }
    fn folder(&self) -> Result<String, String> {
        Ok("there".into())
    }
}

#[tokio::test]
async fn what_the_parts_do_is_written_down_by_itself() {
    let root = folder("keep");
    let (_, now) = clock();
    let mirror = Arc::new(Counts(Mutex::default()));
    let problems = Problems::open(root.clone(), &root, mirror.clone(), now);
    let ledger = Arc::new(Ledger::default());
    let stop = Stop::new();
    let mut solved = problems.listen();
    let keeps = {
        let (problems, ledger, stop) = (problems.clone(), ledger.clone(), stop.clone());
        tokio::spawn(async move { problems.keep(&ledger, &stop).await })
    };
    let did = |ok: bool| Did {
        pipeline: Part::BrainToLlm,
        ok,
        cause: "HTTP 503".into(),
        correlation_id: Some("req-1".into()),
        at: NOON,
        backup: false,
    };
    while problems.all().is_empty() {
        ledger.note(did(false));
        tokio::task::yield_now().await;
    }
    while !root.join("issues.json").exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    ledger.note(did(true));
    let issue = solved.recv().await.unwrap();
    assert_eq!(issue.correlation_ids, ["req-1"]);
    // The end waits until everything is on the disk.
    stop.stop("the end");
    keeps.await.unwrap();
    let written = &file(&root)["issues"][0];
    assert_eq!(
        (&written["status"], &written["obsidian"]["syncStatus"]),
        (&json!("RESOLVED"), &json!("synced"))
    );
    assert!(!mirror.0.lock().unwrap().is_empty());
}

#[test]
fn where_in_the_code_it_was() {
    let root = folder("code");
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let git = root.join(".git");
    let write = |name: &str, text: &str| {
        let file = git.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    assert_eq!(Code::at(&root).commit(), "unknown");
    write("HEAD", "ref: refs/heads/main\n");
    write("packed-refs", &format!("# pack\n{commit} refs/heads/main\n"));
    assert_eq!(Code::at(&root).commit(), "0123456789ab");
    write("refs/heads/main", &commit.replace('0', "f"));
    assert_eq!(Code::at(&root).commit(), "f123456789ab");
    write("HEAD", commit);
    assert_eq!(Code::at(&root).commit(), "0123456789ab");
    // A second folder of the same repository.
    write("worktrees/two/HEAD", "ref: refs/heads/two");
    write("worktrees/two/commondir", "../..");
    write("refs/heads/two", commit);
    let two = folder("code-two");
    std::fs::write(
        two.join(".git"),
        format!("gitdir: {}", git.join("worktrees/two").display()),
    )
    .unwrap();
    assert_eq!(Code::at(&two).commit(), "0123456789ab");

    let code = Code::at(&root);
    let at = |text: &str| {
        let place = code.place(text);
        (place.status, place.line_of())
    };
    let panic = "thread 'main' (7) panicked at goals/src/run.rs:12:5:\nindex out of bounds";
    assert_eq!(at(panic), (Where::Known, Some("interface/goals/src/run.rs:12".into())));
    assert_eq!(
        at(&panic.replace('/', "\\")),
        at(panic),
        "as the compiler writes it on Windows"
    );
    for other in [
        "/root/.cargo/registry/src/x/tokio-1/src/a.rs",
        "C:\\Users\\a\\.cargo\\x.rs",
        "library/core/src/option.rs",
    ] {
        assert_eq!(
            at(&panic.replace("goals/src/run.rs", other)).0,
            Where::External,
            "{other}"
        );
    }
    assert_eq!(at("it was at noon").0, Where::Unknown);
}

#[test]
fn which_commits_repair_what() {
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let log = format!(
        "{a}\u{1f}repairs iss-0123456789ab and iss-aaaaaaaaaaaa\n\u{1e}\n{b}\u{1f}iss-0123456789ab once, iss-12 no\u{1e}\nx\u{1f}iss-ffffffffffff\u{1e}"
    );
    let named = named_in(&log);
    assert_eq!(named.len(), 2);
    assert_eq!((&named["iss-0123456789ab"], &named["iss-aaaaaaaaaaaa"]), (&a, &a));
}

/// Restarts take a second; the check is heard when `sounds`.
struct Slow {
    ledger: Arc<Ledger>,
    now: jarvis_health::Time,
    sounds: bool,
    told: Mutex<Vec<String>>,
}

impl Voices for Slow {
    fn restart(&self, _: Voice) -> Later<'_, Result<(), String>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            Ok(())
        })
    }
    fn is_connected(&self, _: Voice) -> bool {
        true
    }
    fn check(&self, _: &str) {
        for (pipeline, at) in [(Part::BrainToLlm, 0), (Part::BrainToTts, -1), (Part::BrainToTts, 0)] {
            self.ledger.note(Did {
                pipeline,
                ok: self.sounds && at == 0,
                cause: "played".into(),
                correlation_id: None,
                at: (self.now)() + at,
                backup: false,
            });
        }
    }
    fn tell(&self, text: &str) {
        self.told.lock().unwrap().push(text.into());
    }
}

fn own(root: &Path, now: &jarvis_health::Time, sounds: bool, settings: &Settings) -> (Arc<Own>, Arc<Slow>) {
    let ledger = Arc::new(Ledger::default());
    let slow = Arc::new(Slow {
        ledger: ledger.clone(),
        now: now.clone(),
        sounds,
        told: Mutex::default(),
    });
    let problems = Problems::open(root.to_owned(), root, Arc::new(Nowhere), now.clone());
    let runs = Runs::open(problems, ledger, slow.clone(), settings, Waits::default());
    (Own::new(runs, Arc::new(Nowhere), settings), slow)
}

#[tokio::test(start_paused = true)]
async fn one_repair_at_a_time_and_only_its_own_sound_counts() {
    let root = folder("one");
    let (clock, now) = clock();
    let (own, slow) = own(&root, &now, true, &Settings::default());
    let id = own.problems.note(&broke("brain_to_tts", "it hung")).issue.issue_id;
    let (_, first) = own.heal(false, None);
    let (_, second) = own.heal(false, None);
    assert!(
        second.end.is_none() && second.reply.contains("already running"),
        "{}",
        second.reply
    );
    assert_eq!(second.run.run_id, first.run.run_id);
    assert!(
        own.close(std::slice::from_ref(&id), "cli")
            .1
            .contains("a repair is working on it now")
    );
    let run = first.end.unwrap().await.unwrap();
    assert_eq!(run.status, Status::Succeeded);
    assert_eq!(own.problems.get(&id).unwrap().status, State::Resolved);
    assert_eq!(slow.told.lock().unwrap().len(), 1);

    // The time is over before the second try.
    clock.fetch_add(DAY, Ordering::SeqCst);
    let id = own.problems.note(&broke("brain_to_tts", "it hung")).issue.issue_id;
    let late = clock.clone();
    let (_, begun) = own.heal(false, None);
    late.fetch_add(21 * 60_000, Ordering::SeqCst);
    let run = begun.end.unwrap().await.unwrap();
    assert_eq!(run.status, Status::Failed);
    assert!(
        run.items[0].detail.contains("the 20-minute budget was used up"),
        "{}",
        run.items[0].detail
    );
    assert_eq!(own.problems.get(&id).unwrap().status, State::Open);
}

#[tokio::test(start_paused = true)]
async fn by_itself_it_looks_every_fifteen_seconds() {
    let root = folder("itself");
    let began = tokio::time::Instant::now();
    let now: jarvis_health::Time =
        Arc::new(move || NOON + i64::try_from(began.elapsed().as_millis()).unwrap_or_default());
    let (own, slow) = own(&root, &now, true, &Settings::default());
    // Not switched on, it does nothing for a whole day.
    let stop = Stop::new();
    let keeps = tokio::spawn({
        let (own, stop) = (own.clone(), stop.clone());
        async move { own.keep(&stop).await }
    });
    own.problems.note(&broke("brain_to_tts", "it hung"));
    tokio::time::sleep(Duration::from_secs(24 * 3_600)).await;
    assert!(own.runs.latest().is_none());
    own.switch(Mode::Idle, true, "cli");
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(own.runs.latest().unwrap().status, Status::Succeeded);
    assert_eq!(slow.told.lock().unwrap().len(), 1);
    stop.stop("the end");
    keeps.await.unwrap();
    assert!(
        own.status().contains("the scheduler is not running"),
        "{}",
        own.status()
    );
    assert_eq!(own.look(), Looked::Nothing);
    // A sentence that is no command is not answered here.
    assert!(own.answer("heal my cat", Said::Typed).is_none());
}

#[test]
fn notes_of_the_owner_help_and_own_ones_do_not() {
    let root = folder("notes");
    let vault = root.join("vault");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
    let settings = Settings::of([("JARVIS_OBSIDIAN_VAULT", vault.to_str().unwrap())]);
    let found = |_: &str| {
        let one = |path: &str, points: f64| (path.to_owned(), "t".to_owned(), points);
        vec![
            one("JARVIS/01 Active Errors/iss-1.md", 9.0),
            one("JARVIS/Repairs/x.md", 9.0),
            one("a.md", 5.0),
            one("JARVIS/03 Memory/b.md", 4.0),
            one("c.md", 2.0),
            one("d.md", 2.0),
            one("e.md", 1.9),
        ]
    };
    let notes = Notes::new(&settings, &root, Box::new(found));
    let paths: Vec<String> = notes.search("x").unwrap().into_iter().map(|hint| hint.path).collect();
    assert_eq!(paths, ["a.md", "JARVIS/03 Memory/b.md", "c.md"]);
    let gone = Settings::of([("JARVIS_OBSIDIAN_VAULT", root.join("gone").to_str().unwrap())]);
    let gone = Notes::new(&gone, &root, Box::new(|_| Vec::new()));
    assert!(gone.search("x").unwrap_err().contains("does not exist"));
    let (_, now) = clock();
    let problems = Problems::open(root.join("r"), &root, Arc::new(Nowhere), now);
    let issue = problems.note(&broke("x", "it broke")).issue;
    assert_eq!(gone.write(&issue, "now").sync_status, "failed");
    // A note of an earlier place moves.
    let old = vault.join("JARVIS/Repairs");
    std::fs::create_dir_all(&old).unwrap();
    let text = format!("---\njarvis_managed: true\njarvis_id: {}\n---\n\nold", issue.issue_id);
    std::fs::write(old.join(format!("{}.md", issue.issue_id)), text).unwrap();
    std::fs::write(old.join("mine.md"), "mine").unwrap();
    assert_eq!(notes.write(&issue, "now").sync_status, "synced");
    let left: Vec<_> = std::fs::read_dir(&old)
        .unwrap()
        .flatten()
        .map(|one| one.file_name())
        .collect();
    assert_eq!(left, ["mine.md"]);
}
