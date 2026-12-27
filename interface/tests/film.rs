//! The first page in the look of the film: what it says, and what it does not make up.

use eframe::egui::{self, Shape};
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::film::{dials, fits, overview, panels};
use jarvis_interface::orb::Quality;
use jarvis_interface::theme;
use jarvis_interface::views::{Now, OpenGoal, Overview, Page, Proven, Ram, Screen};

const HOUR: u64 = 3_600_000;

fn page() -> Box<Overview> {
    let all: serde_json::Value = serde_json::from_str(include_str!("views.json")).unwrap();
    let answer = serde_json::json!({ "ok": true, "data": all["overview"] }).to_string();
    match Page::read(Screen::Overview, &answer).unwrap() {
        Page::Overview(p) => p,
        other => panic!("{other:?}"),
    }
}

fn lines(p: &Overview, now: u64) -> Vec<(String, String)> {
    let sides = panels(p, now);
    let rows = sides.iter().flatten().flat_map(|(_, rows)| rows);
    rows.map(|r| (r.name.clone(), r.value.clone())).collect()
}

fn value(p: &Overview, now: u64, name: &str) -> String {
    let all = lines(p, now);
    all.iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name} in {all:?}"))
        .1
        .clone()
}

#[test]
fn what_jarvis_does_not_know_is_a_dash_and_not_a_number() {
    let p = Overview::default();
    assert!(dials(&p).iter().all(|d| d.part.is_none() && d.words == "–" && !d.worry));
    assert_eq!(value(&p, 0, "JARVIS"), "not checked yet");
    assert_eq!(value(&p, 0, "Goals"), "still loading");
    assert_eq!(value(&p, 0, "Latest task"), "none yet");
}

#[test]
fn the_instruments_show_the_measured_values() {
    let mut p = Overview::default();
    p.meters.cpu = Some(91.4);
    p.meters.pc = Some(Ram {
        free_mb: 3000.0,
        total_mb: 12000.0,
    });
    p.meters.tools = Some(Proven {
        total: 88,
        worked: 44,
        failing: 1,
    });
    let d = dials(&p);
    assert_eq!(
        d.iter().map(|d| d.words.as_str()).collect::<Vec<_>>(),
        ["91%", "75%", "44/88"]
    );
    assert_eq!(d.iter().map(|d| d.worry).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(d[2].part, Some(0.5));
    p.meters.pc = Some(Ram::default());
    assert_eq!(dials(&p)[1].part, None, "a total of nothing is not known");
}

#[test]
fn goals_say_how_long_is_left() {
    let now = 100 * HOUR;
    let goal = |title: &str, due: Option<u64>, waits: bool| OpenGoal {
        title: title.into(),
        due,
        waiting_for: waits.then(|| "approval".into()),
        ..OpenGoal::default()
    };
    let goals = vec![
        goal("late", Some(now - 1), false),
        goal("soon", Some(now + HOUR / 2), false),
        goal("waits", None, true),
        goal("open", None, false),
    ];
    let p = Overview {
        now: Some(Now { facts: vec![], goals }),
        ..Overview::default()
    };
    let said: Vec<_> = ["late", "soon", "waits", "open"].map(|g| value(&p, now, g)).into();
    assert_eq!(said, ["late", "30 min", "waits", "no date"]);
}

/// Every word that was drawn.
fn drawn(size: [f32; 2], page: Option<&Overview>, state: CoreState) -> (String, egui::Rect) {
    fn add(s: &Shape, out: &mut String) {
        match s {
            Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            Shape::Vec(v) => v.iter().for_each(|s| add(s, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let core = Core::new(state);
    let (mut words, mut under) = (String::new(), egui::Rect::NOTHING);
    for _ in 0..2 {
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into()));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect,
                ..Default::default()
            },
            |ui| {
                under = overview(ui, page, core.scene(), state, Quality::High);
            },
        );
        out.textures_delta.clear();
        words.clear();
        out.shapes.iter().for_each(|s| add(&s.shape, &mut words));
    }
    (words, under)
}

#[test]
fn it_fits_at_every_size_and_leaves_room_for_jarvis_words() {
    let p = page();
    assert!(
        dials(&p).iter().all(|d| d.part.is_some()),
        "JARVIS's own answer is read whole"
    );
    for size in [[870.0, 530.0], [1024.0, 714.0], [1700.0, 1000.0]] {
        assert!(fits(size.into()));
        for state in CoreState::ALL {
            let (words, under) = drawn(size, Some(&p), state);
            for part in [
                "NOW",
                "TASK",
                "GOALS",
                "STATE",
                "JARVIS CPU",
                "PC MEMORY",
                "TOOLS PROVEN",
            ] {
                assert!(words.contains(part), "{size:?} {part} in {words}");
            }
            assert!(under.height() >= 60.0 && under.bottom() < size[1], "{size:?} {under:?}");
        }
    }
    assert!(
        !fits(egui::vec2(652.0, 460.0)),
        "the smallest window keeps the plain page"
    );
}

#[test]
fn without_jarvis_only_the_globe_is_there() {
    let (words, _) = drawn([1024.0, 714.0], None, CoreState::Offline);
    assert_eq!(words, "");
}
