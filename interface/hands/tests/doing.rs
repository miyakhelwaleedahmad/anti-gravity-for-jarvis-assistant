//! The tools at work, held against tests/recordings/doing.jsonl and thinking.jsonl.

mod desk;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use desk::{Desk, args, recorded};
use jarvis_base::settings::Settings;
use jarvis_guard::Who;
use jarvis_guard::question::Source;
use jarvis_hands::data::Data;
use jarvis_hands::files::FilesTool;
use jarvis_hands::github::{GithubRepo, GithubSearch};
use jarvis_hands::history::History;
use jarvis_hands::notes::MemoryBrain;
use jarvis_hands::remember::{ForgetMemory, SaveRelation, SearchMemory, not_shown};
use jarvis_hands::texts::{ExplainCode, ReadFile, WriteFile};
use jarvis_hands::weather::Weather;
use jarvis_hands::web::{NewsSearch, Trending, WebSearch};
use jarvis_memory::store::New;
use jarvis_tools::Tool;
use jarvis_tools::registry::Books;
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;

#[tokio::test]
async fn files_are_worked_with_as_before() {
    let desk = Desk::new("files");
    for (name, text) in [(".env", ""), ("package.json", "{}")] {
        desk.put(name, text);
    }
    let tool: Arc<dyn Tool> = Arc::new(FilesTool::new(&desk.data()));
    let mut deleted = json!("");
    let mut seen = 0;
    for case in recorded("doing.jsonl") {
        let Some(given) = case["in"].get("files") else {
            continue;
        };
        seen += 1;
        let mut given = given.clone();
        if given["id"] == "the last deleted" {
            given["id"] = deleted.clone();
        }
        if given["path"] == "<work>" {
            given["path"] = json!(desk.work.to_str().unwrap());
        }
        let got = desk.run("files", &tool, &given).await;
        let report: Value = got
            .as_str()
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        if report["trashId"].is_string() {
            deleted = report["trashId"].clone();
        }
        // The guard refuses these before the tool does, with the same words.
        if let Some(why) = got["refused"].as_str() {
            let was = case["out"]["error"]
                .as_str()
                .unwrap()
                .replace(" (.bat)", "")
                .replace("delete a", "delete, move or rename a");
            assert!(why.contains(&was) || given["action"] == "fly", "{given}: {why}");
            continue;
        }
        assert_eq!(desk.tidy(&got), desk.tidy(&case["out"]), "{given}");
        // What the look afterwards says is what the tool saw itself.
        let look = tool.look(&args(&given), got.as_str().unwrap()).await.unwrap().unwrap();
        let checked = report["check"]["status"] == "verified";
        assert_eq!(matches!(look, jarvis_tools::Look::Verified(_)), checked);
    }
    assert_eq!(seen, 43);
}

#[tokio::test(start_paused = true)]
async fn the_web_is_asked_as_before() {
    let mut seen = 0;
    for case in recorded("doing.jsonl") {
        let input = &case["in"];
        let Some(pages) = input["pages"].as_array() else {
            continue;
        };
        seen += 1;
        let desk = Desk::new("web");
        *desk.server.pages.lock().unwrap() = pages.iter().cloned().collect();
        let keys = input["settings"].as_array().into_iter().flatten();
        let web = desk.web(Settings::of(keys.map(|key| (key.as_str().unwrap(), "k"))));
        let name = input["tool"].as_str().unwrap();
        let tool: Arc<dyn Tool> = match name {
            "web_search" => Arc::new(WebSearch(web)),
            "news_search" => Arc::new(NewsSearch(web)),
            "youtube_trending" => Arc::new(Trending(web)),
            "github_search" => Arc::new(GithubSearch(web)),
            "github_repo" => Arc::new(GithubRepo(web)),
            _ => Arc::new(Weather(web)),
        };
        let got = desk.run(name, &tool, &input["args"]).await;
        let asked = desk.server.asked.lock().unwrap();
        let asked: Vec<Value> = asked
            .iter()
            .map(|ask| {
                let mut headers: Vec<&str> = ask.headers.iter().map(|(name, _)| *name).collect();
                let mut one = json!({"url": ask.url, "method": "GET"});
                if let Some(body) = &ask.body {
                    headers.push("Content-Type");
                    one["method"] = json!("POST");
                    one["body"] = body.clone();
                }
                one["headers"] = json!(headers);
                one
            })
            .collect();
        assert_eq!(json!(asked), case["out"]["asked"], "{input}");
        let was = &case["out"]["got"];
        // In other words: the number of the failure, which the old brain left out.
        if was["threw"].is_string() {
            assert_eq!(got["threw"], "web_search failed: HTTP 500: {}");
            continue;
        }
        let blank = jarvis_base::pattern::Pattern::fixed(r"\n{2,}", "g");
        let plain = |value: &Value| match desk.tidy(value) {
            Value::String(text) => json!(blank.replace(&text, "\n\n")),
            other => other,
        };
        assert_eq!(plain(&got), plain(was), "{input}");
    }
    assert_eq!(seen, 27);
}

#[tokio::test]
async fn single_files_are_read_and_written_as_before() {
    let desk = Desk::new("texts");
    desk.put(".env", "");
    desk.put("src/app.ts", "export const a = 1;\n");
    desk.put("src/long.py", &"print(\"x\")\n".repeat(700));
    let mut seen = 0;
    for case in recorded("doing.jsonl") {
        let (input, was) = (&case["in"], &case["out"]);
        let name = input["tool"].as_str().unwrap_or_default();
        let tool: Arc<dyn Tool> = match name {
            "read_file" => Arc::new(ReadFile),
            "write_file" => Arc::new(WriteFile),
            "explain_code" => Arc::new(ExplainCode),
            _ => continue,
        };
        seen += 1;
        let got = desk.run(name, &tool, &input["args"]).await;
        if let Some(why) = got["refused"].as_str() {
            let was = was.as_str().unwrap().split(" - ").nth(1).unwrap();
            assert!(why.contains(was), "{input}: {why}");
        } else if input["args"]["filePath"] == "none.txt" {
            assert!(got.as_str().unwrap().starts_with("Error reading file: "));
        } else {
            assert_eq!(desk.tidy(&got), desk.tidy(was), "{input}");
        }
    }
    assert_eq!(seen, 15);
}

#[tokio::test]
async fn sums_lists_and_logs_are_as_before() {
    let desk = Desk::new("data");
    let tool: Arc<dyn Tool> = Arc::new(Data);
    let mut seen = 0;
    for case in recorded("thinking.jsonl") {
        if case["in"]["tool"] != "data_tools" {
            continue;
        }
        seen += 1;
        let got = desk.run("data_tools", &tool, &case["in"]["args"]).await;
        assert_eq!(desk.tidy(&got), desk.tidy(&case["out"]), "{}", case["in"]);
    }
    assert_eq!(seen, 68);
}

#[tokio::test]
async fn the_tasks_of_a_day_are_told_as_before() {
    let desk = Desk::new("history");
    let cases = recorded("thinking.jsonl");
    let log = cases.iter().find(|case| case["in"] == "the log of tasks").unwrap();
    let log: Vec<&str> = log["out"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    desk.put("data/episodes.jsonl", &format!("{}\n", log.join("\n")));
    let tool: Arc<dyn Tool> = Arc::new(History {
        books: Arc::<Books>::default(),
        diary: desk.diary(),
        world: desk.world(),
    });
    let mut seen = 0;
    for case in cases.iter().filter(|case| case["in"]["tool"] == "action_history") {
        let given = &case["in"]["args"];
        let got = desk.tidy(&desk.run("action_history", &tool, given).await);
        // The calls of just now are the registry's own; below.
        if given.get("day").is_none() && given.get("about").is_none() {
            assert_eq!(got, json!({"approvals": [], "calls": []}));
            continue;
        }
        seen += 1;
        assert_eq!(got, desk.tidy(&case["out"]), "{given}");
    }
    assert_eq!(seen, 10);
}

#[tokio::test]
async fn facts_are_kept_found_and_forgotten_as_before() {
    let desk = Desk::new("memory");
    let keeper = desk.keeper();
    let mut seen = 0;
    for case in recorded("thinking.jsonl") {
        let (input, was) = (&case["in"], &case["out"]);
        if !was["facts"].is_array() {
            continue;
        }
        seen += 1;
        desk.clock.fetch_add(DAY, Ordering::SeqCst);
        let name = input["tool"].as_str().unwrap();
        let tool: Arc<dyn Tool> = match name {
            "search_memory" => Arc::new(SearchMemory(keeper.clone())),
            "save_relation" => Arc::new(SaveRelation::new(keeper.clone())),
            "forget_memory" => Arc::new(ForgetMemory(keeper.clone())),
            _ => {
                for i in 1..=6 {
                    let fact = format!("User OWNS blue cup number {i}");
                    keeper.remember(&New::said(&fact)).unwrap();
                }
                continue;
            }
        };
        let who = Who {
            request: input["request"].as_str().map(str::to_owned),
            source: Some(Source::Cli),
            ..Who::default()
        };
        let got = desk.run_for(name, &tool, &input["args"], &who).await;
        assert_eq!(desk.tidy(&got), desk.tidy(&was["got"]), "{input}");
        let facts: Vec<String> = keeper.store.all().0.into_iter().map(|fact| fact.fact).collect();
        assert_eq!(json!(facts), was["facts"], "{input}");
        // What it says is so.
        let report = got.as_str().unwrap_or_default();
        if report.starts_with("I will remember") || report.contains("\"factStore\":\"deleted\"") {
            let look = tool.look(&args(&input["args"]), report).await.unwrap().unwrap();
            assert!(matches!(look, jarvis_tools::Look::Verified(_)), "{input}: {look:?}");
        }
    }
    assert_eq!(seen, 30);
}

#[test]
fn what_can_be_shown_and_what_was_said_is_judged_as_before() {
    let (mut shown, mut said) = (0, 0);
    for case in recorded("thinking.jsonl") {
        let (input, was) = (&case["in"], &case["out"]);
        if let Some(value) = input["shown"].as_str() {
            shown += 1;
            let now = not_shown(&["User", "LIKES", value], &format!("User LIKES {value}"));
            assert_eq!(json!(now), *was, "{input}");
        } else if let Some(request) = input["said"].as_str() {
            said += 1;
            let now = jarvis_guard::trust::said_to_remember(input["fact"].as_str().unwrap(), request);
            assert_eq!(json!(now), *was, "{input}");
        }
    }
    assert_eq!((shown, said), (32, 14));
}

#[tokio::test]
async fn the_notes_do_what_the_owner_says_as_before() {
    let (mut desk, mut seen) = (Desk::new("notes"), 0);
    let brain = |desk: &Desk| {
        let keeper = desk.keeper();
        Arc::new(MemoryBrain {
            notes: keeper.notes.clone(),
            likings: keeper.likings.clone(),
            errors: None,
        })
    };
    let mut tool: Arc<dyn Tool> = brain(&desk);
    let long = "x".repeat(20_001);
    let mut has_vault = false;
    for case in recorded("thinking.jsonl") {
        let input = &case["in"];
        let Some(action) = input["notes"].as_str() else {
            continue;
        };
        if input.get("vault").is_none() && !has_vault {
            has_vault = true;
            std::fs::create_dir_all(desk.work.join("vault/.obsidian")).unwrap();
            let vault = desk.work.join("vault").to_str().unwrap().to_owned();
            desk.settings = desk.settings.clone().with("JARVIS_OBSIDIAN_VAULT", &vault);
            tool = brain(&desk);
        }
        seen += 1;
        desk.clock.fetch_add(60_000, Ordering::SeqCst);
        let value = input["value"].as_str().unwrap();
        let value = if value == "20,001 letters x" { &long } else { value };
        let given = json!({"action": action, "value": value});
        let got = desk.run("memory_brain", &tool, &given).await;
        assert_eq!(desk.tidy(&got), desk.tidy(&case["out"]), "{input}");
        let report: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
        let look = tool.look(&args(&given), got.as_str().unwrap()).await.unwrap().unwrap();
        let good = report["success"] == true;
        assert_eq!(
            matches!(look, jarvis_tools::Look::Verified(_)),
            good,
            "{input}: {look:?}"
        );
    }
    assert_eq!(seen, 41);
    // Somebody changed the note meanwhile, and what was said is no longer so.
    let given = json!({"action": "learn", "value": "I like short jokes"});
    let got = desk.run("memory_brain", &tool, &given).await;
    let path = "vault/JARVIS/03 Preferences/Likes short jokes.md";
    let text = std::fs::read_to_string(desk.work.join(path)).unwrap();
    desk.put(path, &text.replace("status: active", "status: forgotten"));
    let look = tool.look(&args(&given), got.as_str().unwrap()).await.unwrap().unwrap();
    assert!(matches!(look, jarvis_tools::Look::Failed(_)), "{look:?}");
}

#[test]
fn two_texts_are_compared_as_before() {
    let mut seen = 0;
    for case in recorded("thinking.jsonl") {
        let Some(pair) = case["in"]["compared"].as_array() else {
            continue;
        };
        seen += 1;
        let most = case["in"]["most"].as_u64().unwrap() as usize;
        let long = "x\n".repeat(2_001);
        let text = |i: usize| pair[i].as_str().map(|t| if t == "long" { &*long } else { t }).unwrap();
        let now = jarvis_hands::files::diff(text(0), text(1), "a", "b", most);
        let now = match now {
            Ok((diff, changed, whole)) => json!({"diff": diff, "changed": changed, "truncated": !whole}),
            Err(why) => json!({ "threw": why }),
        };
        assert_eq!(now, case["out"], "{}", case["in"]);
    }
    assert_eq!(seen, 45);
}
