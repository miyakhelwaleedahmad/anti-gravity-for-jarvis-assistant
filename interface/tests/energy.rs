use std::collections::HashSet;
use std::time::Duration;

use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::orb::Quality;
use jarvis_interface::smooth::Governor;

const PICTURE: f32 = 1.0 / 30.0;

#[test]
fn every_state_has_its_own_words() {
    let words: HashSet<_> = CoreState::ALL.iter().map(|s| s.words()).collect();
    assert_eq!(words.len(), CoreState::ALL.len());
}

#[test]
fn a_new_state_takes_over_smoothly_and_completely() {
    for from in CoreState::ALL {
        for to in CoreState::ALL {
            let mut core = Core::new(from);
            core.set(to);
            assert_eq!(core.state(), to);
            let mut before = core.scene().look;
            for _ in 0..60 {
                core.advance(PICTURE, true);
                let now = core.scene().look;
                assert!((now.ring - before.ring).abs() < 0.35, "{from:?} to {to:?} jumps");
                assert!((now.tinted - before.tinted).abs() < 0.35, "{from:?} to {to:?} jumps");
                before = now;
            }
            assert_eq!(core.scene().look, to.look(), "{from:?} to {to:?}");
        }
    }
}

#[test]
fn changing_in_the_middle_of_a_change_still_ends_right() {
    let mut core = Core::new(CoreState::Ready);
    for state in [
        CoreState::Error,
        CoreState::NeedsApproval,
        CoreState::Speaking,
        CoreState::Offline,
    ] {
        core.set(state);
        core.advance(PICTURE, true);
    }
    for _ in 0..60 {
        core.advance(PICTURE, true);
    }
    assert_eq!(core.scene().look, CoreState::Offline.look());
}

#[test]
fn offline_stands_still_and_needs_no_drawing() {
    let mut core = Core::new(CoreState::Offline);
    let before = core.scene().flow;
    core.advance(PICTURE, true);
    assert_eq!(core.scene().flow, before);
    assert!(!core.is_moving(true));
    core.set(CoreState::Ready);
    assert!(core.is_moving(true), "the change itself must be drawn");
}

#[test]
fn without_movement_only_the_change_is_drawn() {
    let mut core = Core::new(CoreState::Ready);
    core.set(CoreState::Speaking);
    assert!(core.is_moving(false));
    for _ in 0..60 {
        core.advance(PICTURE, false);
    }
    assert_eq!((core.scene().flow, core.scene().beat), (0.0, 0.0));
    assert!(!core.is_moving(false));
}

#[test]
fn a_long_pause_or_a_broken_clock_makes_no_jump() {
    let mut core = Core::new(CoreState::Ready);
    core.advance(3600.0, true);
    assert!(core.scene().flow < 0.1);
    let before = core.scene().flow;
    for bad in [f32::NAN, f32::INFINITY, -5.0] {
        core.advance(bad, true);
    }
    assert_eq!(core.scene().flow, before);
}

/// Feeds `n` pictures; returns the quality at the end.
fn drawn(n: u32, gap_ms: u64, start: Quality) -> Quality {
    let mut g = Governor::default();
    let mut q = start;
    for _ in 0..n {
        q = g
            .picture(Duration::from_millis(gap_ms), Duration::from_millis(33), q)
            .unwrap_or(q);
    }
    q
}

#[test]
fn quality_goes_down_only_when_the_pc_is_really_too_slow() {
    assert_eq!(drawn(600, 34, Quality::High), Quality::High);
    assert_eq!(drawn(600, 45, Quality::High), Quality::High, "a little late is fine");
    assert_eq!(drawn(59, 90, Quality::High), Quality::High, "a short hitch is fine");
    assert_eq!(drawn(60, 90, Quality::High), Quality::Normal);
    assert_eq!(drawn(600, 90, Quality::High), Quality::Low);
}

#[test]
fn a_sleeping_pc_is_not_a_slow_pc() {
    let mut g = Governor::default();
    for i in 0..600 {
        let gap = if i % 50 == 0 { 60_000 } else { 34 };
        assert_eq!(
            g.picture(Duration::from_millis(gap), Duration::from_millis(33), Quality::High),
            None
        );
    }
}
