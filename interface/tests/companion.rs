use eframe::egui::{self, Pos2, Shape, vec2};
use jarvis_interface::companion::{Given, ORB_SIZE, PANEL_SIZE, first_place, panel, panel_place, start_place};
use jarvis_interface::desk::Sent;
use jarvis_interface::energy::CoreState;
use jarvis_interface::live::Shown;
use jarvis_interface::views::Message;

const SCREEN: egui::Vec2 = vec2(1920.0, 1080.0);

#[test]
fn the_orb_starts_where_it_was_left_if_that_can_be_seen() {
    assert_eq!(start_place(Some([300.0, 200.0]), SCREEN), Pos2::new(300.0, 200.0));
    let corner = first_place(SCREEN);
    for lost in [
        [-500.0, 100.0],
        [2500.0, 100.0],
        [100.0, 1079.0],
        [f32::NAN, 5.0],
        [1900.0, 10.0],
    ] {
        assert_eq!(start_place(Some(lost), SCREEN), corner, "{lost:?}");
    }
    assert_eq!(start_place(None, SCREEN), corner);
    for size in [SCREEN, vec2(1280.0, 720.0), vec2(80.0, 60.0)] {
        let p = first_place(size);
        assert!(p.x >= 0.0 && p.y >= 0.0);
        assert!(size.x < 200.0 || (p.x + ORB_SIZE < size.x && p.y + ORB_SIZE < size.y - 40.0));
    }
}

#[test]
fn the_panel_is_always_on_the_screen_and_beside_the_orb() {
    for x in [0.0, 5.0, 200.0, 960.0, 1824.0] {
        for y in [0.0, 300.0, 984.0] {
            let p = panel_place(Pos2::new(x, y), SCREEN);
            assert!(p.x >= 0.0 && p.y >= 0.0, "{p:?}");
            assert!(
                p.x + PANEL_SIZE.x <= SCREEN.x && p.y + PANEL_SIZE.y <= SCREEN.y,
                "{p:?}"
            );
            assert!(
                p.x + PANEL_SIZE.x <= x || p.x >= x + ORB_SIZE,
                "it covers the orb at {x},{y}: {p:?}"
            );
        }
    }
}

fn words(given: &Given) -> String {
    fn add(s: &Shape, out: &mut String) {
        match s {
            Shape::Text(t) => *out += &format!("{}\n", t.galley.text()),
            Shape::Vec(v) => v.iter().for_each(|s| add(s, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let mut text = String::new();
    let mut draft = String::new();
    for _ in 0..3 {
        let screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, PANEL_SIZE));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect,
                ..Default::default()
            },
            |ui| {
                assert!(panel(ui, given, &mut draft).is_empty(), "nothing was clicked");
            },
        );
        output.textures_delta.clear();
        text.clear();
        output.shapes.iter().for_each(|s| add(&s.shape, &mut text));
    }
    text
}

#[test]
fn the_panel_shows_the_state_the_talk_and_the_ways_on() {
    let given = Given {
        shown: Shown {
            state: CoreState::Thinking,
            detail: None,
            short: false,
        },
        connected: true,
        messages: vec![Message {
            from: "assistant".into(),
            text: "Notepad is open, sir.".into(),
            ..Message::default()
        }],
        ..Given::offline()
    };
    let text = words(&given);
    for part in [
        "Thinking",
        "Notepad is open, sir.",
        "Stop",
        "Send",
        "Open the window",
        "Hide the orb",
        "Close",
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
    assert!(!text.contains("See the request"));
}

#[test]
fn a_waiting_request_can_be_seen_from_the_panel_but_not_approved() {
    let detail = Some("Delete file: report.docx".into());
    let shown = Shown {
        state: CoreState::NeedsApproval,
        detail,
        short: false,
    };
    let text = words(&Given {
        shown,
        connected: true,
        approval: true,
        ..Given::offline()
    });
    assert!(text.contains("Needs your approval") && text.contains("report.docx") && text.contains("See the request"));
    for button in ["Approve\n", "Yes\n", "Allow\n"] {
        assert!(!text.contains(button), "found {button:?}");
    }
}

#[test]
fn without_jarvis_nothing_can_be_sent_and_it_says_so() {
    let text = words(&Given {
        sent: Some(Sent::Refused("No answer from JARVIS.".into())),
        ..Given::offline()
    });
    assert!(text.contains("Offline") && text.contains("No answer from JARVIS."));
    assert!(words(&Given::offline()).contains("Not connected, so nothing can be sent."));
}
