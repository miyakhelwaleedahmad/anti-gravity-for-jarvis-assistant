//! The real model on a real picture: `dog.jpg` from the YOLOX project
//! (Apache License 2.0), a dog in front of a bicycle, with a car behind them.

use jarvis_camera::picture::Picture;
use jarvis_camera::things::Finder;

#[test]
fn the_dog_and_the_bicycle_are_found_in_their_places() {
    let photo = image::load_from_memory(include_bytes!("dog.jpg")).unwrap().to_rgb8();
    let (width, height) = (photo.width() as usize, photo.height() as usize);
    let bgr = photo.pixels().flat_map(|p| [p[2], p[1], p[0]]).collect();
    let found = Finder::new().unwrap().find(&Picture { width, height, bgr }).unwrap();
    let get = |name| {
        found
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("no {name} in {found:?}"))
    };
    let (dog, bicycle) = (get("dog"), get("bicycle"));
    // Measured in the picture by hand, in parts of its size.
    let near = |a: f32, b: f32| (a - b).abs() < 0.06;
    assert!(
        near(dog.left, 0.17) && near(dog.right, 0.41) && near(dog.top, 0.39) && near(dog.bottom, 0.94),
        "{dog:?}"
    );
    assert!(bicycle.left < dog.left + 0.06 && bicycle.right > 0.68, "{bicycle:?}");
    assert!(!found.iter().any(|t| t.name == "person"), "{found:?}");
}
