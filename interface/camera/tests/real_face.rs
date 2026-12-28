//! The real face models on two real portraits, both in the public domain:
//! `astronaut.jpg` (Eileen Collins, NASA) and `hopper.jpg` (Grace Hopper, US Navy).
//! The numbers to compare with come from the makers' own way to use the models, `OpenCV`.

use jarvis_camera::face::{Face, Faces, Look};
use jarvis_camera::picture::Picture;

fn load(bytes: &[u8]) -> Picture {
    let photo = image::load_from_memory(bytes).unwrap().to_rgb8();
    Picture {
        width: photo.width() as usize,
        height: photo.height() as usize,
        bgr: photo.pixels().flat_map(|p| [p[2], p[1], p[0]]).collect(),
    }
}

fn astronaut() -> Picture {
    load(include_bytes!("astronaut.jpg"))
}

fn hopper() -> Picture {
    load(include_bytes!("hopper.jpg"))
}

/// The same picture with each point made anew from its place.
fn changed(
    p: &Picture,
    width: usize,
    height: usize,
    point: impl Fn(usize, usize) -> Option<(usize, usize)>,
) -> Picture {
    let mut bgr = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let from = point(x, y).filter(|(x, y)| *x < p.width && *y < p.height);
            bgr.extend(from.map_or([0; 3], |(x, y)| {
                let at = (y * p.width + x) * 3;
                [p.bgr[at], p.bgr[at + 1], p.bgr[at + 2]]
            }));
        }
    }
    Picture { width, height, bgr }
}

fn only(faces: &Faces, p: &Picture) -> (Face, Look) {
    let found = faces.find(p).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    let look = faces.look(p, &found[0]).unwrap().unwrap();
    (found[0].clone(), look)
}

#[test]
fn a_face_is_found_and_read_as_the_makers_do() {
    let faces = Faces::new().unwrap();
    // Box and points as OpenCV finds them, and the first numbers of the look.
    let expected = [
        (
            astronaut(),
            [142.9, 75.6, 254.5, 208.6],
            [
                (171.2, 126.2),
                (224.3, 130.2),
                (193.6, 154.0),
                (168.8, 172.5),
                (215.0, 177.1),
            ],
            [0.0452, -0.1753, 0.0835, 0.169, 0.0439, -0.0118, 0.1061, -0.0017],
        ),
        (
            hopper(),
            [182.9, 120.4, 354.0, 333.2],
            [
                (227.3, 193.4),
                (308.1, 195.4),
                (266.7, 240.2),
                (228.8, 268.4),
                (302.0, 270.2),
            ],
            [-0.0623, 0.0507, -0.0211, -0.0822, 0.1797, 0.1426, 0.0638, 0.0072],
        ),
    ];
    for (picture, place, points, numbers) in expected {
        let (face, look) = only(&faces, &picture);
        let near = |a: f32, b: f32| (a - b).abs() < face.width() * 0.05;
        let box_right = [face.left, face.top, face.right, face.bottom]
            .iter()
            .zip(place)
            .all(|(a, b)| near(*a, b));
        assert!(box_right, "{face:?}");
        assert!(
            face.points
                .iter()
                .zip(points)
                .all(|(a, b)| near(a.0, b.0) && near(a.1, b.1)),
            "{face:?}"
        );
        // This finder looks at a smaller picture, so the cut is not the same to the point.
        let off = look
            .0
            .iter()
            .zip(numbers)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(off < 0.05, "{off} {:?}", &look.0[..8]);
    }
}

#[test]
fn one_person_stays_alike_and_two_do_not() {
    let faces = Faces::new().unwrap();
    let (a, h) = (astronaut(), hopper());
    let (_, first) = only(&faces, &a);
    let (_, second) = only(&faces, &h);
    assert!(first.alike(&second) < 0.3, "{}", first.alike(&second));

    for (p, look, other) in [(&a, &first, &second), (&h, &second, &first)] {
        let mirrored = changed(p, p.width, p.height, |x, y| Some((p.width - 1 - x, y)));
        let far = changed(p, p.width, p.height, |x, y| Some((x * 5 / 2, y * 5 / 2)));
        let (sin, cos) = 0.3_f32.sin_cos();
        let (mx, my) = (p.width as f32 / 2.0, p.height as f32 / 2.0);
        let turned = changed(p, p.width, p.height, |x, y| {
            let (dx, dy) = (x as f32 - mx, y as f32 - my);
            let (sx, sy) = (mx + cos * dx - sin * dy, my + sin * dx + cos * dy);
            (sx >= 0.0 && sy >= 0.0).then_some((sx as usize, sy as usize))
        });
        let mut dim = p.clone();
        dim.bgr.iter_mut().for_each(|v| *v = (f32::from(*v) * 0.35) as u8);
        for (how, p) in [("mirrored", mirrored), ("far", far), ("turned", turned), ("dim", dim)] {
            let (_, now) = only(&faces, &p);
            let (same, not) = (look.alike(&now), other.alike(&now));
            println!("{how}: {same:.2} the same, {not:.2} the other");
            assert!(same > 0.6 && not < 0.3, "{how}: {same} {not}");
        }
    }
}

#[test]
fn two_people_in_one_picture_are_two_faces_and_a_dog_is_none() {
    let faces = Faces::new().unwrap();
    let (a, h) = (astronaut(), hopper());
    let mut both = changed(&a, 1000, 600, |x, y| Some((x, y)));
    let right = changed(&h, 1000, 600, |x, y| Some((x.wrapping_sub(488), y)));
    for (to, from) in both.bgr.iter_mut().zip(right.bgr) {
        *to = (*to).max(from);
    }
    let found = faces.find(&both).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].left > 488.0 && found[1].right < 488.0, "the larger one first");
    let (_, second) = only(&faces, &h);
    let looks: Vec<_> = found.iter().map(|f| faces.look(&both, f).unwrap().unwrap()).collect();
    assert!(looks[0].alike(&second) > 0.6 && looks[1].alike(&second) < 0.3);

    assert!(faces.find(&load(include_bytes!("dog.jpg"))).unwrap().is_empty());
}
