//! Every screen, drawn from a real answer of JARVIS (tests/views.json; the
//! JARVIS test `interfaceViewsTest` checks that its fields are the current ones).

use eframe::egui::{self, Shape};
use jarvis_interface::live::Approval;
use jarvis_interface::parts::{self, Tone};
use jarvis_interface::screens;
use jarvis_interface::views::{Page, Screen};

fn page(screen: Screen) -> Page {
    let all: serde_json::Value = serde_json::from_str(include_str!("views.json")).unwrap();
    let data = &all[screen.view().unwrap()];
    assert!(data.is_object(), "{screen:?} is missing in views.json");
    Page::read(screen, &serde_json::json!({ "ok": true, "data": data }).to_string())
        .unwrap_or_else(|e| panic!("{screen:?}: {e}"))
}

fn words(page: &Page, width: f32, filter: &str, approval: Option<&Approval>) -> String {
    fn add(s: &Shape, out: &mut String) {
        match s {
            Shape::Text(t) => *out += &format!("{}\n", t.galley.text()),
            Shape::Vec(v) => v.iter().for_each(|s| add(s, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 6000.0)));
    let mut filter = filter.to_owned();
    let mut text = String::new();
    for _ in 0..2 {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect,
                ..Default::default()
            },
            |ui| {
                assert_eq!(
                    screens::show(ui, page, &mut filter, approval),
                    None,
                    "nothing was clicked"
                );
            },
        );
        output.textures_delta.clear();
        text.clear();
        output.shapes.iter().for_each(|s| add(&s.shape, &mut text));
    }
    text
}

#[test]
fn every_screen_shows_its_data_wide_and_narrow() {
    for (screen, parts) in [
        (
            Screen::Overview,
            &[
                "Latest task",
                "Find the newest news",
                "Safe control",
                "Gemini is busy",
                "Away: no key or mouse, for",
                "A guess by JARVIS's eyes",
                "Collect the prices",
                "Its time is over",
            ][..],
        ),
        (
            Screen::Conversation,
            &["What do you remember about me?", "Notepad is open, sir."],
        ),
        (
            Screen::Voice,
            &["Wake word", "Not connected", "Unavailable: JARVIS does not report it"],
        ),
        (
            Screen::Tasks,
            &[
                "Read the best two pages",
                "The page did not load in 30 s",
                "get_permission_status",
            ],
        ),
        (
            Screen::Agents,
            &[
                "Compare two laptops",
                "Now: Reading page 2",
                "Agent created",
                "Not working now",
            ],
        ),
        (
            Screen::Tools,
            &[
                "1 failing again and again",
                "Last error: It broke",
                "Failing: used 4 times, 3 failed",
                "In all: worked 1, failed 9, little proof",
            ],
        ),
        (Screen::Browser, &["JARVIS's Chrome", "The page did not load"]),
        (
            Screen::Pc,
            &[
                "Refused",
                "You asked: delete everything",
                "Open app notepad",
                "Program in front",
                "chrome",
                "At the PC",
                "does not speak up",
            ],
        ),
        (Screen::Memory, &["User is a vegetarian", "3 saved facts"]),
        (
            Screen::Goals,
            &["Morning news", "Two of five sources read", "Due now", "Not implemented"],
        ),
        (
            Screen::Health,
            &[
                "AI model",
                "A page did not load",
                "RAM of this PC",
                "Quick memory (Redis)",
                "What JARVIS knows about itself",
                "9 of 86",
                "web_search",
            ],
        ),
        (
            Screen::Approvals,
            &["Nothing is waiting.", "Delete file: old.txt", "no answer in time"],
        ),
        (Screen::Activity, &["get_permission_status"]),
        (
            Screen::Notifications,
            &[
                "Memory backup finished",
                "JARVIS only shows here",
                "must be done in 25 minutes",
                "Not wanted",
            ],
        ),
        (
            Screen::Models,
            &[
                "about $0.0004 for 1 of 1 calls",
                "1200 tokens in, 80 out",
                "Groq answered instead of Gemini",
            ],
        ),
    ] {
        let page = page(screen);
        for width in [380.0, 760.0, 1400.0] {
            let text = words(&page, width, "", None);
            for part in parts {
                assert!(
                    text.contains(part),
                    "{screen:?} at {width}: missing {part:?} in:\n{text}"
                );
            }
        }
    }
}

#[test]
fn a_screen_jarvis_cannot_read_says_why() {
    let page = Page::read(Screen::Memory, r#"{"ok":false,"reason":"[Memory] Not initialized."}"#).unwrap();
    let text = words(&page, 700.0, "", None);
    assert!(
        text.contains("Unavailable") && text.contains("[Memory] Not initialized."),
        "{text}"
    );
}

#[test]
fn nothing_known_is_said_and_not_invented() {
    let empty = |screen| Page::read(screen, r#"{"ok":true,"data":{}}"#).unwrap();
    for (screen, part) in [
        (Screen::Overview, "Unknown: JARVIS has not checked yet"),
        (Screen::Tasks, "No task since this window first connected."),
        (Screen::Health, "Not measured yet."),
        (Screen::Health, "The self-aware layer is not running."),
        (Screen::Pc, "or its eyes are closed."),
        (Screen::Models, "Unknown: no price is set"),
        (Screen::Memory, "JARVIS has saved no facts yet."),
        (Screen::Goals, "No background goals"),
    ] {
        let text = words(&empty(screen), 900.0, "", None);
        assert!(text.contains(part), "{screen:?}: missing {part:?} in:\n{text}");
    }
}

#[test]
fn search_narrows_the_list() {
    let text = words(&page(Screen::Memory), 700.0, "RED", None);
    assert!(
        text.contains("User loves red") && !text.contains("vegetarian"),
        "{text}"
    );
    assert!(words(&page(Screen::Tools), 700.0, "zzz", None).contains("No tool matches."));
}

#[test]
fn a_waiting_request_shows_everything_and_the_right_way_to_answer() {
    let mut a = Approval {
        action: "Delete file".into(),
        target: "report.docx".into(),
        why: "You asked".into(),
        effect: "It goes to the trash".into(),
        risk: 3,
        reversible: "partial".into(),
        agent: Some("Desktop Agent".into()),
        ..Approval::default()
    };
    let show = |a: &Approval| words(&page(Screen::Approvals), 760.0, "", Some(a));
    let text = show(&a);
    for part in [
        "report.docx",
        "You asked",
        "It goes to the trash",
        "Partly",
        "Desktop Agent",
        "High risk",
        "type approve or deny",
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
    a.needs_code = true;
    assert!(show(&a).contains("type the code"));
    (a.needs_code, a.risk) = (false, 1);
    assert!(show(&a).contains("by voice"));
}

#[test]
fn times_and_words_are_plain() {
    assert_eq!(parts::ago(1000, 2000), "just now");
    assert_eq!(parts::ago(0, 60_000), "60 s ago");
    assert_eq!(parts::ago(0, 600_000), "10 min ago");
    assert_eq!(parts::ago(0, 3 * 86_400_000), "3 days ago");
    assert_eq!(parts::ago(5000, 0), "just now", "a clock that is a little ahead");
    assert_eq!(parts::lasts(3725), "1 h 2 min");
    assert_eq!(parts::plain("AWAITING_APPROVAL"), "Awaiting approval");
    assert_eq!(parts::plain(""), "Unknown");
    assert_eq!(Tone::of("FAILED"), Tone::Bad);
    assert_eq!(Tone::of("something new"), Tone::Off);
}

#[test]
fn a_finished_goal_has_no_buttons_and_cancelling_asks_first() {
    let goal = |status: &str| {
        let data =
            serde_json::json!({ "ok": true, "data": { "goals": [{ "id": "g", "title": "T", "status": status }] } });
        words(&Page::read(Screen::Goals, &data.to_string()).unwrap(), 700.0, "", None)
    };
    assert!(goal("executing").contains("Pause") && goal("executing").contains("Cancel this goal"));
    assert!(goal("paused").contains("Resume") && !goal("paused").contains("Pause\n"));
    assert!(!goal("completed").contains("Cancel this goal"));
}

#[test]
fn the_switch_for_speaking_first_sends_only_fixed_words() {
    use jarvis_interface::screens::Act;
    assert_eq!(
        Act::SpeakFirst("off").body(),
        serde_json::json!({ "action": "speak_first", "to": "off" })
    );
    assert_eq!(
        Act::Verdict("unwanted", "fw_1".into()).body(),
        serde_json::json!({ "action": "speak_first", "to": "unwanted", "id": "fw_1" })
    );
}

#[test]
fn what_jarvis_should_improve_and_whether_a_repair_helped() {
    use jarvis_interface::screens::Act;
    let text = words(&page(Screen::Health), 900.0, "", None);
    for part in [
        "Happens often, 9 times, in browser",
        "Write it down",
        "The repair helped",
        "9 times in the 14 days before, 0 since",
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
    assert_eq!(
        text.matches("Write it down\n").count(),
        1,
        "a repair that helped needs no buttons"
    );
    assert_eq!(
        Act::Improve("not_now", "iss-1".into()).body(),
        serde_json::json!({ "action": "improve", "to": "not_now", "id": "iss-1" })
    );
}

#[test]
fn the_approvals_screen_offers_no_way_to_approve() {
    let a = Approval {
        action: "Delete file".into(),
        risk: 1,
        ..Approval::default()
    };
    let text = words(&page(Screen::Approvals), 760.0, "", Some(&a));
    for button in ["Approve\n", "Yes\n", "Allow\n"] {
        assert!(!text.contains(button), "found {button:?} in:\n{text}");
    }
}
