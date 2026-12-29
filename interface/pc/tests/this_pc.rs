//! Asks the PC on which the tests run. What it says is not known, but it has to
//! make sense.

#[cfg(windows)]
use jarvis_pc::{desk, machine, parts};

#[cfg(windows)]
#[test]
fn windows_says_how_the_pc_is() {
    let before = machine::counted().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let load = machine::counted().unwrap().since(before);
    assert!((0.0..=100.0).contains(&load), "{load}");
    let pc = machine::machine(load).unwrap();
    println!("{pc:#?}");
    assert!(pc.release.starts_with("10.0.") && pc.version.starts_with("Windows"));
    assert!(pc.cpu.cores >= 1 && !pc.cpu.model.is_empty());
    assert!(pc.memory.total_gb >= pc.memory.free_gb && pc.memory.total_gb > 0.5);
    let system = pc.disks.iter().find(|disk| disk.mount == r"C:\").unwrap();
    assert!(system.room.total_gb > 0.0 && system.room.free_gb >= 0.0);
    assert!(pc.network.iter().any(|one| one.ipv4 == "127.0.0.1" && one.internal));
}

#[cfg(windows)]
#[test]
fn windows_says_what_the_pc_has() {
    let started = std::time::Instant::now();
    let services = parts::services().unwrap();
    println!("{} services in {:?}", services.len(), started.elapsed());
    let known = services
        .iter()
        .find(|one| one.name.eq_ignore_ascii_case("rpcss"))
        .unwrap();
    assert!(known.status == "Running" && !known.display.is_empty(), "{known:?}");
    assert!(services.iter().any(|one| one.start == "Automatic"));
    let apps = parts::apps().unwrap();
    println!("{} apps, {:?}", apps.len(), apps.first());
    println!("{:#?}", parts::graphics().unwrap());
    use parts::Kind::{Camera, Image, Sound, SoundEnd};
    println!("{:#?}", parts::devices(&[Sound, SoundEnd, Camera, Image]).unwrap());
    let screens = parts::screens().unwrap();
    println!("{screens:#?}");
    assert!(screens.iter().filter(|one| one.is_main).count() <= 1);
    assert!(screens.iter().all(|one| one.width > 0 && one.height > 0));
}

#[cfg(windows)]
#[test]
fn windows_says_which_windows_are_open() {
    let all = desk::windows().unwrap();
    println!("{all:#?}\nin front: {:?}", desk::in_front().unwrap());
    assert!(all.iter().all(|one| !one.title.is_empty() && one.process > 0));
    if let Some(one) = all.first() {
        let now = desk::state(one.handle).unwrap();
        assert!(now.exists && now.visible);
    }
    assert_eq!(desk::state(0xDEAD_BEE1).unwrap(), desk::State::default());
}

#[cfg(not(windows))]
#[test]
fn elsewhere_it_says_that_it_needs_windows() {
    use jarvis_pc::{NotRead, desk, machine};
    assert_eq!(machine::counted().unwrap_err(), NotRead::OnlyWindows);
    assert_eq!(desk::windows().unwrap_err().to_string(), "This needs Windows.");
}
