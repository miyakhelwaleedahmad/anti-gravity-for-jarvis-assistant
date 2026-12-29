//! What a recording does not show: the owner's answers, links that lead out,
//! silence, two calls at once, and what must never be lost.

mod desk;

use std::sync::Arc;
use std::time::Duration;

use desk::{Desk, args};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_guard::question::{AgentIds, Goal, Source};
use jarvis_hands::files::FilesTool;
use jarvis_hands::github::{GithubRepo, GithubSearch};
use jarvis_hands::remember::{SaveRelation, SearchMemory};
use jarvis_hands::texts::{ExplainCode, WriteFile};
use jarvis_hands::weather::Weather;
use jarvis_hands::web::{Trending, WebSearch};
use jarvis_memory::store::New;
use jarvis_tools::{Look, Tool};
use serde_json::{Value, json};

fn report(got: &Value) -> Value {
    serde_json::from_str(got.as_str().unwrap_or_else(|| panic!("{got}"))).unwrap()
}

fn files(desk: &Desk) -> Arc<dyn Tool> {
    Arc::new(FilesTool::new(&desk.data()))
}

fn owner(request: &str) -> Who {
    Who {
        request: Some(request.to_owned()),
        source: Some(Source::Cli),
        ..Who::default()
    }
}

// ── Files ────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn what_is_changed_twice_can_be_brought_back() {
    let desk = Desk::new("back");
    desk.put("a.txt", "one");
    let tool = files(&desk);
    let first = desk
        .run(
            "files",
            &tool,
            &json!({"action": "modify", "path": "a.txt", "content": "two"}),
        )
        .await;
    let first = report(&first)["backup"].clone();
    tokio::time::sleep(Duration::from_millis(5)).await;
    desk.run(
        "files",
        &tool,
        &json!({"action": "modify", "path": "a.txt", "content": "three"}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    let back = desk
        .run("files", &tool, &json!({"action": "restore", "id": first}))
        .await;
    assert_eq!(report(&back)["success"], true);
    assert_eq!(std::fs::read_to_string(desk.work.join("a.txt")).unwrap(), "one");
    // The text that was there until now went into the trash, too.
    let trash = report(&desk.run("files", &tool, &json!({"action": "trash"})).await);
    let kept = trash["items"].as_array().unwrap().iter().map(|item| {
        let folder = desk.data().join("trash").join(item["id"].as_str().unwrap());
        std::fs::read_to_string(folder.join("a.txt")).unwrap()
    });
    let kept: Vec<String> = kept.collect();
    assert_eq!(kept, ["three", "two"], "the latest first");
}

#[tokio::test]
async fn nothing_is_put_over_something_that_is_there() {
    let desk = Desk::new("over");
    desk.put("a.txt", "old");
    let tool = files(&desk);
    let gone = report(
        &desk
            .run("files", &tool, &json!({"action": "delete", "path": "a.txt"}))
            .await,
    );
    desk.put("a.txt", "new");
    let id = gone["trashId"].clone();
    let back = report(&desk.run("files", &tool, &json!({"action": "restore", "id": id})).await);
    assert!(back["error"].as_str().unwrap().starts_with("Something is already at"));
    desk.put("b.txt", "b");
    let moved = report(
        &desk
            .run(
                "files",
                &tool,
                &json!({"action": "move", "path": "b.txt", "to": "a.txt"}),
            )
            .await,
    );
    assert!(moved["error"].as_str().unwrap().ends_with("already exists."));
    assert_eq!(std::fs::read_to_string(desk.work.join("a.txt")).unwrap(), "new");

    desk.put("box/c.txt", "c");
    let inside = json!({"action": "move", "path": "box", "to": "box/deep/box"});
    let moved = report(&desk.run("files", &tool, &inside).await);
    assert_eq!(moved["error"], "A folder cannot be moved into itself.");
    // The trash lies in it: it would go into itself.
    let all = report(
        &desk
            .run("files", &tool, &json!({"action": "delete", "path": "data"}))
            .await,
    );
    assert!(
        all["error"]
            .as_str()
            .unwrap()
            .contains("The JARVIS trash is in this folder")
    );
    let in_trash = json!({"action": "delete", "path": format!("data/trash/{}", id.as_str().unwrap())});
    let in_trash = report(&desk.run("files", &tool, &in_trash).await);
    assert_eq!(in_trash["error"], "Use empty_trash for what is in the trash.");
}

#[tokio::test]
async fn a_forged_note_in_the_trash_brings_nothing_out() {
    let desk = Desk::new("forged");
    desk.put("data/secret.txt", "secret");
    let note = json!({"id": "x", "kind": "previous-version", "originalPath": desk.work.join("a.txt"), "name": "../../secret.txt", "at": ""});
    desk.put("data/trash/x/trash-note.json", &note.to_string());
    let tool = files(&desk);
    let got = report(&desk.run("files", &tool, &json!({"action": "restore", "id": "x"})).await);
    assert!(got["success"] == false && !desk.work.join("a.txt").exists(), "{got}");
    let note = json!({"id": "y", "kind": "deleted", "originalPath": "C:\\Windows\\a.txt", "name": "a.txt", "at": ""});
    desk.put("data/trash/y/trash-note.json", &note.to_string());
    desk.put("data/trash/y/a.txt", "a");
    let got = report(&desk.run("files", &tool, &json!({"action": "restore", "id": "y"})).await);
    assert!(
        got["error"].as_str().unwrap().contains("only in the approved folders"),
        "{got}"
    );
}

#[test]
fn a_sum_or_a_list_has_its_limits() {
    let data = |given: Value| jarvis_hands::data::data(&args(&given));
    let many = "1 ".repeat(10_001);
    assert!(data(json!({"action": "stats", "numbers": many})).contains("more than 10000 numbers"));
    let odd = json!({"action": "calculate", "expression": "max(sqrt(-1), 1)"});
    assert!(data(odd).contains("not a finite number"));
}

#[tokio::test]
async fn a_text_in_another_writing_is_not_damaged() {
    let desk = Desk::new("writing");
    std::fs::write(desk.work.join("a.txt"), b"caf\xe9 one").unwrap();
    let tool = files(&desk);
    let given = json!({"action": "modify", "path": "a.txt", "find": "one", "replace": "two"});
    let got = report(&desk.run("files", &tool, &given).await);
    assert!(got["error"].as_str().unwrap().contains("not in UTF-8"));
    assert_eq!(std::fs::read(desk.work.join("a.txt")).unwrap(), b"caf\xe9 one");
    std::fs::write(desk.work.join("b.txt"), b"a\0b").unwrap();
    let given = json!({"action": "compare", "path": "a.txt", "other": "b.txt"});
    let got = report(&desk.run("files", &tool, &given).await);
    assert_eq!(got["error"], "b.txt is not a text file.");
}

#[tokio::test]
async fn a_search_shows_no_keys_and_has_an_end() {
    let desk = Desk::new("search");
    desk.put("box/id_rsa", "needle in a key");
    desk.put("box/a.txt", "a needle");
    desk.put("box/node_modules/b.txt", "a needle");
    let tool = files(&desk);
    let got = report(
        &desk
            .run(
                "files",
                &tool,
                &json!({"action": "search", "path": "box", "text": "needle"}),
            )
            .await,
    );
    let found = got["results"].as_array().unwrap();
    assert_eq!((found.len(), &found[0]["path"]), (1, &json!("a.txt")));
    let got = report(
        &desk
            .run(
                "files",
                &tool,
                &json!({"action": "search", "path": "box", "name": "rsa"}),
            )
            .await,
    );
    assert_eq!(got["results"], json!([{"path": "id_rsa"}]));

    let stop = Stop::new();
    let given = args(&json!({"action": "search", "path": "box", "text": "needle"}));
    let work = desk.let_through("files", &given, &Who::default(), &stop).await.unwrap();
    stop.stop("enough");
    let got = report(&json!(tool.clone().run(work).await.unwrap()));
    assert_eq!((&got["scanned"], &got["truncated"]), (&json!(0), &json!(true)));
}

/// Links are made without special rights only here.
#[cfg(unix)]
#[tokio::test]
async fn a_link_leads_nowhere() {
    use std::os::unix::fs::symlink;
    let desk = Desk::new("links");
    // Beside JARVIS's folder, and not one of the owner's.
    let out = desk.work.with_extension("out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("needle.txt"), "a needle").unwrap();
    std::fs::create_dir_all(desk.work.join("box")).unwrap();
    symlink(&out, desk.work.join("box/link")).unwrap();
    symlink(out.join("needle.txt"), desk.work.join("box/one.txt")).unwrap();
    let tool = files(&desk);
    let got = report(
        &desk
            .run(
                "files",
                &tool,
                &json!({"action": "search", "path": "box", "text": "needle"}),
            )
            .await,
    );
    assert_eq!(got["results"], json!([]));
    let listed = report(
        &desk
            .run("files", &tool, &json!({"action": "list", "path": "box", "depth": 3}))
            .await,
    );
    let kinds: Vec<&Value> = listed["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["type"])
        .collect();
    assert_eq!(kinds, ["link", "link"]);

    let read: Arc<dyn Tool> = Arc::new(jarvis_hands::texts::ReadFile);
    let got = desk.run("read_file", &read, &json!({"filePath": "box/one.txt"})).await;
    assert!(!got.to_string().contains("a needle"), "{got}");
    let write: Arc<dyn Tool> = Arc::new(WriteFile);
    desk.run(
        "write_file",
        &write,
        &json!({"filePath": "box/link/new.txt", "content": "x"}),
    )
    .await;
    assert!(!out.join("new.txt").exists());

    // Deleting a link takes the link, and not what it leads to.
    let gone = desk
        .run("files", &tool, &json!({"action": "delete", "path": "box"}))
        .await;
    assert_eq!(report(&gone)["success"], true);
    desk.run("files", &tool, &json!({"action": "empty_trash"})).await;
    assert!(out.join("needle.txt").exists());
    std::fs::remove_dir_all(&out).unwrap();
}

#[tokio::test]
async fn something_new_is_said_to_be_where_the_owner_looks() {
    let desk = Desk::new("where");
    let tool = files(&desk);
    for (path, place) in [
        ("Desktop/a", "created the folder a on your Desktop"),
        ("Documents/a", "created the folder a in your Documents"),
        ("a", "created the folder a in the JARVIS folder"),
    ] {
        let got = report(
            &desk
                .run(
                    "files",
                    &tool,
                    &json!({"action": "create", "path": path, "folder": true}),
                )
                .await,
        );
        assert_eq!(got["did"], place);
    }
    assert!(desk.work.join("home/Desktop/a").is_dir());
}

// ── One file ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn settings_with_keys_are_written_only_with_a_yes_and_never_shown() {
    let desk = Desk::new("env");
    desk.put("id_ed25519", "PRIVATE");
    desk.put("server.key", "PRIVATE");
    let explain: Arc<dyn Tool> = Arc::new(ExplainCode);
    for file in ["id_ed25519", "server.key"] {
        let got = desk.run("explain_code", &explain, &json!({"file_path": file})).await;
        assert!(!got.to_string().contains("PRIVATE"), "{got}");
    }
    let write: Arc<dyn Tool> = Arc::new(WriteFile);
    let given = json!({"filePath": ".env", "content": "A=1"});
    *desk.owner.yes.lock().unwrap() = false;
    let got = desk.run("write_file", &write, &given).await;
    assert!(!desk.work.join(".env").exists(), "{got}");
    *desk.owner.yes.lock().unwrap() = true;
    let got = desk.run("write_file", &write, &given).await;
    assert!(got.as_str().unwrap().starts_with("File written: "));
    let look = write.look(&args(&given), got.as_str().unwrap()).await.unwrap().unwrap();
    assert_eq!(look, Look::Verified(".env holds the 3 characters written".into()));
    desk.put(".env", "A=2");
    let look = write.look(&args(&given), got.as_str().unwrap()).await.unwrap().unwrap();
    assert_eq!(look, Look::Failed(".env holds different text".into()));
    let got = desk
        .run(
            "write_file",
            &write,
            &json!({"filePath": "sub/.gitconfig", "content": ""}),
        )
        .await;
    assert!(got.to_string().contains("protected file"), "{got}");
}

// ── The web ──────────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn silence_and_stop_end_a_question_to_the_web() {
    let desk = Desk::new("silence");
    let keys = Settings::of([("SERPER_API_KEY", "a-secret-key"), ("YOUTUBE_API_KEY", "another-key")]);
    let web = desk.web(keys);
    let script = |page: Value| *desk.server.pages.lock().unwrap() = [page].into();
    let search: Arc<dyn Tool> = Arc::new(WebSearch(web.clone()));
    script(json!("silence"));
    let start = tokio::time::Instant::now();
    let got = desk.run("web_search", &search, &json!({"query": "cats"})).await;
    assert_eq!(got["threw"], "web_search failed: the server took longer than 8000 ms");
    assert!(start.elapsed() < Duration::from_secs(9));

    script(json!("silence"));
    let stop = Stop::new();
    let given = args(&json!({"location": "Lahore"}));
    let work = desk
        .let_through("get_weather", &given, &Who::default(), &stop)
        .await
        .unwrap();
    let weather: Arc<dyn Tool> = Arc::new(Weather(web.clone()));
    let run = tokio::spawn(weather.run(work));
    tokio::time::sleep(Duration::from_secs(1)).await;
    stop.stop("enough");
    let start = tokio::time::Instant::now();
    assert!(run.await.unwrap().unwrap().starts_with("Error: Could not reach"));
    assert!(start.elapsed() < Duration::from_millis(100));

    // A server that says the key back does not get it into the answer.
    script(json!([400, "no such key: another-key"]));
    let trending: Arc<dyn Tool> = Arc::new(Trending(web));
    let got = desk.run("youtube_trending", &trending, &json!({})).await;
    assert!(got.to_string().contains("HTTP 400: no such key: ***"), "{got}");
}

#[tokio::test]
async fn the_github_token_goes_only_to_github() {
    let desk = Desk::new("token");
    let web = desk.web(Settings::of([("GITHUB_TOKEN", " a-token ")]));
    let repo: Arc<dyn Tool> = Arc::new(GithubRepo(web.clone()));
    for bad in ["../user", "a/..", "a/b/c", "https://evil.example/a/b", ""] {
        let got = desk.run("github_repo", &repo, &json!({"repo": bad})).await;
        assert!(got.to_string().contains("is not owner/name"), "{bad}: {got}");
    }
    assert!(desk.server.asked.lock().unwrap().is_empty());
    let search: Arc<dyn Tool> = Arc::new(GithubSearch(web));
    *desk.server.pages.lock().unwrap() = [json!([200, {"items": []}])].into();
    desk.run("github_search", &search, &json!({"query": "a&b=c"})).await;
    let asked = desk.server.asked.lock().unwrap();
    assert_eq!(
        asked[0].url,
        "https://api.github.com/search/repositories?q=a%26b%3Dc&per_page=5"
    );
    assert!(asked[0].headers.contains(&("Authorization", "Bearer a-token".into())));
}

// ── Keeping a fact ───────────────────────────────────────────────────────────

fn exam(day: &str) -> Value {
    json!({"entity1": "User", "relation": "HAS_EXAM_ON", "entity2": day})
}

#[tokio::test(start_paused = true)]
async fn the_owner_is_asked_once_and_sees_what_is_kept() {
    let desk = Desk::new("once");
    let keeper = desk.keeper();
    let tool: Arc<dyn Tool> = Arc::new(SaveRelation::new(keeper.clone()));
    let facts = || keeper.store.all().0.len();
    let asked = || desk.owner.asked.lock().unwrap().len();
    let who = owner("Remember my exams");

    *desk.owner.yes.lock().unwrap() = false;
    let no = desk.run_for("save_relation", &tool, &exam("Friday"), &who).await;
    assert_eq!(report(&no)["error"], "APPROVAL_DENIED");
    assert!(desk.owner.asked.lock().unwrap()[0].contains("\"User HAS_EXAM_ON Friday\""));
    *desk.owner.yes.lock().unwrap() = true;
    let again = desk.run_for("save_relation", &tool, &exam("Friday"), &who).await;
    assert_eq!(
        (report(&again)["error"].as_str(), asked(), facts()),
        (Some("APPROVAL_DENIED"), 1, 0)
    );
    // In another request it is another question.
    desk.run_for("save_relation", &tool, &exam("Friday"), &owner("My exam is on Friday"))
        .await;
    assert_eq!((asked(), facts()), (2, 1));

    // Two at the same moment: one question, one fact.
    *desk.owner.thinks.lock().unwrap() = Duration::from_secs(5);
    let monday = exam("Monday");
    let both = tokio::join!(
        desk.run_for("save_relation", &tool, &monday, &who),
        desk.run_for("save_relation", &tool, &monday, &who),
    );
    assert_eq!(both.0, "I will remember, sir: you have exam on Monday.");
    assert_eq!(
        both.1,
        "Already kept in long-term memory: \"User HAS_EXAM_ON Monday\". Not stored again."
    );
    assert_eq!((asked(), facts()), (3, 2));
    assert!(keeper.store.all().0.iter().all(|fact| fact.confirmed == Some(true)));
}

#[tokio::test(start_paused = true)]
async fn a_yes_after_the_end_keeps_nothing() {
    let desk = Desk::new("late");
    let keeper = desk.keeper();
    *desk.owner.thinks.lock().unwrap() = Duration::from_secs(5);
    let tool: Arc<dyn Tool> = Arc::new(SaveRelation::new(keeper.clone()));
    let stop = Stop::new();
    let who = owner("Remember my exams");
    let work = desk
        .let_through("save_relation", &args(&exam("Friday")), &who, &stop)
        .await
        .unwrap();
    let run = tokio::spawn(tool.clone().run(work));
    tokio::time::sleep(Duration::from_secs(1)).await;
    stop.stop("enough");
    let got = run.await.unwrap().unwrap();
    assert!(
        got.contains("this request was stopped before your answer counted"),
        "{got}"
    );
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(keeper.store.all().0.is_empty());
}

#[tokio::test(start_paused = true)]
async fn who_asks_for_a_fact_makes_a_difference() {
    let trust = Settings::of([("JARVIS_LEVEL2_POLICY", "trust")]);
    let desk = Desk::with("who", trust);
    let keeper = desk.keeper();
    let tool: Arc<dyn Tool> = Arc::new(SaveRelation::new(keeper.clone()));
    let asked = || std::mem::take(&mut *desk.owner.asked.lock().unwrap());
    let lahore = json!({"entity1": "User", "relation": "LIVES_IN", "entity2": "Lahore"});

    // The owner's own "remember that …" is the yes.
    let said = desk
        .run_for(
            "save_relation",
            &tool,
            &lahore,
            &owner("remember that I live in Lahore"),
        )
        .await;
    assert_eq!(
        (said, asked().len()),
        (json!("I will remember, sir: you live in Lahore."), 0)
    );
    // For an agent it is not, and the question says who asks.
    let agent = Who {
        agent: Some("JARVIS › Memory Agent".into()),
        agent_ids: Some(AgentIds {
            agent: "a".into(),
            task: "t".into(),
            root_task: "r".into(),
        }),
        ..owner("remember that my exam is on Friday")
    };
    desk.run_for("save_relation", &tool, &exam("Friday"), &agent).await;
    let shown = asked();
    assert!(shown.len() == 1 && shown[0].contains("Memory Agent"), "{shown:?}");
    // It compares facts, and gets only those of today.
    let search: Arc<dyn Tool> = Arc::new(SearchMemory(keeper.clone()));
    let moved = New {
        confirmed: true,
        ..New::said("User LIVES_IN Karachi")
    };
    keeper.remember(&moved).unwrap();
    let before = json!({"query": "where did I live before"});
    let for_owner = desk
        .run_for("search_memory", &search, &before, &owner("where was I"))
        .await;
    let for_agent = desk.run_for("search_memory", &search, &before, &agent).await;
    assert!(for_owner.to_string().contains("Lahore") && !for_agent.to_string().contains("Lahore"));
    // In a goal nothing is kept and nobody is asked.
    let goal = Who {
        goal: Some(Goal {
            id: "g".into(),
            task: "t".into(),
            title: "Find a laptop".into(),
        }),
        ..Who::default()
    };
    let got = desk.run_for("save_relation", &tool, &exam("Sunday"), &goal).await;
    assert!(got.to_string().contains("inside the goal") && asked().is_empty());

    // By voice: what cannot be said word for word has to be typed.
    *desk.owner.thinks.lock().unwrap() = Duration::from_secs(60);
    let voice = Who {
        source: Some(Source::Voice),
        ..owner("my sister lives far away")
    };
    let long = "Lahore, Punjab, Pakistan, near the old city by the river Ravi";
    let long = json!({"entity1": "User's sister", "relation": "LIVES_IN", "entity2": long});
    for (fact, level) in [(&exam("Tuesday"), "(level 1)"), (&long, "(level 3)")] {
        let run = desk.run_for("save_relation", &tool, fact, &voice);
        // The question is looked at while it waits.
        let look = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            desk.guard.gate.waiting().unwrap_or_default()
        };
        let waiting = tokio::select! {
            got = run => panic!("{got}"),
            waiting = look => waiting,
        };
        assert!(waiting.ends_with(level), "{waiting}");
    }
}
