//! ```text
//! jarvis-phone-test W:\jarvis-phone-test          the test, and after a pause from where it stopped
//! jarvis-phone-test W:\jarvis-phone-test check    only looks at the PC
//! jarvis-phone-test W:\jarvis-phone-test report   only writes the report again
//! ```

use std::io::{BufRead as _, Write as _};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use jarvis_phone_test::line::is_open;
use jarvis_phone_test::log::Jarvis;
use jarvis_phone_test::real::{self, After, FORGET, NOT_BY_ITSELF, RESTART, STEPS, Step};
use jarvis_phone_test::results::{How, List, Results, State};
use jarvis_phone_test::{made_up, pc};

const HELP: &str = "jarvis-phone-test FOLDER          the test, and after a pause from where it stopped
jarvis-phone-test FOLDER check    only looks at the PC
jarvis-phone-test FOLDER report   only writes the report again

FOLDER is the one that JARVIS_DATA_ROOT names in JARVIS's window.";

/// Why the program ends before the test is done.
enum End {
    Pause,
    Broken(String),
}

impl From<String> for End {
    fn from(why: String) -> Self {
        Self::Broken(why)
    }
}

/// What the owner types, in small letters. The end of the input is a pause.
fn hear(question: &str) -> Result<String, End> {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => Err(End::Pause),
        Ok(_) => match line.trim().to_lowercase() {
            word if word == "q" => Err(End::Pause),
            word => Ok(word),
        },
    }
}

/// One of these, and asked again until it is.
fn choose(question: &str, all: &[&str]) -> Result<String, End> {
    loop {
        let word = hear(question)?;
        if all.contains(&word.as_str()) {
            return Ok(word);
        }
        println!("   Please type one of: {}", all.join(", ").trim_start_matches(", "));
    }
}

fn everything() -> List {
    [pc::list(), made_up::list(), real::list()].concat()
}

struct Test {
    folder: PathBuf,
    port: u16,
    jarvis: Jarvis,
    results: Results,
}

impl Test {
    fn tell(&mut self, name: &str, how: How, state: State, note: &str) -> Result<(), End> {
        let all = everything();
        let what = all.iter().find(|one| one.1 == name).map_or(name, |one| one.2);
        let word = match state {
            State::Passed => "passed  ",
            State::Failed => "FAILED  ",
            State::LeftOut => "left out",
        };
        let note_shown = if note.is_empty() {
            String::new()
        } else {
            format!("  ({note})")
        };
        println!("   {word} {what}{note_shown}");
        Ok(self.results.keep(name, how, state, note)?)
    }

    /// The PC. Whether everything a phone needs is there.
    fn looks(&mut self) -> Result<bool, End> {
        println!("\n1. THIS PC (no phone is needed)\n");
        let mut good = true;
        for (name, state, note) in pc::look(&self.folder, self.port) {
            good &= state != State::Failed;
            self.tell(name, How::Pc, state, &note)?;
        }
        Ok(good)
    }

    fn plays_a_phone(&mut self) -> Result<(), End> {
        println!("\n2. A MADE-UP PHONE (simulated: this program plays it; your phone has no part in it)\n");
        if made_up::list().iter().all(|one| self.results.passed(one.1)) {
            println!("   Done already.");
            return Ok(());
        }
        for seen in made_up::strangers(self.port) {
            let (name, good, note) = seen?;
            self.told((name, good, note))?;
        }
        println!("\n   In JARVIS's window type:    pair my phone");
        let code = hear("   Type the six digits from that window here:")?;
        let phone = made_up::Phone::pair(self.port, &code)?;
        let mut kept = Ok(());
        phone.tries(&code, |seen| {
            if kept.is_ok() {
                kept = self.told(seen);
            }
        })?;
        kept?;
        println!("\n   In JARVIS's window type:    forget my phone");
        hear("   Then press Enter here:")?;
        self.told(phone.is_forgotten()?)
    }

    fn told(&mut self, (name, good, note): (&'static str, bool, String)) -> Result<(), End> {
        let state = if good { State::Passed } else { State::Failed };
        self.tell(name, How::MadeUp, state, &note)
    }

    fn step(&mut self, step: &Step) -> Result<(), End> {
        if self
            .results
            .all
            .get(step.name)
            .is_some_and(|one| one.state != State::Failed)
        {
            return Ok(());
        }
        let how = if step.proof.is_some() {
            How::PhoneAndLog
        } else {
            How::PhoneAndOwner
        };
        'again: loop {
            println!("\n-- {}\n", step.what);
            let (from, before) = (self.jarvis.now(), self.jarvis.phones()?.len());
            for (at, line) in step.does.iter().enumerate() {
                println!("   {}. {line}", at + 1);
            }
            println!();
            if choose("   Enter = done, s = leave out, q = stop for now:", &["", "s"])? == "s" {
                return self.tell(step.name, how, State::LeftOut, "");
            }
            println!("   You should have seen: {}.", step.sees);
            let saw = choose("   Was it so? y = yes, n = no:", &["y", "n"])? == "y";
            let after = After {
                events: self.jarvis.since(from),
                phones: self.jarvis.phones()?,
                before,
            };
            let proof = step.proof.map_or(Ok(""), |proof| proof(&after));
            let why = match (saw, proof) {
                (true, Ok(note)) => return self.tell(step.name, how, State::Passed, note),
                (true, Err(why)) => why,
                (false, Ok(_)) => "the owner did not see what was to be seen",
                (false, Err(why)) => why,
            };
            println!("   Not passed: {why}.");
            if choose("   a = try it again, f = write it down as failed:", &["a", "f"])? == "a" {
                continue 'again;
            }
            return self.tell(step.name, how, State::Failed, why);
        }
    }

    fn with_the_phone(&mut self) -> Result<(), End> {
        println!("\n3. YOUR REAL PHONE\n");
        if let Some(names) = pc::serve_now()
            .map(|serve| serve.names)
            .filter(|names| !names.is_empty())
        {
            println!(
                "   The address for your phone: https://{}",
                names.join("  or  https://")
            );
        }
        for (name, question, all) in [
            (
                "Phone",
                "   Which phone? a = Android, i = iPhone:",
                [("a", "Android"), ("i", "iPhone")].as_slice(),
            ),
            (
                "Its lock, as the owner says",
                "   What unlocks it? f = fingerprint, c = face, p = only a PIN or pattern:",
                &[("f", "fingerprint"), ("c", "face"), ("p", "PIN or pattern")],
            ),
        ] {
            if !self.results.about.contains_key(name) {
                let letters: Vec<&str> = all.iter().map(|one| one.0).collect();
                let word = choose(question, &letters)?;
                let value = all.iter().find(|one| one.0 == word).map_or("", |one| one.1);
                self.results.about.insert(name.into(), value.into());
                self.results.save()?;
            }
        }
        for step in STEPS {
            self.step(step)?;
        }
        if !self.results.all.contains_key(NOT_BY_ITSELF.1) {
            self.results.about.insert("PC restart".into(), "asked for".into());
            self.results.save()?;
            println!("\n-- {}\n", RESTART.what);
            println!("   1. In JARVIS's window type    exit    and close all windows.");
            println!("   2. Restart the PC.");
            println!("   3. Start ONLY this program again, before JARVIS. It goes on from here.");
            return Err(End::Pause);
        }
        self.step(&RESTART)?;
        self.step(&FORGET)
    }

    /// The first thing after the restart of the PC: nobody may have opened the door yet.
    fn after_the_restart(&mut self) -> Result<(), End> {
        if !self.results.about.contains_key("PC restart") || self.results.passed(NOT_BY_ITSELF.1) {
            return Ok(());
        }
        if choose(
            "Was the PC restarted since the last time? y = yes, n = no:",
            &["y", "n"],
        )? == "n"
        {
            println!("Please restart it, and start only this program again.");
            return Err(End::Pause);
        }
        let started = is_open(Ipv4Addr::LOCALHOST, self.port);
        if started && choose("JARVIS runs. Did YOU start him after the restart? y/n:", &["y", "n"])? == "y" {
            println!("Then this cannot be seen now. End JARVIS (exit) and start this program again.");
            return Err(End::Pause);
        }
        let state = if started { State::Failed } else { State::Passed };
        self.tell(NOT_BY_ITSELF.1, How::Pc, state, "")?;
        self.results.about.insert("PC restart".into(), "done".into());
        self.results.save()?;
        println!("\nNow start Tailscale's line and JARVIS in their windows, as in the guide.");
        hear("When JARVIS is ready, press Enter here:").map(drop)
    }

    fn all(&mut self) -> Result<(), End> {
        self.after_the_restart()?;
        while !self.looks()? {
            println!("\n   Something is missing or wrong here. The guide (README.md) says how to put it right.");
            hear("   Enter = look again, q = stop:")?;
        }
        self.plays_a_phone()?;
        self.with_the_phone()
    }

    fn report(&self) -> Result<(), String> {
        let file = self.folder.join("phone-test-report.md");
        std::fs::write(&file, self.results.report(&everything())).map_err(|e| format!("No report: {e}"))?;
        println!("\nThe report: {}", file.display());
        Ok(())
    }
}

fn run(folder: &Path, word: Option<&str>) -> Result<(), String> {
    if !pc::is_own_folder(folder) {
        return Err(format!(
            "{} is not there, or it is JARVIS's own folder. The test needs an empty folder of its own.",
            folder.display()
        ));
    }
    let port = match std::env::var("JARVIS_PHONE_PORT") {
        Ok(text) => text.trim().parse().map_err(|_| "JARVIS_PHONE_PORT is no port.")?,
        Err(_) => 7791,
    };
    let mut test = Test {
        folder: folder.to_owned(),
        port,
        jarvis: Jarvis::of(folder),
        results: Results::open(folder)?,
    };
    let ended = match word {
        Some("check") => test.looks().map(drop),
        Some("report") => Ok(()),
        _ => test.all(),
    };
    test.report()?;
    match ended {
        Ok(()) => Ok(()),
        Err(End::Pause) => {
            println!("Stopped here. Start the program again to go on.");
            Ok(())
        }
        Err(End::Broken(why)) => Err(why),
    }
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (folder, word) = match words.as_slice() {
        [folder] if !folder.starts_with('-') => (folder, None),
        [folder, word @ ("check" | "report")] => (folder, Some(*word)),
        _ => {
            println!("{HELP}");
            return ExitCode::from(2);
        }
    };
    match run(Path::new(folder), word) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            println!("\n{why}");
            ExitCode::FAILURE
        }
    }
}
