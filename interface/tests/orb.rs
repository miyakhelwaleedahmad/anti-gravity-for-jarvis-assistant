use jarvis_interface::orb::{Design, PERIOD, Quality, build};

const DESIGNS: [Design; 2] = [Design::Fusion, Design::Companion];
const QUALITIES: [Quality; 3] = [Quality::Low, Quality::Normal, Quality::High];

#[test]
fn every_point_is_a_real_number_inside_the_orb() {
    for d in DESIGNS {
        for q in QUALITIES {
            for t in [0.0, 1.7, 5.0, 11.99, 1.0e6] {
                let l = build(d, q, t);
                assert!(!l.vertices.is_empty());
                for v in &l.vertices {
                    assert!(
                        v.light.iter().all(|c| c.is_finite() && *c >= 0.0),
                        "{d:?} {q:?} {t}: {v:?}"
                    );
                    assert!(
                        v.pos[0].hypot(v.pos[1]) <= 1.0,
                        "{d:?} {q:?} {t}: outside the orb {v:?}"
                    );
                }
                let n = l.vertices.len() as u32;
                assert_eq!(l.indices.len() % 3, 0);
                assert!(l.indices.iter().all(|i| *i < n));
            }
        }
    }
}

#[test]
fn the_movement_has_no_jump_at_the_end() {
    for d in DESIGNS {
        let (end, start) = (
            build(d, Quality::Low, PERIOD - 0.001),
            build(d, Quality::Low, 0.0),
        );
        assert_eq!(end.vertices.len(), start.vertices.len());
        for (a, b) in end.vertices.iter().zip(&start.vertices) {
            assert!(
                (a.pos[0] - b.pos[0]).abs() < 0.02 && (a.pos[1] - b.pos[1]).abs() < 0.02,
                "{d:?}: {a:?} {b:?}"
            );
        }
    }
}

#[test]
fn it_really_moves() {
    assert_ne!(
        build(Design::Fusion, Quality::Low, 0.0),
        build(Design::Fusion, Quality::Low, 1.0)
    );
}

#[test]
fn lower_quality_is_less_work() {
    for d in DESIGNS {
        let n = QUALITIES.map(|q| build(d, q, 0.0).vertices.len());
        assert!(n[0] * 2 < n[1] && n[1] < n[2], "{n:?}");
        assert!(n[2] < 80_000, "{n:?}");
    }
}

#[test]
fn light_is_added_and_never_covers_the_desktop() {
    let mesh =
        build(Design::Companion, Quality::Low, 0.0).to_mesh(eframe::egui::pos2(48.0, 48.0), 48.0);
    assert!(mesh.vertices.iter().all(|v| v.color.a() == 0));
    assert!(
        mesh.vertices.iter().any(|v| v.color.b() > 120),
        "the orb must be visible"
    );
}
