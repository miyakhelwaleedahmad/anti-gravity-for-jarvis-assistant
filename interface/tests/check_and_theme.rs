use std::time::Duration;

use jarvis_interface::orb::Quality;
use jarvis_interface::pc_check::{Check, Graphics, OrbLook, Report, Step};
use jarvis_interface::theme;

/// Draws one picture every `gap_ms(step)` until the check ends; a tenth of the time is processor time.
fn run(gap_ms: impl Fn(Step) -> u64) -> Check {
    let mut now = Duration::from_secs(5);
    let mut check = Check::start(now);
    while let Some(step) = check.step() {
        now += Duration::from_millis(gap_ms(step));
        check.picture_drawn(now, now / 10, 4);
        assert!(now < Duration::from_secs(60), "the check never ends");
    }
    check
}

#[test]
fn a_fast_pc_gets_high_quality() {
    let c = run(|_| 10);
    assert_eq!(c.best_quality(), Quality::High);
    assert!((c.speeds[0].unwrap().fps - 100.0).abs() < 1.0);
    // 10% of one processor out of four.
    assert!((c.cpu_percent.unwrap() - 2.5).abs() < 0.2, "{:?}", c.cpu_percent);
}

#[test]
fn a_slow_pc_gets_the_quality_it_can_draw() {
    let c = run(|s| match s {
        Step::Speed(Quality::Low) => 15,
        Step::Speed(Quality::Normal) => 28,
        _ => 90,
    });
    assert_eq!(c.best_quality(), Quality::Normal);
    assert_eq!(run(|_| 200).best_quality(), Quality::Low);
}

#[test]
fn nothing_measured_is_said_so() {
    let text = Report::default().text();
    assert!(text.contains("Graphics card: Unknown"));
    assert!(text.contains("High quality: Not measured"));
    assert!(text.contains("Memory: Not measured"));
    assert!(text.contains("Small orb: Not answered"));
}

#[test]
fn the_report_shows_what_was_measured() {
    let c = run(|_| 20);
    let text = Report {
        graphics: Graphics {
            card: "Test card".into(),
            maker: "Maker".into(),
            opengl: "3.3".into(),
        },
        screen: Some((1920.0, 1080.0)),
        scale: 1.0,
        memory_mb: Some(61.25),
        speeds: c.speeds,
        cpu_percent: c.cpu_percent,
        orb: Some(OrbLook::Box),
    }
    .text();
    for part in [
        "Test card",
        "3.3",
        "1920 x 1080",
        "50 pictures a second",
        "61.2 MB",
        "A box is visible",
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
}

#[test]
fn all_text_is_easy_to_read() {
    for (name, c) in [
        ("text", theme::TEXT),
        ("dim", theme::TEXT_DIM),
        ("cyan", theme::CYAN),
        ("amber", theme::AMBER),
        ("red", theme::RED),
        ("offline", theme::OFFLINE),
        ("green", theme::GREEN),
    ] {
        for back in [theme::BACKGROUND, theme::PANEL, theme::CONTROL] {
            assert!(
                theme::contrast(c, back) >= 4.5,
                "{name} on {back:?}: {}",
                theme::contrast(c, back)
            );
        }
    }
}
