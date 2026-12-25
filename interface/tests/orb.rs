use std::f32::consts::TAU;

use jarvis_interface::energy::{Core, CoreState, Scene};
use jarvis_interface::orb::{Design, Quality, build};

const DESIGNS: [Design; 2] = [Design::Fusion, Design::Companion];
const QUALITIES: [Quality; 3] = [Quality::Low, Quality::Normal, Quality::High];

fn scene(state: CoreState, flow: f32, beat: f32) -> Scene {
    Scene {
        flow,
        beat,
        ..*Core::new(state).scene()
    }
}

#[test]
fn every_point_is_a_real_number_inside_the_orb() {
    for d in DESIGNS {
        for q in QUALITIES {
            for state in CoreState::ALL {
                for t in [0.0, 1.7, 3.1, 6.2] {
                    let l = build(d, q, &scene(state, t, t));
                    assert!(!l.vertices.is_empty());
                    for v in &l.vertices {
                        assert!(
                            v.light.iter().all(|c| c.is_finite() && *c >= 0.0),
                            "{d:?} {q:?} {state:?} {t}: {v:?}"
                        );
                        assert!(
                            v.pos[0].hypot(v.pos[1]) <= 1.0,
                            "{d:?} {q:?} {state:?} {t}: outside the orb {v:?}"
                        );
                    }
                    let n = l.vertices.len() as u32;
                    assert_eq!(l.indices.len() % 3, 0);
                    assert!(l.indices.iter().all(|i| *i < n));
                }
            }
        }
    }
}

#[test]
fn the_movement_has_no_jump_at_the_end() {
    for d in DESIGNS {
        for state in [
            CoreState::Ready,
            CoreState::Speaking,
            CoreState::Understanding,
            CoreState::Working,
        ] {
            let end = build(d, Quality::Low, &scene(state, TAU - 0.0005, TAU - 0.0005));
            let start = build(d, Quality::Low, &scene(state, 0.0, 0.0));
            assert_eq!(end.vertices.len(), start.vertices.len());
            for (a, b) in end.vertices.iter().zip(&start.vertices) {
                // The three waves take each other's place; a wave starts and ends dark.
                let seen = a.light.iter().chain(&b.light).any(|c| *c > 0.05);
                assert!(
                    !seen || ((a.pos[0] - b.pos[0]).abs() < 0.02 && (a.pos[1] - b.pos[1]).abs() < 0.02),
                    "{d:?} {state:?}: {a:?} {b:?}"
                );
            }
        }
    }
}

#[test]
fn it_really_moves() {
    assert_ne!(
        build(Design::Fusion, Quality::Low, &scene(CoreState::Ready, 0.0, 0.0)),
        build(Design::Fusion, Quality::Low, &scene(CoreState::Ready, 0.5, 0.0))
    );
}

#[test]
fn lower_quality_is_less_work() {
    for d in DESIGNS {
        let n = QUALITIES.map(|q| build(d, q, &scene(CoreState::Working, 0.0, 0.0)).vertices.len());
        assert!(n[0] * 2 < n[1] && n[1] < n[2], "{n:?}");
        assert!(n[2] < 80_000, "{n:?}");
    }
}

#[test]
fn light_is_added_and_never_covers_the_desktop() {
    let mesh = build(Design::Companion, Quality::Low, &scene(CoreState::Ready, 0.0, 0.0))
        .to_mesh(eframe::egui::pos2(48.0, 48.0), 48.0);
    assert!(mesh.vertices.iter().all(|v| v.color.a() == 0));
    assert!(
        mesh.vertices.iter().any(|v| v.color.b() > 120),
        "the orb must be visible"
    );
}

/// The light of the whole picture, per colour.
fn total(state: CoreState) -> [f32; 3] {
    build(Design::Companion, Quality::Normal, &scene(state, 1.0, 1.0))
        .vertices
        .iter()
        .fold([0.0; 3], |t, v| std::array::from_fn(|i| t[i] + v.light[i]))
}

#[test]
fn the_colours_say_what_they_should() {
    let [r, g, b] = total(CoreState::Error);
    assert!(r > 2.0 * g && r > 2.0 * b, "error is red: {r} {g} {b}");
    let [r, g, b] = total(CoreState::NeedsApproval);
    assert!(r > 1.3 * g && g > 1.3 * b, "approval is amber: {r} {g} {b}");
    let [r, g, b] = total(CoreState::Offline);
    assert!(
        (r - g).abs() < 0.01 * r && (g - b).abs() < 0.01 * r,
        "offline is grey: {r} {g} {b}"
    );
    let [r, _, b] = total(CoreState::Ready);
    assert!(b > r, "ready is blue");
}

#[test]
fn every_state_looks_different_even_in_grey() {
    let grey = |state| -> Vec<(i32, i32, i32)> {
        build(Design::Companion, Quality::Low, &scene(state, 1.0, 1.0))
            .vertices
            .iter()
            .map(|v| {
                let bright = v.light.iter().sum::<f32>();
                (
                    (v.pos[0] * 100.0) as i32,
                    (v.pos[1] * 100.0) as i32,
                    (bright * 20.0) as i32,
                )
            })
            .collect()
    };
    for (i, a) in CoreState::ALL.iter().enumerate() {
        for b in &CoreState::ALL[i + 1..] {
            assert_ne!(grey(*a), grey(*b), "{a:?} and {b:?}");
        }
    }
}

#[test]
fn full_circles_close_without_a_gap() {
    // Listening draws one full marker circle, last: 97 steps of three points.
    let l = build(Design::Fusion, Quality::Low, &scene(CoreState::Listening, 0.0, 0.0));
    let circle = &l.vertices[l.vertices.len() - 97 * 3..];
    for i in 0..3 {
        let (a, b) = (circle[i].pos, circle[96 * 3 + i].pos);
        assert!((a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4, "{a:?} {b:?}");
    }
}
