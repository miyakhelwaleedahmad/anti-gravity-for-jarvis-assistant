//! The git tools, held against tests/recordings/git.jsonl in a small repository
//! of their own, and what must never be committed.

mod desk;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use desk::{Desk, args, recorded};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_hands::git::{Git, GitOverview, GitPush, push_target};
use jarvis_hands::run::{Program, environment, is_passed};
use jarvis_tools::{Look, Tool};
use serde_json::{Value, json};

struct Place {
    desk: Desk,
    repo: PathBuf,
    git: Arc<dyn Tool>,
    push: Arc<dyn Tool>,
}

impl Place {
    fn new(name: &str) -> Self {
        let desk = Desk::new(name);
        let projects = desk.work.join("projects");
        let repo = projects.join("gitplace");
        std::fs::create_dir_all(&repo).unwrap();
        // The folders of the owner's projects are read from the guard's settings.
        let settings = Settings::of([
            ("JARVIS_LEVEL2_POLICY", "ask"),
            ("JARVIS_PROJECT_DIRS", projects.to_str().unwrap()),
        ]);
        let place = Self {
            desk: desk.set(settings),
            repo,
            git: Arc::new(Git),
            push: Arc::new(GitPush),
        };
        place.own(&["init", "-q", "-b", "main"]);
        for (name, value) in [
            ("user.name", "Recorder"),
            ("user.email", "recorder@example.com"),
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
        ] {
            place.own(&["config", name, value]);
        }
        place
    }

    fn own(&self, args: &[&str]) {
        let ran = Command::new("git")
            .args(args)
            .current_dir(&self.repo)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
    }

    fn put(&self, name: &str, text: &str) {
        let file = self.repo.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    async fn does(&self, given: &Value) -> Value {
        let mut given = given.clone();
        let is_push = given["tool"] == "git_push";
        given.as_object_mut().unwrap().remove("tool");
        given["repo"] = json!(self.repo.to_str().unwrap());
        let (name, tool) = if is_push {
            ("git_push", &self.push)
        } else {
            ("git", &self.git)
        };
        self.desk.run(name, tool, &given).await
    }

    async fn commit(&self, message: &str) -> Value {
        let got = self.does(&json!({"action": "commit", "message": message})).await;
        serde_json::from_str(got.as_str().unwrap_or("{}")).unwrap()
    }
}

/// Numbers of commits and ages by name, as in the recording.
fn named(value: &Value) -> Value {
    let hash = jarvis_base::pattern::Pattern::fixed(r"\b[0-9a-f]{7,40}\b", "g");
    let ago = jarvis_base::pattern::Pattern::fixed(r"\b\d+ (?:seconds?|minutes?) ago", "g");
    serde_json::from_str(&ago.replace(&hash.replace(&value.to_string(), "<commit>"), "<ago>")).unwrap()
}

#[tokio::test]
async fn a_repository_is_worked_with_as_before() {
    let place = Place::new("git");
    let far = place.desk.work.join("far.git");
    let far = far.to_str().unwrap();
    let cases = recorded("git.jsonl");
    for (i, case) in cases.iter().enumerate() {
        // What was done by hand between two calls (tests/record/doing.ts).
        match i {
            3 => {
                place.put("a.txt", "one\n");
                place.put("b c.txt", "two\n");
            }
            8 => {
                place.put("a.txt", "one\nmore\n");
                place.own(&["add", "a.txt"]);
                place.put("a.txt", "one\nmore\nstill\n");
            }
            14 => place.put("id_rsa", "x"),
            15 => {
                std::fs::remove_file(place.repo.join("id_rsa")).unwrap();
                place.put("c.txt", &format!("password: {}\n", "correct-horse-".repeat(2)));
            }
            16 => std::fs::remove_file(place.repo.join("c.txt")).unwrap(),
            22 => {
                place.own(&["init", "-q", "--bare", "-b", "main", far]);
                place.own(&["remote", "add", "origin", far]);
            }
            _ => {}
        }
        let got = place.does(&case["in"]).await;
        let (now, was) = (named(&place.desk.tidy(&got)), named(&place.desk.tidy(&case["out"])));
        assert_eq!(now, was, "{i}: {}", case["in"]);
        let look = place
            .git
            .look(&args(&case["in"]), got.as_str().unwrap())
            .await
            .unwrap()
            .unwrap();
        let checked = was["check"]["status"] == "verified";
        assert_eq!(matches!(look, Look::Verified(_)), checked);
    }
    assert_eq!(cases.len(), 27);
}

#[tokio::test]
async fn no_key_gets_into_a_commit() {
    let place = Place::new("keys");
    let refuses = |got: &Value, what: &str| {
        let why = got["error"].as_str().unwrap_or_else(|| panic!("{got}")).to_owned();
        assert!(why.contains(what), "{why}");
    };
    // In a folder that is new, and beside a hundred others.
    place.put("new/deep/.env", "A=1");
    refuses(&place.commit("one").await, "new/deep/.env");
    std::fs::remove_file(place.repo.join("new/deep/.env")).unwrap();
    for i in 0..120 {
        place.put(&format!("many/{i:03}.txt"), "fine\n");
    }
    place.put("zz/last.txt", "api_key=abcdefghijklmnop1234567890\n");
    refuses(&place.commit("one").await, "zz/last.txt");
    // Staged already, in a repository without a commit.
    place.own(&["add", "-A"]);
    refuses(&place.commit("one").await, "zz/last.txt");
    place.own(&["rm", "-rq", "--cached", "."]);
    place.put("zz/last.txt", "fine\n");
    assert_eq!(place.commit("one").await["success"], true);
    // In a file that is known, among others that changed.
    place.put("many/000.txt", "changed\n");
    place.put("many/077.txt", "my password: correct-horse-battery\n");
    refuses(&place.commit("two").await, "many/077.txt");
    refuses(
        &place.commit("api_key=abcdefghijklmnop1234567890").await,
        "The commit message holds",
    );
    // Only what was asked for is looked at and taken.
    let one = json!({"action": "commit", "message": "two", "paths": ["many/000.txt"]});
    let got = place.does(&one).await;
    assert!(got.as_str().unwrap().contains("\"success\": true"), "{got}");
    let git_folder = json!({"action": "diff", "path": ".git/config"});
    assert!(
        place
            .does(&git_folder)
            .await
            .to_string()
            .contains("is not inside the repository")
    );
}

#[tokio::test]
async fn where_a_push_goes_is_known_before_it_goes() {
    let place = Place::new("target");
    let repo = place.repo.to_str().unwrap();
    assert_eq!(
        push_target(place.desk.work.join("nowhere").to_str().unwrap()),
        "origin/main"
    );
    place.put("a.txt", "one");
    place.commit("one").await;
    place.own(&["switch", "-q", "-c", "work"]);
    assert_eq!(push_target(repo), "origin/work");
    // A push is asked about every time.
    *place.desk.owner.yes.lock().unwrap() = false;
    let got = place.does(&json!({"tool": "git_push"})).await;
    assert!(got["refused"].as_str().unwrap().contains("not approved"), "{got}");
}

#[tokio::test]
async fn all_repositories_are_told_in_short() {
    let place = Place::new("overview");
    place.put("a.txt", "one\n");
    place.commit("first").await;
    place.put("a.txt", "two\n");
    place.put("b.txt", "new\n");
    std::fs::create_dir_all(place.desk.work.join("projects/no-repo")).unwrap();
    let settings = place.desk.settings.clone();
    let tool: Arc<dyn Tool> = Arc::new(GitOverview { settings });
    let got = place.desk.run("git_overview", &tool, &json!({})).await;
    let got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    let about = &got[0];
    assert_eq!(got.as_array().unwrap().len(), 1);
    assert_eq!(
        (&about["branch"], &about["changed"], &about["untracked"]),
        (&json!("main"), &json!(1), &json!(1))
    );
    assert_eq!(about["files"], json!(["M a.txt", "? b.txt"]));
    assert_eq!(about["diffSummary"], "1 file changed, 1 insertion(+), 1 deletion(-)");
    assert!(about["lastCommits"][0].as_str().unwrap().ends_with(" first"));
    // By hand somebody wrote a key into a message.
    place.own(&["commit", "-qam", "use api_key=abcdefghijklmnop1234567890"]);
    let got = place.desk.run("git_overview", &tool, &json!({})).await;
    assert!(
        got.to_string().contains("REDACTED") && !got.to_string().contains("abcdefghijklmnop"),
        "{got}"
    );
    let got = place
        .desk
        .run("git_overview", &tool, &json!({"path": "../../elsewhere"}))
        .await;
    let was = "Error: git_overview refused";
    assert!(
        got.as_str().is_some_and(|got| got.starts_with(was)) || got["refused"].is_string(),
        "{got}"
    );
}

#[tokio::test]
async fn another_program_has_an_end_and_knows_no_key() {
    assert!(is_passed("Path") && is_passed("LC_ALL") && is_passed("ProgramFiles(x86)"));
    for key in [
        "GEMINI_API_KEY",
        "SSH_AUTH_SOCK_TOKEN",
        "JARVIS_BRIDGE_TOKEN",
        "MY_SETTING",
        "path home",
        "",
    ] {
        assert!(!is_passed(key), "{key}");
    }
    assert!(environment().any(|(name, _)| name.eq_ignore_ascii_case("path")));
    let stop = Stop::new();
    // Git waits for its input here, and gets none: it ends by itself.
    let program = Program {
        name: "git",
        args: &["hash-object", "--stdin"],
        folder: Some(Path::new(env!("CARGO_MANIFEST_DIR"))),
        with: &[],
        limit: Duration::from_secs(20),
    };
    let ran = program.run(&stop).await.unwrap();
    assert_eq!(
        (ran.code, ran.out.trim()),
        (0, "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391")
    );
    let none = Program {
        name: "jarvis-no-such-program",
        ..program
    };
    assert!(none.run(&stop).await.unwrap_err().contains("could not start"));
    let slow = Program {
        args: &["-c", "alias.nap=!sleep 5", "nap"],
        limit: Duration::from_millis(300),
        ..program
    };
    assert!(slow.run(&stop).await.unwrap_err().contains("took longer"));
    stop.stop("enough");
    assert_eq!(program.run(&stop).await.unwrap_err(), "enough");
}
