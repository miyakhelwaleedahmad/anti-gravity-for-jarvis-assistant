use std::process::ExitCode;
use std::time::Duration;

/// A camera that hangs would keep this program waiting for ever, with the
/// camera on. When the program ends, Windows turns the camera off.
const END: Duration = Duration::from_secs(90);

/// `jarvis-camera check` looks for a few seconds, says what it measured and
/// ends. Without a word it does nothing, so the camera is never on by accident.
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
        _ => {
            println!("jarvis-camera check    turns the camera on for a few seconds and says what this PC can do");
            ExitCode::from(2)
        }
    }
}
