//! Draws the first page with invented data, for looking at the design:
//! `film_page <state number> [plain]`. With `plain` JARVIS has told nothing yet.
//! `film_page show <name>` draws another screen with the data of the tests.
use eframe::egui;
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::film;
use jarvis_interface::orb::Quality;
use jarvis_interface::parts;
use jarvis_interface::screens;
use jarvis_interface::theme;
use jarvis_interface::views::{
    Meters, Now, NowFact, OpenGoal, Overview, Page, Proven, Ram, Screen, Step, System, Task,
};

fn page() -> Overview {
    let now = parts::now();
    let seen = |what: &str, value: &str, minutes: u64| NowFact {
        what: what.into(),
        value: value.into(),
        since: Some(now - minutes * 60_000),
        ..NowFact::default()
    };
    let goal = |title: &str, minutes: Option<u64>| OpenGoal {
        title: title.into(),
        due: minutes.map(|m| now + m * 60_000),
        ..OpenGoal::default()
    };
    let step = |status: &str| Step {
        status: status.into(),
        ..Step::default()
    };
    let mut p = Overview {
        meters: Meters {
            cpu: Some(4.0),
            pc: Some(Ram {
                free_mb: 4100.0,
                total_mb: 12288.0,
            }),
            tools: Some(Proven {
                total: 88,
                worked: 41,
                failing: 0,
            }),
            zone_minutes: Some(300),
        },
        now: Some(Now {
            facts: vec![seen("You", "At the PC", 25), seen("In front", "chrome", 12)],
            goals: vec![
                goal("Send the report", Some(39)),
                goal("Camera laptops", Some(300)),
                goal("Learn Rust", None),
            ],
        }),
        uptime_seconds: 5400,
        task: Some(Task {
            goal: "Find the newest news about Rust and write a short summary".into(),
            status: "completed".into(),
            steps: vec![step("done"), step("done"), step("done")],
            ..Task::default()
        }),
        system: Some(System {
            status: "online".into(),
            at: now,
        }),
        ..Overview::default()
    };
    p.permission.level = 1;
    p.goals = Some(Default::default());
    p.model.status = "online".into();
    p.model.name = "gemini-3.5-flash".into();
    p
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let state = args
        .get(1)
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| CoreState::ALL.get(n).copied());
    let plain = args.iter().any(|a| a == "plain");
    let (mut core, page) = (Core::new(state.unwrap_or(CoreState::Ready)), page());
    let size = [1240.0 - 216.0, 780.0 - 66.0];
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("film page")
            .with_inner_size(size)
            .with_decorations(false),
        ..Default::default()
    };
    let mut ready = false;
    let mut filter = String::new();
    let other = args
        .iter()
        .position(|a| a == "show")
        .and_then(|i| args.get(i + 1))
        .map(|name| {
            let all: serde_json::Value = serde_json::from_str(include_str!("../tests/views.json")).expect("views");
            let screen = Screen::ALL
                .into_iter()
                .find(|s| s.view() == Some(name))
                .expect("a screen");
            let answer = serde_json::json!({ "ok": true, "data": all[name.as_str()] }).to_string();
            Page::read(screen, &answer).expect("its data")
        });
    eframe::run_ui_native("film-page", options, move |ui, _| {
        if !ready {
            theme::apply(ui.ctx());
            ready = true;
            ui.ctx().request_repaint();
            return;
        }
        core.advance(1.0 / 30.0, true);
        film::background(ui.painter(), ui.max_rect());
        let inner = ui.max_rect().shrink(16.0);
        if let Some(page) = &other {
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                screens::show(ui, page, &mut filter, None);
            });
            return;
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            let under = film::overview(ui, (!plain).then_some(&page), core.scene(), core.state(), Quality::High);
            ui.scope_builder(egui::UiBuilder::new().max_rect(under), |ui| {
                ui.vertical_centered(|ui| {
                    let words = egui::RichText::new(core.state().words()).size(22.0);
                    ui.label(words.color(theme::state_colour(core.state())));
                });
            });
        });
        ui.ctx().request_repaint();
    })
}
