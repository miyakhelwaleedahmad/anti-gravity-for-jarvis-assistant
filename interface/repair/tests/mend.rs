//! A whole repair in a small JARVIS of its own, with the real git and the real
//! cargo. Only the two models are played.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_health::mirror::Nowhere;
use jarvis_health::problems::{Failure, Problems, State};
use jarvis_models::route::Category;
use jarvis_models::talk::Later;
use jarvis_repair::compare::compare;
use jarvis_repair::copy::Copy;
use jarvis_repair::mend::{End, Experts, Mender, Report};
use serde_json::{Value, json};

const BAD: &str = "/// The sum.\npub fn add(a: i64, b: i64) -> i64 {\n    a - b\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn with_nothing() {\n        assert_eq!(super::add(2, 0), 2);\n    }\n}\n";
const TEST: &str = "#[test]\nfn two_and_three() {\n    assert_eq!(fixture_sum::add(2, 3), 5);\n}\n";
const FILE: &str = "interface/sum/src/lib.rs";
const NEW: &str = "interface/sum/tests/two_and_three.rs";

fn ran(program: &str, folder: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).current_dir(folder);
    if program == "git" {
        command.env("GIT_CONFIG_GLOBAL", "").env("GIT_CONFIG_NOSYSTEM", "1");
    }
    let done = command.output().ok()?;
    let text = String::from_utf8_lossy(&done.stdout).trim().to_owned();
    assert!(
        done.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    Some(text)
}

struct Place {
    root: PathBuf,
    jarvis: PathBuf,
    head: String,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Place {
    /// `None`: there is no git or no cargo here (under Wine).
    fn new(name: &str) -> Option<Self> {
        let has = |program: &str| {
            Command::new(program)
                .arg("--version")
                .output()
                .is_ok_and(|ran| ran.status.success())
        };
        if !has("git") || !has("cargo") {
            eprintln!("not tried: there is no git or no cargo here");
            return None;
        }
        let root = std::env::temp_dir().join(format!("jarvis repair {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let jarvis = root.join("the jarvis");
        let write = |file: &str, text: &str| {
            let file = jarvis.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write(".gitignore", "node_modules/\ntarget\n");
        write(".gitattributes", "* -text\n");
        write("node_modules/precious/index.js", "do not lose me");
        write(
            "interface/Cargo.toml",
            "[workspace]\nmembers = [\"sum\"]\nresolver = \"3\"\n",
        );
        write(
            "interface/sum/Cargo.toml",
            "[package]\nname = \"fixture-sum\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        write(FILE, BAD);
        ran("cargo", &jarvis.join("interface"), &["generate-lockfile", "--offline"])?;
        ran("git", &jarvis, &["init", "-q", "-b", "main"])?;
        ran("git", &jarvis, &["add", "-A"])?;
        let commit = [
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "a planted mistake",
        ];
        ran("git", &jarvis, &commit)?;
        let head = ran("git", &jarvis, &["rev-parse", "HEAD"])?;
        Some(Self { root, jarvis, head })
    }

    fn git(&self, args: &[&str]) -> String {
        ran("git", &self.jarvis, args).unwrap()
    }

    /// Everything the owner sees of the folder.
    fn seen(&self) -> String {
        let at = |args: &[&str]| self.git(args);
        format!(
            "{} {} {} {}",
            at(&["rev-parse", "--abbrev-ref", "HEAD"]),
            at(&["rev-parse", "HEAD"]),
            at(&["status", "--porcelain", "-uall"]),
            std::fs::read_to_string(self.jarvis.join(FILE)).unwrap()
        )
    }

    fn mender(&self, name: &str, experts: Arc<Played>) -> (Mender, String) {
        let data = self.root.join(name);
        let now: jarvis_health::Time = Arc::new(|| 1_798_459_200_000);
        let problems = Problems::open(data.join("repairs"), &self.jarvis, Arc::new(Nowhere), now);
        let said = "the tool broke while it ran: panicked at sum/src/lib.rs:3:5: attempt to subtract with overflow";
        let failure = Failure {
            part: "tool:calculator".into(),
            message: said.into(),
            code: said.into(),
            ..Failure::default()
        };
        let id = problems.note(&failure).issue.issue_id;
        let mut mender = Mender::new(&self.jarvis, &data, &Settings::default(), problems, experts);
        // Built once for all the tries of a test.
        mender.shells.built = self.root.join("built");
        (mender, id)
    }

    fn branches(&self) -> usize {
        self.git(&["branch", "--list", "jarvis/repair/*"]).lines().count()
    }
}

/// The two models.
struct Played {
    patches: Vec<Value>,
    approves: bool,
    asked: Mutex<Vec<(Category, String, Value)>>,
}

impl Played {
    fn new(patches: Vec<Value>, approves: bool) -> Arc<Self> {
        Arc::new(Self {
            patches,
            approves,
            asked: Mutex::default(),
        })
    }
}

impl Experts for Played {
    fn ask(&self, who: Category, rules: String, question: String) -> Later<'_, Result<(String, Option<u64>), String>> {
        let question: Value = serde_json::from_str(&question).unwrap();
        let mut asked = self.asked.lock().unwrap();
        let written = asked.iter().filter(|(who, ..)| *who == Category::Coding).count();
        asked.push((who, rules, question));
        let reply = if who == Category::Review {
            json!({"approved": self.approves, "notes": "it was the sign"})
        } else {
            self.patches[written.min(self.patches.len() - 1)].clone()
        };
        Box::pin(async move { Ok((format!("```json\n{reply}\n```"), Some(100))) })
    }
}

fn patch(sign: &str, test: &str) -> Value {
    json!({
        "files": [
            {"path": FILE, "edits": [{"old": "a - b", "new": format!("a {sign} b")}]},
            {"path": NEW, "content": test},
        ],
        "testName": "two_and_three",
        "explanation": "it took away instead of adding",
    })
}

fn tries(report: &Report) -> String {
    let all = report.attempts.iter().map(|one| one.result.as_str());
    format!(
        "{:?}: {} [{}]",
        report.status,
        report.reason,
        all.collect::<Vec<_>>().join(" | ")
    )
}

#[tokio::test]
async fn a_good_fix_waits_on_a_branch() {
    let Some(place) = Place::new("good") else { return };
    let before = place.seen();
    let experts = Played::new(vec![patch("+", TEST)], true);
    let (mender, id) = place.mender("data", experts.clone());
    let stop = Stop::new();
    let report = mender.propose(&id, &stop).await;
    assert_eq!(report.status, End::Proposed, "{}", tries(&report));
    let (branch, commit) = (report.branch.clone().unwrap(), report.commit.clone().unwrap());
    assert!(branch.starts_with("jarvis/repair/"), "{branch}");
    assert!(place.git(&["show", &format!("{branch}:{FILE}")]).contains("a + b"));
    let files = place.git(&["diff", "--name-only", &place.head, &commit]);
    assert_eq!(
        files,
        format!("{FILE}\n{NEW}"),
        "the fix, its test, and nothing the tests left"
    );
    let labels: Vec<&str> = report.attempts[0]
        .checks
        .iter()
        .map(|check| check.label.as_str())
        .collect();
    assert_eq!(labels, ["Rust tests: fixture-sum", "Rust: all parts still fit"]);
    // The owner's folder is as it was, and nothing is merged.
    assert_eq!(place.seen(), before);
    assert_eq!(place.git(&["rev-parse", "main"]), place.head);
    assert_eq!(report.checkout_unchanged, Some(true));
    // The copy is gone; what the door in it leads to is not.
    assert!(!mender.beside.join(&report.repair_id).exists());
    assert!(place.jarvis.join("node_modules/precious/index.js").is_file());
    // It is not solved: the owner looks at it first.
    let issue = mender.problems.get(&id).unwrap();
    assert_eq!(issue.status, State::Blocked);
    assert!(issue.blocked_reason.unwrap().contains(&branch));
    let file = mender.reports.join(format!("{}.json", report.repair_id));
    let kept: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(
        (&kept["status"], &kept["tokensUsed"]),
        (&json!("PROPOSED"), &json!(200))
    );

    // What the models were told.
    {
        let asked = experts.asked.lock().unwrap();
        let (who, rules, question) = &asked[0];
        assert_eq!(*who, Category::Coding);
        assert!(rules.contains("The defect is in Rust"));
        assert_eq!(question["location"]["file"], FILE);
        assert_eq!(question["testFolder"], "interface/sum/tests/");
        assert!(
            question["excerpt"].as_str().unwrap().contains("    3      a - b"),
            "{question}"
        );
        assert!(asked[1].0 == Category::Review && asked[1].2["diff"].as_str().unwrap().contains("+    a + b"));
    }

    // It is compared with the version before, by all the tests that were there.
    let compared = compare(&place.jarvis, &place.head, &commit, &mender.shells, &stop).await;
    let told = compared.told();
    assert_eq!(
        told,
        "Compared with the version before: none of the 1 fixed tests is worse."
    );
    assert_eq!(place.git(&["worktree", "list"]).lines().count(), 1, "no copy is left");
    assert!(place.jarvis.join("node_modules/precious/index.js").is_file());

    // A version in which an old test fails, and one that changes an old test.
    place.git(&["checkout", "-q", "-b", "worse"]);
    let worse = BAD.replace("a - b", "a + b + 1");
    let commit = |text: &str, file: &str| {
        let file = place.jarvis.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
        place.git(&["add", "-A"]);
        place.git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "x"]);
        place.git(&["rev-parse", "HEAD"])
    };
    let one = commit(&worse, FILE);
    let told = compare(&place.jarvis, &place.head, &one, &mender.shells, &stop)
        .await
        .told();
    let worse = "Do not merge it: 1 of 1 fixed tests passed before and fail with it (tests::with_nothing).";
    assert_eq!(told, worse);
    let two = commit(TEST, NEW);
    let three = commit("", NEW);
    let told = compare(&place.jarvis, &two, &three, &mender.shells, &stop).await.told();
    assert_eq!(told, format!("Do not merge it: it changes the fixed test set ({NEW})."));
    let told = compare(&place.jarvis, &two, "HEAD", &mender.shells, &stop).await.told();
    assert!(
        told.contains("there is no commit HEAD"),
        "only an exact version: {told}"
    );
    let told = compare(&place.jarvis, &two, "0123456789", &mender.shells, &stop)
        .await
        .told();
    assert!(told.contains("there is no commit 0123456789"), "{told}");
}

#[tokio::test]
async fn what_is_no_repair() {
    let Some(place) = Place::new("bad") else { return };
    let before = place.seen();
    let with = |change: fn(&mut Value)| {
        let mut it = patch("+", TEST);
        change(&mut it);
        it
    };
    let own = |path: &str, content: &str| {
        let mut it = patch("+", TEST);
        it["files"]
            .as_array_mut()
            .unwrap()
            .push(json!({"path": path, "content": content}));
        it
    };
    let gone = place.root.join("outside.txt");
    let cases = [
        (
            "no test",
            with(|it| it["testName"] = Value::Null),
            "no new regression test",
        ),
        (
            "another name",
            with(|it| it["testName"] = json!("other")),
            "no new regression test",
        ),
        (
            "proves nothing",
            patch("+", "#[test]\nfn two_and_three() {}\n"),
            "passes without the fix",
        ),
        (
            "is not built",
            patch("+", "#[test]\nfn two_and_three() { nothing(); }\n"),
            "did not report a failed check",
        ),
        (
            "an old check is gone",
            with(|it| it["files"][0]["edits"][0] = json!({"old": "assert_eq!(super::add(2, 0), 2);", "new": ""})),
            "removes 1 assertion",
        ),
        (
            "the packages",
            own("interface/sum/Cargo.toml", ""),
            "no repair may change",
        ),
        (
            "a way out",
            own("node_modules/precious/index.js", "x"),
            "no repair may change",
        ),
        ("the guard", own("interface/guard/src/risk.rs", "x"), "only the owner"),
        ("outside", own("../outside.txt", "x"), "leaves the repository"),
        (
            "an edit without a place",
            with(|it| it["files"][0]["edits"][0]["old"] = json!("a / b")),
            "was not found",
        ),
        ("no patch", json!("I cannot do that"), "the author failed"),
    ];
    for (name, bad, why) in cases {
        let (mender, id) = place.mender(name, Played::new(vec![bad], true));
        let report = mender.propose(&id, &Stop::new()).await;
        assert!(
            report.status == End::Failed && report.attempts.len() == 2,
            "{name}: {}",
            tries(&report)
        );
        assert!(tries(&report).contains(why), "{name}: {}", tries(&report));
        assert!(!mender.beside.join(&report.repair_id).exists(), "{name}");
    }
    assert!(!gone.exists() && place.seen() == before && place.branches() == 0);
    assert!(place.jarvis.join("node_modules/precious/index.js").is_file());

    // The second model says no.
    let (mender, id) = place.mender("no", Played::new(vec![patch("+", TEST)], false));
    let report = mender.propose(&id, &Stop::new()).await;
    assert!(
        tries(&report).contains("the reviewer did not approve"),
        "{}",
        tries(&report)
    );
    // The same check fails twice: that is no progress. The second try is told why.
    let experts = Played::new(vec![patch("*", TEST)], true);
    let (mut mender, id) = place.mender("twice", experts.clone());
    mender.tries = 5;
    let report = mender.propose(&id, &Stop::new()).await;
    let why = "no progress: the same checks failed twice (Rust tests: fixture-sum)";
    assert!(report.reason == why && report.attempts.len() == 2, "{}", tries(&report));
    let again = experts.asked.lock().unwrap()[1].2["previousAttemptFailed"].to_string();
    assert!(again.contains("two_and_three") && again.contains("FAILED"), "{again}");
    let issue = mender.problems.get(&id).unwrap();
    assert!(issue.status == State::Blocked && issue.blocked_reason.unwrap().contains("did not produce"));
    // Too dear.
    let (mut mender, id) = place.mender("dear", Played::new(vec![patch("*", TEST)], true));
    mender.most_tokens = 99;
    let report = mender.propose(&id, &Stop::new()).await;
    assert_eq!(report.reason, "the token cap of 99 was reached");
    // The second try is the good one.
    let (mender, id) = place.mender("second", Played::new(vec![patch("*", TEST), patch("+", TEST)], true));
    let report = mender.propose(&id, &Stop::new()).await;
    assert!(
        report.status == End::Proposed && report.attempts.len() == 2,
        "{}",
        tries(&report)
    );
    assert_eq!((place.seen(), place.branches()), (before, 1));
}

/// The copy itself: nothing gets out of it, and nothing stays in it.
#[tokio::test]
async fn the_copy_is_closed() {
    use jarvis_repair::patch::{Change, What};
    let Some(place) = Place::new("copy") else { return };
    let (beside, stop) = (place.root.join("beside"), Stop::new());
    for bad in ["../x", "a", "a b", "-abc", "A-b-c", ""] {
        assert!(Copy::make(&place.jarvis, &beside, bad, &stop).await.is_err(), "{bad}");
    }
    let copy = Copy::make(&place.jarvis, &beside, "abc-1", &stop).await.unwrap();
    assert!(
        Copy::make(&place.jarvis, &beside, "abc-1", &stop).await.is_err(),
        "it is there already"
    );
    let new = |path: &str, text: &str| Change {
        path: path.into(),
        what: What::Content(text.into()),
    };
    // All of a patch, or nothing of it.
    let twice = [new("a.txt", "1"), new("./A.txt", "2")];
    assert!(copy.write(&twice).unwrap_err().contains("is listed twice"));
    assert!(!copy.at.join("a.txt").exists());
    // A long file that is there is not sent whole.
    std::fs::write(copy.at.join("long.txt"), "x".repeat(20_001)).unwrap();
    assert!(
        copy.write(&[new("long.txt", "short")])
            .unwrap_err()
            .contains("20001 characters")
    );
    // Links that lead out, on the way and at its end.
    #[cfg(unix)]
    {
        let outside = place.root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("mine.txt"), "mine").unwrap();
        std::os::unix::fs::symlink(&outside, copy.at.join("door")).unwrap();
        std::os::unix::fs::symlink(outside.join("mine.txt"), copy.at.join("file.txt")).unwrap();
        for path in ["door/mine.txt", "door/new/deep.txt", "file.txt"] {
            let why = copy.write(&[new(path, "yours")]).unwrap_err();
            assert!(why.contains("through a link out"), "{path}: {why}");
        }
        assert_eq!(std::fs::read_to_string(outside.join("mine.txt")).unwrap(), "mine");
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
    }
    // Back to the beginning: what was new is gone, the packages are not.
    copy.reset(&stop).await.unwrap();
    copy.write(&[new("fresh.txt", "1")]).unwrap();
    let (files, _) = copy.diff(&stop).await.unwrap();
    let names: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(names, ["fresh.txt"], "and the door to the packages is no part of it");
    copy.reset(&stop).await.unwrap();
    assert!(!copy.at.join("fresh.txt").exists() && !copy.at.join("long.txt").exists());
    assert!(copy.at.join("node_modules/precious/index.js").is_file());
    copy.remove(true, &stop).await;
    assert!(!copy.at.exists() && place.branches() == 0);
    assert!(place.jarvis.join("node_modules/precious/index.js").is_file());
}

#[tokio::test]
async fn an_old_test_is_no_new_one_and_a_long_patch_is_seen_by_nobody() {
    let Some(place) = Place::new("old") else { return };
    // A test of this name is there already, and the patch changes it.
    let mut changed = patch("+", TEST);
    let old = "#[test]\nfn two_and_three() {\n    assert_eq!(fixture_sum::add(2, 0), 2);\n}\n";
    let file = place.jarvis.join(NEW);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, old).unwrap();
    place.git(&["add", "-A"]);
    place.git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "-m",
        "an old test",
    ]);
    changed["files"][1]["content"] = json!(TEST);
    let (mender, id) = place.mender("old", Played::new(vec![changed], true));
    let report = mender.propose(&id, &Stop::new()).await;
    assert!(tries(&report).contains("no new regression test"), "{}", tries(&report));

    // Longer than the second model is shown: nobody approves what nobody saw.
    let mut long = patch("+", &format!("{TEST}// {}\n", "x".repeat(61_000)));
    long["files"][1]["path"] = json!("interface/sum/tests/long.rs");
    long["testName"] = json!("long");
    let (mender, id) = place.mender("long", Played::new(vec![long], true));
    let report = mender.propose(&id, &Stop::new()).await;
    assert!(
        report.status == End::Failed && tries(&report).contains("too long to be looked at"),
        "{}",
        tries(&report)
    );
}

#[tokio::test]
async fn the_owner_works_on_meanwhile_and_jarvis_ends() {
    let Some(place) = Place::new("owner") else { return };
    /// The owner changes a file while the second model looks.
    struct Busy(Arc<Played>, PathBuf, Option<Stop>);
    impl Experts for Busy {
        fn ask(
            &self,
            who: Category,
            rules: String,
            question: String,
        ) -> Later<'_, Result<(String, Option<u64>), String>> {
            if let Some(stop) = &self.2 {
                stop.stop("the end");
                return Box::pin(std::future::pending());
            }
            if who == Category::Review {
                std::fs::write(&self.1, "mine").unwrap();
            }
            self.0.ask(who, rules, question)
        }
    }
    let good = || Played::new(vec![patch("+", TEST)], true);
    let (mut mender, id) = place.mender("busy", good());
    mender.experts = Arc::new(Busy(good(), place.jarvis.join("new.txt"), None));
    let report = mender.propose(&id, &Stop::new()).await;
    assert!(
        report.status == End::Failed && report.checkout_unchanged == Some(false),
        "{}",
        tries(&report)
    );
    assert!(report.reason.contains("the proposal is withdrawn"), "{}", report.reason);
    assert_eq!(std::fs::read_to_string(place.jarvis.join("new.txt")).unwrap(), "mine");
    assert_eq!(place.branches(), 0);

    // JARVIS ends while a model thinks: at once, and nothing half stays.
    let stop = Stop::new();
    let (mut mender, id) = place.mender("ends", good());
    mender.experts = Arc::new(Busy(good(), PathBuf::new(), Some(stop.clone())));
    let report = mender.propose(&id, &stop).await;
    assert_eq!(report.status, End::Failed, "{}", tries(&report));
    assert!(place.branches() == 0 && !mender.beside.join(&report.repair_id).exists());
}

#[tokio::test(start_paused = true)]
async fn only_a_typed_yes_begins_it() {
    use jarvis_guard::Guard;
    use jarvis_guard::files::{Folders, ThisDisk};
    use jarvis_guard::gate::{Decider, Front};
    use jarvis_guard::question::{About, Question, Source};
    use jarvis_health::improve::Improvements;
    use jarvis_repair::hand::Propose;
    use std::time::Duration;

    struct Silent;
    impl Front for Silent {
        fn show(&self, _: &str) {}
        fn say(&self, _: &str) {}
    }
    let root = std::env::temp_dir().join(format!("jarvis-propose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let folders = Folders {
        style: jarvis_base::paths::HERE,
        jarvis: root.to_string_lossy().into_owned(),
        temp: root.to_string_lossy().into_owned(),
        home: root.to_string_lossy().into_owned(),
    };
    // Whatever the owner allows the voice.
    let settings = Settings::of([("JARVIS_VOICE_APPROVAL_MAX_RISK", "3")]);
    let guard = Arc::new(Guard::new(
        folders,
        Arc::new(ThisDisk),
        Arc::new(Silent),
        &root,
        &settings,
    ));
    guard.gate.has_console(true);
    let now: jarvis_health::Time = Arc::new(|| 1_798_459_200_000);
    let problems = Problems::open(root.join("repairs"), &root, Arc::new(Nowhere), now);
    let told = Arc::new(Mutex::new(Vec::new()));
    let tells = told.clone();
    let experts = Played::new(vec![json!({})], true);
    let propose = Arc::new(Propose {
        mender: Arc::new(Mender::new(&root, &root, &settings, problems.clone(), experts)),
        guard: guard.clone(),
        problems: problems.clone(),
        improve: Arc::new(Improvements::open(&root, problems.clone(), |_| false)),
        tell: Box::new(move |text| tells.lock().unwrap().push(text.to_owned())),
        ends: Stop::new(),
        work: Mutex::default(),
    });
    let begin = |wanted: &str| serde_json::from_str::<Value>(&propose.begin(wanted)).unwrap();
    let typed = "needs your approval typed at the console";
    let is_no = |told: &Value, why: &str| told["started"] == false && told["spoken"].as_str().unwrap().contains(why);
    let ask = async |tool: &str, by_voice: bool, answer: &str| {
        let question = Question::new(About {
            tool: Some(tool),
            target: "iss-1",
            risk: 3,
            source: if by_voice { Source::Voice } else { Source::Cli },
            ..About::default()
        });
        let (gate, stop) = (guard.clone(), Stop::new());
        let asked = tokio::spawn(async move { gate.gate.ask(question, &stop).await });
        tokio::time::sleep(Duration::from_secs(3)).await;
        if by_voice {
            // It said its question, and hears the answer.
            guard.gate.speaks(true);
            tokio::time::sleep(Duration::from_secs(1)).await;
            guard.gate.speaks(false);
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert!(guard.gate.heard(answer, false));
        } else {
            assert!(guard.gate.typed(answer));
        }
        asked.await.unwrap()
    };
    assert!(is_no(&begin(""), typed), "nobody was asked");
    let spoken = ask("propose_code_repair", true, "approve").await;
    assert!(
        spoken.approved && spoken.by == Decider::Voice,
        "the gate itself took it: {spoken:?}"
    );
    assert!(is_no(&begin(""), typed));
    assert!(!ask("propose_code_repair", false, "no").await.approved);
    assert!(is_no(&begin(""), typed), "a typed no");
    assert!(ask("files", false, "yes").await.approved);
    assert!(is_no(&begin(""), typed), "a yes to something else");

    assert!(ask("propose_code_repair", false, "yes").await.approved);
    assert!(is_no(&begin(""), "no open issue is a code defect at a known line"));
    assert!(is_no(&begin("iss-9"), "there is no such issue"));
    // With a mistake to repair. There is no git here, and the owner hears that.
    let failure = Failure {
        part: "tool:weather".into(),
        message: "the tool broke while it ran: panicked at hands/src/weather.rs:3:5: no".into(),
        ..Failure::default()
    };
    let id = problems.note(&failure).issue.issue_id;
    let started = begin("");
    assert!(
        started["started"] == true && started["issueId"] == id.as_str(),
        "{started}"
    );
    assert!(is_no(&begin(""), "already running"));
    propose.finish().await;
    let told = told.lock().unwrap().join("|");
    assert!(
        told.starts_with("I could not propose a working repair, sir: the copy for the repair"),
        "{told}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The same for the TypeScript part, with JARVIS's own compiler and test runner
/// when its packages are installed here.
#[tokio::test]
async fn a_fix_in_typescript() {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules");
    if !packages.join("tsx").exists() {
        eprintln!("not tried: the packages of JARVIS are not installed here");
        return;
    }
    let Some(place) = Place::new("typescript") else { return };
    let write = |file: &str, text: &str| {
        let file = place.jarvis.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let test = |good: &str| {
        format!(
            "import {{ add }} from '../src/add.js';\nconst good = {good};\n\
             console.log(`=== Results: ${{good ? 1 : 0}} passed, ${{good ? 0 : 1}} failed ===`);\n\
             process.exit(good ? 0 : 1);\n"
        )
    };
    write("package.json", "{ \"name\": \"fixture\", \"type\": \"module\" }\n");
    write(
        "tsconfig.json",
        r#"{"compilerOptions": {"strict": true, "module": "NodeNext", "moduleResolution": "NodeNext", "target": "ES2022", "noEmit": true, "types": ["node"]}, "include": ["src", "tests"]}"#,
    );
    write(
        "src/add.ts",
        "export function add(a: number, b: number): number {\n  return a - b;\n}\n",
    );
    write("tests/oldTest.ts", &test("add(2, 0) === 2"));
    write("tests/fixed-set.json", r#"{"tests": ["oldTest"]}"#);
    // What tests/runAll.ts of JARVIS prints.
    write(
        "tests/runAll.ts",
        "import { spawnSync } from 'node:child_process';\n\
         const names = process.argv.find((a) => a.startsWith('--only='))!.slice(7).split(',');\n\
         let bad = 0;\n\
         for (const n of names) {\n\
           const ran = spawnSync(process.execPath, ['--import', 'tsx', `tests/${n}.ts`], { encoding: 'utf8' });\n\
           if (ran.status) bad++;\n\
           console.log(`  ${ran.status ? 'FAIL' : 'PASS'}    ${n.padEnd(20)} 5ms`, ran.stdout);\n\
         }\n\
         process.exit(bad ? 1 : 0);\n",
    );
    // The door leads to JARVIS's own packages.
    std::fs::remove_dir_all(place.jarvis.join("node_modules")).unwrap();
    let packages = packages.canonicalize().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&packages, place.jarvis.join("node_modules")).unwrap();
    #[cfg(windows)]
    {
        let to = place.jarvis.join("node_modules");
        let from = packages.to_string_lossy();
        let from = from.trim_start_matches(r"\\?\");
        let mut link = Command::new("cmd");
        link.args(["/d", "/c", "mklink", "/J"]).arg(&to).arg(from);
        assert!(link.status().unwrap().success());
    }
    place.git(&["add", "-A"]);
    place.git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "-m",
        "typescript",
    ]);
    let before = place.git(&["rev-parse", "HEAD"]);

    let good = |sign: &str| {
        json!({
            "files": [
                {"path": "src/add.ts", "edits": [{"old": "a - b", "new": format!("a {sign} b")}]},
                {"path": "tests/newTest.ts", "content": test("add(2, 3) === 5")},
            ],
            "testName": "newTest", "explanation": "the sign",
        })
    };
    // First one that the compiler refuses, and then the good one.
    let experts = Played::new(vec![good("+ c +"), good("+")], true);
    let (mender, _) = place.mender("data", experts);
    let said = format!(
        "TypeError: the sum is wrong\n    at add ({}:2:3)",
        place.jarvis.join("src").join("add.ts").display()
    );
    let failure = Failure {
        part: "tool:calculator".into(),
        message: said,
        ..Failure::default()
    };
    let id = mender.problems.note(&failure).issue.issue_id;
    let report = mender.propose(&id, &Stop::new()).await;
    assert_eq!(report.status, End::Proposed, "{}", tries(&report));
    assert!(report.attempts[0].result.contains("type check"), "{}", tries(&report));
    let labels: Vec<&str> = report.attempts[1]
        .checks
        .iter()
        .map(|check| check.label.as_str())
        .collect();
    assert_eq!(labels, ["type check", "tests: newTest, oldTest"]);
    let files = place.git(&["diff", "--name-only", &before, report.commit.as_ref().unwrap()]);
    assert_eq!(
        files, "src/add.ts\ntests/newTest.ts",
        "without the door to the packages"
    );
    let told = compare(
        &place.jarvis,
        &before,
        &report.commit.unwrap(),
        &mender.shells,
        &Stop::new(),
    )
    .await;
    assert_eq!(
        told.told(),
        "Compared with the version before: none of the 1 fixed tests is worse."
    );
    assert!(
        packages.join("tsx/package.json").is_file(),
        "nothing behind the door is touched"
    );
}
