use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_camera::capture::Camera;
use jarvis_camera::live;
use jarvis_camera::look::{self, Answer};
use jarvis_camera::photo;
use jarvis_camera::things::Finder;

/// A camera that hangs would keep this program waiting for ever, with the
/// camera on. When the program ends, Windows turns the camera off.
const END: Duration = Duration::from_secs(90);
/// The same for one look, which JARVIS waits for.
const END_LOOK: Duration = Duration::from_secs(15);

/// `jarvis-camera check` looks for a few seconds, says what it measured and
/// ends. `look` is for JARVIS: one line of JSON with what is seen; `see`
/// adds the picture. `live` is for
/// the JARVIS window and ends with it. `photo` keeps one picture. Without a word it does nothing, so the
/// camera is never on by accident.
fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("check") if std::env::args().count() == 2 => {
            std::thread::spawn(|| {
                std::thread::sleep(END);
                println!("PROBLEM: this took too long, so I stopped. The camera is off.");
                std::process::exit(3);
            });
            if jarvis_camera::check::run(&mut |line| println!("{line}")) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some(word @ ("look" | "see")) if std::env::args().count() == 2 => {
            let with_picture = word == "see";
            std::thread::spawn(|| {
                std::thread::sleep(END_LOOK);
                println!("{}", look::line(&look::problem("slow", "the camera took too long")));
                std::process::exit(3);
            });
            let answer = look::run(with_picture);
            println!("{}", look::line(&answer));
            match answer {
                Answer::Seen { .. } => ExitCode::SUCCESS,
                Answer::Problem { .. } => ExitCode::FAILURE,
            }
        }
        Some("photo") if std::env::args().count() == 2 => {
            std::thread::spawn(|| {
                std::thread::sleep(END_LOOK);
                println!("{}", photo::line(&photo::problem("slow", "the camera took too long")));
                std::process::exit(3);
            });
            let answer = photo::run();
            println!("{}", photo::line(&answer));
            match answer {
                photo::Answer::Saved { .. } => ExitCode::SUCCESS,
                photo::Answer::Problem { .. } => ExitCode::FAILURE,
            }
        }
        Some("live") if std::env::args().count() == 2 => {
            show();
            ExitCode::SUCCESS
        }
        _ => {
            println!("jarvis-camera check    turns the camera on for a few seconds and says what this PC can do");
            println!("jarvis-camera look     one look for JARVIS: a line of JSON with what is seen");
            println!(
                "jarvis-camera see      the same, and the picture itself for JARVIS, which asks before it goes online"
            );
            println!("jarvis-camera photo    takes one photo and keeps it in your Pictures folder, under JARVIS");
            println!("jarvis-camera live     the live view, for the JARVIS window only");
            ExitCode::from(2)
        }
    }
}

/// The live view. Whatever happens, this program ends soon after the window
/// lets go of it, and the camera with it.
fn show() {
    use std::io::IsTerminal as _;
    if std::io::stdout().is_terminal() {
        println!("The live view is for the JARVIS window. Open its Camera screen.");
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let asked = Arc::clone(&stop);
    std::thread::spawn(move || {
        live::end_with(std::io::stdin(), &asked);
        std::process::exit(0);
    });
    let out = Mutex::new(std::io::stdout());
    // The model gets ready while the camera does.
    let mut finder = Err(Some(std::thread::spawn(Finder::new)));
    let find = move |picture: &_| {
        if let Err(getting_ready) = &mut finder {
            let ready = getting_ready.take().and_then(|t| t.join().ok());
            finder = Ok(ready.ok_or("the model did not start")?.map_err(|e| e.to_string())?);
        }
        match &finder {
            Ok(f) => f.find(picture).map_err(|e| e.to_string()),
            Err(_) => Err("the model did not start".into()),
        }
    };
    let mut camera = match Camera::open(0) {
        Ok(camera) => camera,
        Err(why) => {
            if let Ok(mut out) = out.lock() {
                drop(live::problem(&mut *out, &why.to_string()));
            }
            return;
        }
    };
    live::send(&out, &stop, live::LONGEST, || camera.picture(), find);
}
