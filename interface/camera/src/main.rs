use std::process::ExitCode;
use std::time::Duration;

use jarvis_camera::look::{self, Answer};

/// A camera that hangs would keep this program waiting for ever, with the
/// camera on. When the program ends, Windows turns the camera off.
const END: Duration = Duration::from_secs(90);
/// The same for one look, which JARVIS waits for.
const END_LOOK: Duration = Duration::from_secs(15);

/// `jarvis-camera check` looks for a few seconds, says what it measured and
/// ends. `look` is for JARVIS: one line of JSON with what is seen. Without a
/// word it does nothing, so the camera is never on by accident.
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
        Some("look") if std::env::args().count() == 2 => {
            std::thread::spawn(|| {
                std::thread::sleep(END_LOOK);
                println!("{}", look::line(&look::problem("slow", "the camera took too long")));
                std::process::exit(3);
            });
            let answer = look::run();
            println!("{}", look::line(&answer));
            match answer {
                Answer::Seen { .. } => ExitCode::SUCCESS,
                Answer::Problem { .. } => ExitCode::FAILURE,
            }
        }
        _ => {
            println!("jarvis-camera check    turns the camera on for a few seconds and says what this PC can do");
            println!("jarvis-camera look     one look for JARVIS: a line of JSON with what is seen");
            ExitCode::from(2)
        }
    }
}
