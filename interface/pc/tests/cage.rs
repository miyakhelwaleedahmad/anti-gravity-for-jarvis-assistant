//! A cage holds a program and what it starts. The program is this test itself,
//! started again: nothing else has to be on the PC.

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use jarvis_pc::cage::{Cage, Held};
use jarvis_pc::holders::{listeners, programs};

const ROLE: &str = "JARVIS_CAGE_TEST";

/// Not a test: what the started programs do.
#[test]
#[allow(
    clippy::zombie_processes,
    reason = "a parent that leaves its child behind is what is tested"
)]
fn a_started_program() {
    match std::env::var(ROLE).as_deref() {
        Ok("parent") => {
            let _child = again("child").spawn().unwrap();
            std::thread::sleep(Duration::from_secs(60));
        }
        Ok("child") => {
            let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let file = std::env::var("JARVIS_CAGE_FILE").unwrap();
            std::fs::write(file, door.local_addr().unwrap().port().to_string()).unwrap();
            std::thread::sleep(Duration::from_secs(60));
        }
        Ok("short") => {
            let _child = again("child").spawn().unwrap();
        }
        _ => {}
    }
}

fn again(role: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["a_started_program", "--exact", "--nocapture"])
        .env(ROLE, role);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "not in time: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A caged program with a child that listens on a port.
fn start(role: &str) -> (Cage, Child, u16) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let file = std::env::temp_dir().join(format!("jarvis-cage-{}-{n}", std::process::id()));
    let mut command = again(role);
    command.env("JARVIS_CAGE_FILE", &file);
    let mut cage = Cage::new().unwrap();
    Cage::prepare(&mut command);
    let child = command.spawn().unwrap();
    cage.hold(child.id()).unwrap();
    let port = until("the port", || std::fs::read_to_string(&file).ok()?.parse().ok());
    let _ = std::fs::remove_file(file);
    (cage, child, port)
}

fn all_ended(held: &[Held]) -> Option<()> {
    held.iter().all(|one| one.has_ended().unwrap()).then_some(())
}

#[test]
fn everything_in_it_ends_with_one_word() {
    let (cage, mut child, port) = start("parent");
    let in_it = cage.programs().unwrap();
    assert!(in_it.contains(&child.id()) && in_it.len() >= 2, "{in_it:?}");
    let holder = listeners().unwrap().into_iter().find(|one| one.port == port).unwrap();
    // Wine does not say who listens.
    let is_told = holder.process != 0 || std::env::var_os("WINEPREFIX").is_none();
    let is_child = in_it.contains(&holder.process) && holder.process != child.id();
    assert!(is_child || !is_told, "{holder:?} {in_it:?} {}", child.id());
    assert_eq!(holder.address.to_string(), "127.0.0.1");
    let names = programs().unwrap();
    assert!(names[&child.id()].starts_with("cage"), "{:?}", names[&child.id()]);

    let held = cage.take_hold().unwrap();
    assert!(held.len() >= 2 && held.iter().all(|one| !one.has_ended().unwrap()));
    cage.end().unwrap();
    child.wait().unwrap();
    until("the end of all", || all_ended(&held));
    until("an empty cage", || cage.programs().unwrap().is_empty().then_some(()));
    assert!(!listeners().unwrap().iter().any(|one| one.port == port));
    assert!(cage.take_hold().unwrap().is_empty());
    cage.end().unwrap();
}

#[test]
fn everything_in_it_ends_when_it_is_dropped() {
    let (cage, mut child, _) = start("parent");
    let held = cage.take_hold().unwrap();
    drop(cage);
    child.wait().unwrap();
    until("the end of all", || all_ended(&held));
}

#[test]
fn a_child_stays_in_it_when_its_parent_is_gone_and_an_open_cage_lets_it_live() {
    let (cage, mut child, port) = start("short");
    child.wait().unwrap();
    let held = cage.take_hold().unwrap();
    let names = programs().unwrap();
    // Windows can put the helper for a console in as well.
    let is_ours = |one: &&Held| names[&one.process].starts_with("cage");
    let left: Vec<&Held> = held.iter().filter(is_ours).collect();
    assert_eq!(left.len(), 1, "{held:?} {names:?}");
    let left = left[0];
    cage.open().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(!left.has_ended().unwrap());
    let still = listeners().unwrap();
    assert!(still.iter().any(|one| one.port == port), "nobody listens any more");
    // This test puts it away again.
    let mut kill = if cfg!(windows) {
        let mut kill = Command::new("taskkill");
        kill.args(["/F", "/PID", &left.process.to_string()]);
        kill
    } else {
        let mut kill = Command::new("kill");
        kill.args(["-KILL", &left.process.to_string()]);
        kill
    };
    kill.stdout(Stdio::null()).status().unwrap();
    until("its end", || left.has_ended().unwrap().then_some(()));
}
