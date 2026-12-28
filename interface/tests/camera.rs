//! The camera screen, with the camera program's own sender (`jarvis_camera::live`) at the other end.

use std::io::{self, Read};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use eframe::egui::{self, Shape, pos2};
use jarvis_camera::capture::NoPicture;
use jarvis_camera::live;
use jarvis_camera::picture::Picture;
use jarvis_camera::things::Thing as Found;
use jarvis_interface::app::JarvisApp;
use jarvis_interface::camera::{Around, Camera, Mark, Thing, glide, side};
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::live::Live;
use jarvis_interface::pc_check::Graphics;
use jarvis_interface::views::Screen;

fn thing(name: &str, left: f32, sure: f32) -> Thing {
    Thing {
        name: name.into(),
        sure,
        left,
        top: 0.3,
        right: left + 0.2,
        bottom: 0.7,
    }
}

/// A camera that never ends until its picture channel is closed.
fn sender(found: Vec<Found>, pictures: usize) -> impl Read + Send + 'static {
    let (reader, writer) = io::pipe().unwrap();
    std::thread::spawn(move || {
        let mut left = pictures;
        let next = || {
            left -= 1;
            std::thread::sleep(Duration::from_millis(15));
            if left == 0 {
                return Err(NoPicture::InUse);
            }
            Ok(Picture {
                width: 64,
                height: 48,
                bgr: vec![90; 64 * 48 * 3],
            })
        };
        let see = move |_: &Picture| Ok(found.clone());
        live::send(&Mutex::new(writer), &AtomicBool::new(false), live::LONGEST, next, see);
    });
    reader
}

fn found(name: &'static str, left: f32) -> Found {
    Found {
        name,
        sure: 0.8,
        left,
        top: 0.3,
        right: left + 0.2,
        bottom: 0.7,
    }
}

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

/// One picture of the screen: every word on it.
fn draw(ctx: &egui::Context, camera: &mut Camera, connected: bool, allowed: bool, events: Vec<egui::Event>) -> String {
    let core = Core::new(CoreState::Ready);
    let around = Around {
        connected,
        allowed,
        folder: None,
        movement: true,
        scene: core.scene(),
        state: CoreState::Ready,
    };
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| camera.show(ui, &around));
    output.textures_delta.clear();
    let mut text = String::new();
    output.shapes.iter().for_each(|s| add(&s.shape, &mut text));
    text
}

/// Draws until the words are there.
fn until(ctx: &egui::Context, camera: &mut Camera, words: &str) -> String {
    let since = Instant::now();
    loop {
        let text = draw(ctx, camera, true, true, Vec::new());
        if text.contains(words) {
            return text;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "never {words:?} in:\n{text}");
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    jarvis_interface::theme::apply(&ctx);
    ctx
}

#[test]
fn what_the_camera_program_sends_is_shown_until_it_ends() {
    let (ctx, mut camera) = (context(), Camera::default());
    draw(&ctx, &mut camera, true, true, Vec::new());
    camera.show_from(sender(vec![found("cup", 0.1), found("person", 0.6)], 70), || {});
    let text = until(&ctx, &mut camera, "CUP");
    assert!(
        camera.is_on() && text.contains("CAMERA ON") && text.contains("80%"),
        "{text}"
    );
    camera.choose("cup");
    let text = until(&ctx, &mut camera, "on the left");
    assert!(text.contains("CUP  80%"), "{text}");
    let text = until(&ctx, &mut camera, "The camera is off");
    let why = text.contains("Another program is using the camera");
    assert!(why && !camera.is_on() && !text.contains("CUP"), "{text}");
}

#[test]
fn the_owner_is_called_you_without_a_number_that_means_something_else() {
    let (ctx, mut camera) = (context(), Camera::default());
    draw(&ctx, &mut camera, true, true, Vec::new());
    camera.show_from(sender(vec![found("you", 0.1)], 10_000), || {});
    // The mark, and a moment later the list.
    let text = until(&ctx, &mut camera, "you\n");
    assert!(text.contains("YOU") && !text.contains('%'), "{text}");
    camera.choose("you");
    let text = until(&ctx, &mut camera, "on the left");
    assert!(text.contains("YOU  your face") && !text.contains('%'), "{text}");
}

#[test]
fn it_goes_off_when_jarvis_says_so_and_not_for_a_lost_connection() {
    let (ctx, mut camera) = (context(), Camera::default());
    draw(&ctx, &mut camera, true, true, Vec::new());
    camera.show_from(sender(Vec::new(), 10_000), || {});
    until(&ctx, &mut camera, "nothing I can name");
    draw(&ctx, &mut camera, false, false, Vec::new());
    assert!(camera.is_on());
    let text = draw(&ctx, &mut camera, true, false, Vec::new());
    assert!(!camera.is_on() && text.contains("switched off in JARVIS"), "{text}");
}

#[test]
fn anything_else_than_the_camera_program_turns_it_off_with_a_reason() {
    let wrong: [&[u8]; 5] = [
        b"jarvis-camera check    turns the camera on",
        &[1, 255, 255, 255, 255, 0],
        &[1, 5, 0, 0, 0, 2, 0, 1, 0, 9],
        b"\x02\x02\0\0\0{}",
        b"\x02\x49\0\0\0[{\"name\":\"x\",\"sure\":0.5,\"left\":0.9,\"top\":0,\"right\":0.1,\"bottom\":1,\"a\":10}]",
    ];
    for bytes in wrong {
        let (ctx, mut camera) = (context(), Camera::default());
        draw(&ctx, &mut camera, true, true, Vec::new());
        camera.show_from(bytes, || {});
        // The reason may come one picture before the screen with the camera off.
        let text = until(&ctx, &mut camera, "The camera is off");
        assert!(text.contains("did not answer as expected") && !camera.is_on(), "{text}");
    }
    let (ctx, mut camera) = (context(), Camera::default());
    draw(&ctx, &mut camera, true, true, Vec::new());
    camera.show_from(&b"\x01\x10\0"[..], || {});
    until(&ctx, &mut camera, "The camera program ended. The camera is off.");
}

#[test]
fn it_never_starts_by_itself_and_says_why_it_cannot() {
    let ctx = context();
    for (connected, allowed, words) in [
        (false, false, "This needs JARVIS to be connected."),
        (true, false, "JARVIS_CAMERA=off"),
        (true, true, "Turn the camera on"),
    ] {
        let mut camera = Camera::default();
        draw(&ctx, &mut camera, connected, allowed, Vec::new());
        let text = draw(&ctx, &mut camera, connected, allowed, Vec::new());
        assert!(text.contains(words) && !camera.is_on(), "{text}");
    }
    // An older JARVIS says nothing about the camera: then it stays off.
    let old =
        r#"{"v":1,"boot":"b","rev":1,"state":"IDLE","speaking":false,"approval":null,"outcome":null,"alert":null}"#;
    assert!(!serde_json::from_str::<Live>(old).unwrap().camera);
}

#[test]
fn a_mark_glides_to_its_thing_and_fades_when_it_is_gone() {
    let mut marks: Vec<Mark> = Vec::new();
    glide(&mut marks, &[thing("cup", 0.1, 0.8)], 0.05);
    assert!(marks.len() == 1 && marks[0].light < 0.5);
    glide(&mut marks, &[thing("cup", 0.2, 0.9), thing("cup", 0.7, 0.7)], 0.05);
    assert_eq!(marks.len(), 2);
    assert!(marks[0].place.left() > 0.1 && marks[0].place.left() < 0.2, "{marks:?}");
    assert!((marks[0].thing.sure - 0.9).abs() < 1e-6);
    glide(&mut marks, &[thing("book", 0.2, 0.9)], 0.05);
    assert_eq!(marks.len(), 3, "another kind of thing is another mark");
    glide(&mut marks, &[], 10.0);
    assert!(marks.is_empty());
}

#[test]
fn the_sides_are_those_jarvis_says() {
    let at = |x: f32| side(egui::Rect::from_center_size(pos2(x, 0.5), egui::vec2(0.1, 0.1)));
    assert_eq!(
        [at(0.2), at(0.5), at(0.8)],
        ["on the left", "in the middle", "on the right"]
    );
}

/// The whole window: the Camera screen is there, and without JARVIS it cannot be turned on.
#[test]
fn the_window_has_the_screen() {
    let ctx = egui::Context::default();
    let mut app = JarvisApp::new(&ctx, Graphics::default(), None);
    app.open(Screen::Camera);
    let mut text = String::new();
    for _ in 0..3 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.think(ui.ctx());
            app.show(ui);
        });
        output.textures_delta.clear();
        text.clear();
        output.shapes.iter().for_each(|s| add(&s.shape, &mut text));
    }
    assert!(
        text.contains("The camera is off") && text.contains("This needs JARVIS to be connected."),
        "{text}"
    );
}
