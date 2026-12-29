//! What a story does not show: files of another time, very many problems, and
//! what happens at the same moment.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_health::check::{Agents, Before, Look};
use jarvis_health::heal::{Later, Runs, Status, Voice, Voices, Waits};
use jarvis_health::improve::{Improvements, named_in};
use jarvis_health::ledger::{Did, Ledger, Part};
use jarvis_health::mirror::{Mirror, Mirrored, Notes, Nowhere};
use jarvis_health::own::{Looked, Mode, Own, Said};
use jarvis_health::picture;
use jarvis_health::place::{Code, Place, Where};
use jarvis_health::problems::{Failure, Hint, Problem, Problems, State, With};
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
    assert_eq!(at("at noon on Monday 10:30:20").0, Where::Unknown, "a time is no place");
    // As Node writes the address of a file.
    let ours = root.join("core").join("x.ts").to_string_lossy().replace('\\', "/");
    let address = format!("file:///{}", ours.trim_start_matches('/'));
    assert_eq!(
        at(&format!("Error: no\n    at run ({address}:3:4)")),
        (Where::Known, Some("core/x.ts:3".into()))
    );
    let elsewhere = json!({"status": "EXTERNAL", "file": "node:net", "line": 1});
    let elsewhere: Place = serde_json::from_value(elsewhere).unwrap();
    assert_eq!(elsewhere.line_of(), None);
}

#[test]
fn no_password_is_written_down() {
    let root = folder("password");
    let (_, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let words = "the login failed, password=moonlight-77";
    let id = problems.note(&broke("x", words)).issue.issue_id;
    let blocked = |why| With {
        blocked: why,
        ..With::default()
    };
    problems.turn(&id, State::Blocked, words, &blocked(None)).unwrap();
    problems.turn(&id, State::Open, "again", &blocked(None)).unwrap();
    let issue = problems
        .turn(&id, State::Blocked, "no way", &blocked(Some(words)))
        .unwrap();
    assert!(issue.blocked_reason.unwrap().starts_with("the login failed"));
    problems.save();
    for name in ["issues.json", "occurrences.jsonl"] {
        let text = std::fs::read_to_string(root.join(name)).unwrap();
        assert!(
            text.contains("the login failed") && !text.contains("moonlight"),
            "{name}"
        );
    }
}

#[test]
fn the_same_as_a_problem_that_does_not_exist() {
    let root = folder("same");
    let (_, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let id = problems.note(&broke("x", "it broke")).issue.issue_id;
    let with = With {
        same_as: Some("iss-nobody"),
        ..With::default()
    };
    assert!(problems.turn(&id, State::Duplicate, "the same", &with).is_err());
    assert_eq!(problems.get(&id).unwrap().status, State::Open);
}

#[test]
fn only_the_last_fifty_are_remembered() {
    let ledger = Ledger::default();
    for at in 0..60 {
        ledger.note(Did {
            pipeline: Part::BrainToTts,
            ok: true,
            cause: "played".into(),
            correlation_id: None,
            at,
            backup: false,
        });
    }
    let history = ledger.history(Part::BrainToTts);
    assert_eq!((history.len(), history[0].at), (50, 10));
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
                // The model answers just when the voice does not: that is no sound.
                ok: at == 0 && self.sounds == (pipeline == Part::BrainToTts),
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
    let few = Box::new(|_: &str| vec![("d.md".into(), "t".into(), 2.0), ("e.md".into(), "t".into(), 1.9)]);
    let few = Notes::new(&settings, &root, few).search("x").unwrap();
    assert_eq!((few.len(), few[0].path.as_str()), (1, "d.md"), "too little in common");
    let paths: Vec<String> = notes.search("x").unwrap().into_iter().map(|hint| hint.path).collect();
    assert_eq!(paths, ["a.md", "JARVIS/03 Memory/b.md", "c.md"]);
    let gone = Settings::of([("JARVIS_OBSIDIAN_VAULT", root.join("gone").to_str().unwrap())]);
    let gone = Notes::new(&gone, &root, Box::new(|_| Vec::new()));
    assert!(gone.search("x").unwrap_err().contains("does not exist"));
    let (_, now) = clock();
    let problems = Problems::open(root.join("r"), &root, Arc::new(Nowhere), now);
    let issue = problems.note(&broke("x", "one | two\nthree")).issue;
    assert_eq!(gone.write(&issue, "now").sync_status, "failed");
    // A note of an earlier place moves.
    let old = vault.join("JARVIS/Repairs");
    std::fs::create_dir_all(&old).unwrap();
    let text = format!("---\njarvis_managed: true\njarvis_id: {}\n---\n\nold", issue.issue_id);
    std::fs::write(old.join(format!("{}.md", issue.issue_id)), text).unwrap();
    std::fs::write(old.join("mine.md"), "mine").unwrap();
    // Of the same name, but about something else.
    let earlier = vault.join("JARVIS/02 Resolved Errors");
    std::fs::create_dir_all(&earlier).unwrap();
    let other = "---\njarvis_managed: true\njarvis_id: iss-other\n---\n\nold";
    let other_note = earlier.join(format!("{}.md", issue.issue_id));
    std::fs::write(&other_note, other).unwrap();
    assert_eq!(notes.write(&issue, "now").sync_status, "synced");
    let left: Vec<_> = std::fs::read_dir(&old)
        .unwrap()
        .flatten()
        .map(|one| one.file_name())
        .collect();
    assert_eq!(left, ["mine.md"]);
    assert_eq!(std::fs::read_to_string(other_note).unwrap(), other);
    let note = vault.join(format!("JARVIS/01 Active Errors/{}.md", issue.issue_id));
    let note = std::fs::read_to_string(note).unwrap();
    assert!(note.contains(r"| one \| two three |"), "{note}");
}

/// Until the repair that runs is over.
async fn over(own: &Own) {
    while own.runs.active().is_some() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_tries_and_a_silent_voice_is_no_success() {
    let root = folder("tries");
    let (_, now) = clock();
    let (own, _) = own(&root, &now, false, &Settings::default());
    let one = own.problems.note(&broke("brain_to_tts", "it hung")).issue.issue_id;
    own.problems.note(&broke("orchestrator", "something odd"));
    let (_, begun) = own.heal(false, None);
    assert_eq!(begun.run.issue_ids.len(), 2);
    let run = begun.end.unwrap().await.unwrap();
    assert_eq!((run.status, run.attempts.len()), (Status::Failed, 2), "{run:?}");
    assert_eq!(own.problems.get(&one).unwrap().status, State::Open);

    // Only the newest, and stopped while the first try is under way.
    own.problems.note(&broke("brain_to_tts", "it hung"));
    let (_, begun) = own.heal(true, None);
    assert_eq!(begun.run.issue_ids, [one]);
    tokio::time::sleep(Duration::from_millis(500)).await;
    own.runs.stop();
    let run = begun.end.unwrap().await.unwrap();
    assert_eq!((run.status, run.attempts.len()), (Status::Cancelled, 1), "{run:?}");
}

/// Cannot be started, and says why with a password in it.
struct Refuses(Mutex<Vec<String>>);

impl Voices for Refuses {
    fn restart(&self, _: Voice) -> Later<'_, Result<(), String>> {
        Box::pin(async { Err("no start, password=moonlight-77".into()) })
    }
    fn is_connected(&self, _: Voice) -> bool {
        false
    }
    fn check(&self, _: &str) {}
    fn tell(&self, text: &str) {
        self.0.lock().unwrap().push(text.into());
    }
}

#[tokio::test(start_paused = true)]
async fn no_password_is_told_after_a_repair() {
    let root = folder("told");
    let (_, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let voices = Arc::new(Refuses(Mutex::default()));
    let runs = Runs::open(
        problems.clone(),
        Arc::default(),
        voices,
        &Settings::default(),
        Waits::default(),
    );
    problems.note(&broke("brain_to_tts", "it hung"));
    let run = runs.start(false, None).end.unwrap().await.unwrap();
    let detail = &run.items[0].detail;
    assert!(detail.contains("no start") && !detail.contains("moonlight"), "{detail}");
}

/// Two problems of the voice that came back so often.
fn came_back(root: &Path, times: [u64; 2]) {
    let issue = |n: usize| {
        let part = ["brain_to_tts", "service:tts"][n];
        json!({
            "issueId": format!("iss-00000000000{n}"), "signature": format!("sig-{n}"), "normalized": "x",
            "status": "OPEN", "severity": "medium", "category": "runtime",
            "component": part, "pipeline": "brain_to_tts", "summary": "it hung",
            "firstSeen": "2026-12-20T12:00:00.000Z", "lastSeen": "2026-12-28T11:00:00.000Z",
            "occurrenceCount": 9, "recurrenceCount": times[n], "correlationIds": [],
            "sourceLocation": {"status": "UNKNOWN", "frames": [], "commit": "x"}, "recent": [], "history": []
        })
    };
    let all = json!({"schemaVersion": 1, "issues": [issue(0), issue(1)]});
    std::fs::write(root.join("issues.json"), all.to_string()).unwrap();
}

#[tokio::test(start_paused = true)]
async fn what_came_back_most_often_is_told() {
    for times in [[4, 6], [6, 4]] {
        let root = folder("often");
        came_back(&root, times);
        let (_, now) = clock();
        let (own, _) = own(&root, &now, false, &Settings::default());
        let (_, begun) = own.heal(false, None);
        assert!(begun.reply.contains("has come back 6 times"), "{}", begun.reply);
        assert!(!begun.reply.contains("back 4 times"), "{}", begun.reply);
        let run = begun.end.unwrap().await.unwrap();
        assert!(run.items[0].detail.contains("6 times"), "{}", run.items[0].detail);
    }
}

#[tokio::test(start_paused = true)]
async fn what_waits_for_the_end_of_the_talk() {
    let root = folder("waits");
    let (clock, now) = clock();
    let (own, _) = own(&root, &now, false, &Settings::default());
    let later = |ms: i64| clock.fetch_add(ms, Ordering::SeqCst);
    let switch = |mode, on| own.switch(mode, on, "cli");
    let breaks = || own.problems.note(&broke("brain_to_tts", "it hung")).issue.issue_id;
    own.begin();
    switch(Mode::Conversation, true);
    own.talks(false);
    breaks();
    assert_eq!(own.look(), Looked::Queued);
    // The owner has it healed: it does not wait any more.
    own.heal(false, None);
    assert_eq!(own.look(), Looked::Nothing, "while a repair runs");
    over(&own).await;
    own.talks(true);
    later(2 * 60_000);
    assert_eq!(own.look(), Looked::Nothing);

    // Switched off meanwhile, it is forgotten.
    own.talks(false);
    later(1);
    breaks();
    assert_eq!(own.look(), Looked::Queued);
    switch(Mode::Conversation, false);
    assert_eq!(own.look(), Looked::Nothing);
    switch(Mode::Conversation, true);
    own.talks(true);
    later(2 * 60_000);
    assert_eq!(own.look(), Looked::Nothing);

    // Closed meanwhile, there is nothing to do.
    own.talks(false);
    later(1);
    let id = breaks();
    assert_eq!(own.look(), Looked::Queued);
    own.close(&[id], "cli");
    own.talks(true);
    later(2 * 60_000);
    assert_eq!(own.look(), Looked::Nothing);
}

#[tokio::test(start_paused = true)]
async fn only_the_repair_of_a_quiet_hour_stops_when_the_owner_speaks() {
    let root = folder("quiet");
    let (clock, now) = clock();
    let (own, _) = own(&root, &now, true, &Settings::default());
    own.begin();
    own.switch(Mode::Idle, true, "cli");
    own.problems.note(&broke("brain_to_tts", "it hung"));
    clock.fetch_add(3_600_000, Ordering::SeqCst);
    assert_eq!(own.look(), Looked::RanIdle);
    over(&own).await;
    // This one the owner asked for.
    own.problems.note(&broke("brain_to_tts", "it hung again"));
    let (_, begun) = own.heal(false, None);
    own.talks(false);
    assert_eq!(begun.end.unwrap().await.unwrap().status, Status::Succeeded);
}

#[test]
fn not_everything_is_looked_up_at_once() {
    struct Counts(Mutex<usize>);
    impl Mirror for Counts {
        fn write(&self, _: &Problem, _: &str) -> Mirrored {
            Mirrored::default()
        }
        fn search(&self, _: &str) -> Result<Vec<Hint>, String> {
            *self.0.lock().unwrap() += 1;
            Ok(Vec::new())
        }
        fn folder(&self) -> Result<String, String> {
            Err("none".into())
        }
    }
    let root = folder("many");
    let (_, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let runs = Runs::open(
        problems.clone(),
        Arc::default(),
        Arc::new(Refuses(Mutex::default())),
        &Settings::default(),
        Waits::default(),
    );
    let notes = Arc::new(Counts(Mutex::default()));
    let own = Own::new(runs, notes.clone(), &Settings::default());
    for n in 0..30 {
        problems.note(&broke(&format!("part-{}", "x".repeat(n + 1)), "it broke"));
    }
    own.look_into(&problems.active());
    assert_eq!(*notes.0.lock().unwrap(), 20);
}

#[test]
fn how_jarvis_is_in_words() {
    let root = folder("words");
    let (clock, now) = clock();
    let problems = Problems::open(root.clone(), &root, Arc::new(Nowhere), now);
    let ledger = Arc::new(Ledger::default());
    let voices = Arc::new(Refuses(Mutex::default()));
    let runs = Runs::open(
        problems.clone(),
        ledger.clone(),
        voices,
        &Settings::default(),
        Waits::default(),
    );
    let here = ["tts".to_owned(), "stt".to_owned()];
    let look = Look {
        runs: &runs,
        ledger: &ledger,
        connected: Some(&here),
        permission: String::new(),
        picture: None,
    };
    assert_eq!(
        look.how(),
        "Not fully well, sir: my wake word is not connected and my hearing waits for the wake word. Say \"check \
         yourself\" for details."
    );
    // A plan runs, whatever the state says.
    let before = Before {
        at: NOON,
        state: "IDLE".into(),
        plan: Some(vec![("web_search".into(), None)]),
        ..Before::default()
    };
    let told = look.stuck(Some(&before), &[], &Agents::default());
    assert!(
        !told.spoken.contains("idle") && told.spoken.contains("web_search"),
        "{}",
        told.spoken
    );

    // What was solved long ago is no news.
    let id = problems.note(&broke("brain_to_tts", "it hung")).issue.issue_id;
    problems.solve(&id, true, "it played", None).unwrap();
    assert!(
        look.repairs().spoken.contains("1 issue was resolved"),
        "{}",
        look.repairs().spoken
    );
    clock.fetch_add(8 * DAY, Ordering::SeqCst);
    assert!(
        !look.repairs().spoken.contains("1 issue was resolved"),
        "{}",
        look.repairs().spoken
    );

    assert_eq!(picture::say(&["open_app", "files"]), "open app and files");
    assert_eq!(picture::say(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
}

#[test]
fn what_to_repair_is_kept_in_order() {
    let root = folder("improve");
    let (clock, now) = clock();
    let problems = Problems::open(root.join("repairs"), &root, Arc::new(Nowhere), now);
    let mind = root.join("mind");
    let of = |tool: Option<&str>, part: &str| {
        let failure = Failure {
            tool: tool.map(str::to_owned),
            ..broke(part, "it broke")
        };
        problems.note(&failure).issue.issue_id
    };
    let (files, app, voice) = (
        of(Some("files"), "tool:files"),
        of(Some("open_app"), "tool:open_app"),
        of(None, "brain_to_tts"),
    );
    let open = || Improvements::open(&mind, problems.clone(), |_| true);
    let improve = open();
    let wish = |ids: &[&String]| {
        json!(
            ids.iter()
                .map(|id| json!({"issue": id, "why": "often"}))
                .collect::<Vec<_>>()
        )
    };
    let ids = |all: &[&String]| all.iter().map(|id| (*id).clone()).collect::<Vec<_>>();
    // The first time everything is looked up in the commits, later only what is new.
    improve.accept(&wish(&[&files, &app]), &json!([])).unwrap();
    let all = [&files, &app, &voice];
    assert_eq!(open().accept(&wish(&all), &json!([])).unwrap(), ids(&all));
    assert_eq!(improve.accept(&wish(&all), &json!([])).unwrap(), ids(&[&voice]));
    assert!(
        improve
            .accept(&json!(vec![json!({}); 21]), &json!([]))
            .is_err_and(|why| why == "not a list")
    );
    assert!(
        improve
            .accept(&json!([]), &json!(vec![json!({}); 101]))
            .is_err_and(|why| why == "not a list")
    );

    // Nobody proposed this one.
    let other = of(None, "orchestrator");
    assert!(improve.write(&other).is_err());

    // The same commit twice is one repair, and "not now" ends with it.
    let named = [(files.clone(), "c".repeat(40)), (voice.clone(), "c".repeat(40))].into();
    improve.not_now(&files);
    improve.repaired_by(&ids(&[&files, &voice]), &named);
    assert_eq!(improve.on_disk(&files).unwrap(), (None, Some(NOON)));
    clock.fetch_add(5_000, Ordering::SeqCst);
    improve.repaired_by(&ids(&[&files, &voice]), &named);
    assert_eq!(improve.on_disk(&files).unwrap().1, Some(NOON));
    // What is still to do stands first.
    let shown: Vec<String> = improve.view().into_iter().map(|one| one.id).collect();
    assert_eq!(shown, ids(&[&app, &files, &voice]));

    // Only the repaired tool counts as proof, and a part that is no tool never does.
    improve.done(&app);
    for tool in ["files", "files", "browser"] {
        improve.worked(tool);
    }
    let worked: Vec<(String, Option<u64>)> = improve
        .facts()
        .changes
        .into_iter()
        .map(|change| (change.issue, change.worked))
        .collect();
    for (id, times) in [(&files, Some(2)), (&app, Some(0)), (&voice, None)] {
        assert!(worked.contains(&(id.clone(), times)), "{worked:?}");
    }

    // A name that is none never becomes the name of a file.
    let file = mind.join("improvements.json");
    let text = std::fs::read_to_string(&file).unwrap().replace(&files, "../../away");
    std::fs::write(&file, text).unwrap();
    assert!(
        open()
            .facts()
            .changes
            .iter()
            .all(|change| !change.issue.contains("away"))
    );
    assert!(!open().done("../../away"));
}
