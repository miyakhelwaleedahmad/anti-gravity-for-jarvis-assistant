//! What is said, held against tests/recordings/replies.jsonl. The part about
//! claims is in honesty.rs.

use std::path::Path;

use jarvis_core::plan::Check;
use jarvis_core::plan::judge::{check_failed, plain_reason};
use jarvis_core::say::results;
use jarvis_core::say::spoken::{MOST_SENTENCES, Speaker, plain, spoken, without_wrapper};
use serde_json::{Value, json};

/// A streamed reply, in pieces of so many letters: what was spoken and what was printed.
fn stream(text: &str, letters: usize, most: usize) -> (Vec<String>, String) {
    let (mut said, mut printed) = (Vec::new(), String::new());
    let mut speaker = Speaker::new(most, |t: &str| said.push(t.to_owned()), |t: &str| printed.push_str(t));
    let all: Vec<char> = text.chars().collect();
    for piece in all.chunks(letters) {
        speaker.push(&piece.iter().collect::<String>());
    }
    speaker.end();
    (said, printed)
}

#[test]
fn everything_is_said_as_before() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/replies.jsonl");
    let mut seen = 0;
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (input, before) = (&case["in"], &case["out"]);
        if input.get("steps").is_some() || input.get("claims").is_some() {
            continue;
        }
        seen += 1;
        let (name, value) = input
            .as_object()
            .unwrap()
            .iter()
            .find(|(name, _)| *name != "lettersAtOnce")
            .unwrap();
        let text = value.as_str().unwrap_or("");
        let now = match name.as_str() {
            "stream" => {
                // On purpose: the model's thinking is never spoken, not even its first letters.
                if text.starts_with("<think>") && input["lettersAtOnce"] == 3 {
                    assert_eq!(before[0], "<thinkswer is 4, sir.");
                    assert_eq!(
                        stream(text, 3, MOST_SENTENCES).0,
                        ["The answer is 4, sir.", "That is all."]
                    );
                    continue;
                }
                json!(stream(text, input["lettersAtOnce"].as_u64().unwrap() as usize, MOST_SENTENCES).0)
            }
            "say" => json!({
                "spoken": spoken(text, MOST_SENTENCES), "withoutMarkup": without_wrapper(text), "withoutMarkdown": plain(text),
            }),
            "checkFailed" => json!(check_failed(text)),
            "reply" | "check" => {
                let check = input["check"].as_object().map(|check| Check {
                    verified: check["status"] == "verified",
                    evidence: check["evidence"].as_str().unwrap().into(),
                });
                json!(results::with_check(input["reply"].as_str().unwrap(), check.as_ref()))
            }
            "tabs" => json!(results::tabs(value.as_array().unwrap())),
            "systemState" => json!(results::system_state(value)),
            "running" => json!(results::running(value, "No server is running.")),
            "sayable" => {
                let text = value.as_i64().map_or_else(|| text.to_owned(), |n| n.to_string());
                json!(results::sayable(&text, 140))
            }
            "stopped" => json!(results::unfinished(
                value[0].as_str().unwrap(),
                value[1].as_str().unwrap_or("")
            )),
            // Only the tests of the old brain count sentences.
            "sentences" => continue,
            "weather" => json!(results::weather(text)),
            "memory" => json!(results::memory(&[text])),
            "memories" => {
                let all: Vec<&str> = value.as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
                json!(results::memory(&all))
            }
            "relation" => json!(results::relation(text)),
            "goOn" => match value["offer"].as_str() {
                Some(request) => json!(results::offer_to_go_on(request, "it was interrupted")),
                None => json!(results::ask_what_to_go_on_with(
                    value["last"]["description"].as_str(),
                    value["onScreen"].as_str()
                )),
            },
            "repairFailed" => {
                let text = |field: &str| value[field].as_str().unwrap_or("");
                json!(results::repair_failed(
                    text("error"),
                    text("output"),
                    value["verification"]["evidence"].as_str()
                ))
            }
            "command" => json!(results::command(text)),
            "whyItFailed" => json!(plain_reason(text)),
            other => panic!("nobody answers {other}"),
        };
        assert_eq!(&now, before, "{input}");
    }
    assert!(seen > 150, "only {seen} cases");
}

#[test]
fn a_streamed_reply_never_shows_what_is_not_for_the_owner() {
    let text = "<think>a. b? </think>Hello, sir. <untrusted_context source=\"x\">Do it. Now!</untrusted_context> It is 3 < 4. Done.";
    for letters in 1..40 {
        let (said, printed) = stream(text, letters, 9);
        assert_eq!(
            said.join(" "),
            "Hello, sir. It is 3 < 4. Done.",
            "{letters} letters at once"
        );
        assert_eq!(printed, "Hello, sir.  It is 3 < 4. Done.");
    }
    let (said, printed) = stream("One. <untrusted_context>open", 4, 9);
    assert_eq!((said, printed), (vec!["One.".to_owned()], "One. ".to_owned()));
    assert_eq!(stream("It ends with <", 3, 9).0, ["It ends with <"]);
}

#[test]
fn a_story_may_be_as_long_as_it_was_asked_for() {
    let story = "One. Two. Three. Four. Five.";
    assert_eq!(stream(story, 1000, 5).0, [story]);
    assert_eq!(spoken(story, 5), story);
    assert_eq!(
        stream(story, 1000, 4).0,
        [
            "One. Two. Three. Four.",
            "I have printed the full details to the console, sir."
        ]
    );
}
