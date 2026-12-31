//! JARVIS's own voice is taken out of the sound of the microphone. The echo is
//! calculated here: no loudspeaker, no microphone.
#![cfg(windows)]

use jarvis_pc::microphone::{RATE, loudness, without_echo};
use jarvis_pc::stopword::find;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::core::HSTRING;

const PHRASES: [&str; 3] = ["Jarvis stop", "stop Jarvis", "Jarvis be quiet"];
const SECOND: usize = RATE as usize;
const OWN: [&str; 6] = [
    "JARVIS version 2 is online, sir.",
    "Sir, the Sun is the largest and most massive object in our solar system, located about 93 million miles from Earth with a diameter of roughly 865,000 miles.",
    "Sir, the Moon has a radius of about 1,080 miles and sits at an average distance of roughly a quarter of a million miles from Earth.",
    "I am JARVIS, your virtual assistant, sir! How can I help you today?",
    "The bus stop is near the service station, and the garage is just beside it.",
    "It looks like your message got cut off. What would you like me to tell you about, sir?",
];

/// Windows' voice says it: the samples, at our rate.
fn said(text: &str, voice: usize) -> Vec<i16> {
    let speaker = SpeechSynthesizer::new().unwrap();
    let all = SpeechSynthesizer::AllVoices().unwrap();
    speaker.SetVoice(&all.GetAt(voice as u32).unwrap()).unwrap();
    let spoken = speaker
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))
        .unwrap()
        .join()
        .unwrap();
    let size = spoken.Size().unwrap() as u32;
    let read = DataReader::CreateDataReader(&spoken.GetInputStreamAt(0).unwrap()).unwrap();
    read.LoadAsync(size).unwrap().join().unwrap();
    let mut wav = vec![0; size as usize];
    read.ReadBytes(&mut wav).unwrap();
    let at = |i: usize| u32::from_le_bytes(wav[i..i + 4].try_into().unwrap()) as usize;
    let (mut i, mut rate) = (12, 0);
    while &wav[i..i + 4] != b"data" {
        if &wav[i..i + 4] == b"fmt " {
            assert_eq!((wav[i + 10], wav[i + 22]), (1, 16), "one channel, 16 bit");
            rate = at(i + 12);
        }
        i += 8 + at(i + 4);
    }
    let all: Vec<f32> = wav[i + 8..]
        .chunks_exact(2)
        .map(|two| f32::from(i16::from_le_bytes([two[0], two[1]])))
        .collect();
    // Between two samples on a straight line.
    let count = all.len() * SECOND / rate;
    (0..count)
        .map(|i| {
            let at = i as f32 * rate as f32 / RATE as f32;
            let (a, part) = (at as usize, at.fract());
            let b = all.get(a + 1).copied().unwrap_or(0.0);
            (all[a] * (1.0 - part) + b * part) as i16
        })
        .collect()
}

/// How the microphone hears `played`: later, back from the walls, a little bent by a
/// small loudspeaker, `loud` times as loud, and with the noise of a room.
fn echo(played: &[i16], loud: f32) -> Vec<f32> {
    let bent: Vec<f32> = played
        .iter()
        .map(|one| (f32::from(*one) / 20_000.0).tanh() * 20_000.0)
        .collect();
    let mut seed = 7_u32;
    (0..played.len())
        .map(|i| {
            let back = |ms: usize, much: f32| i.checked_sub(ms * SECOND / 1_000).map_or(0.0, |i| bent[i] * much);
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as f32 / 65_536.0 * 60.0 - 30.0;
            (back(35, 1.0) + back(52, 0.5) + back(71, -0.35) + back(96, 0.2) + back(140, 0.1)) * loud + noise
        })
        .collect()
}

fn with(heard: &[f32], order: &[i16], at: usize) -> Vec<i16> {
    let said = |i: usize| {
        i.checked_sub(at)
            .and_then(|i| order.get(i))
            .map_or(0.0, |one| f32::from(*one))
    };
    heard
        .iter()
        .enumerate()
        .map(|(i, one)| (one + said(i)) as i16)
        .collect()
}

/// Every sure order in it, with the second its piece began, as the brain looks for it.
fn orders(sound: &[i16]) -> Vec<f32> {
    let mut all = Vec::new();
    for at in (0..sound.len()).step_by(SECOND * 3 / 10) {
        let piece = &sound[at..(at + SECOND * 14 / 10).min(sound.len())];
        if find(&PHRASES, piece).unwrap().is_some_and(|found| found.is_sure()) {
            all.push(at as f32 / RATE as f32);
        }
    }
    all
}

/// One sentence of JARVIS each, at once. The order is said by another voice, as the owner is.
#[test]
fn the_owner_is_heard_while_jarvis_speaks_and_jarvis_is_not() {
    match std::env::var("CHILD").as_deref() {
        Err(_) => return,
        Ok("breaks") => std::process::abort(),
        Ok(_) => {}
    }
    let order = said("Jarvis, stop.", 1);
    assert!(!orders(&order).is_empty(), "the order alone");
    let one = |text: &str| {
        let played = said(text, 0);
        let (mut told, mut understood, mut tries) = (Vec::new(), 0, 0);
        for loud in [0.3, 1.0] {
            let echo = echo(&played, loud);
            let heard = with(&echo, &[], 0);
            let clean = without_echo(&heard, &played).unwrap();
            let quieter = loudness(&heard[SECOND..]) / loudness(&clean[SECOND..]);
            let wrong = orders(&clean);
            told.push(format!("x{loud}: {quieter:.1} times quieter, false orders {wrong:?}"));
            assert!(quieter > 3.0 && wrong.is_empty(), "{text}: {told:?}");
            // After a moment, in which Windows learns the room.
            for at in [1.8, 3.6] {
                let at = (at * RATE as f32) as usize;
                if at + order.len() < played.len() {
                    let clean = without_echo(&with(&echo, &order, at), &played).unwrap();
                    tries += 1;
                    understood += usize::from(!orders(&clean).is_empty());
                }
            }
        }
        (understood, tries, told)
    };
    let all: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = OWN.iter().map(|text| scope.spawn(|| one(text))).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let (understood, tries) = all.iter().fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
    println!("understood {understood} of {tries}: {all:#?}");
    assert!(
        tries >= 16 && understood * 4 >= tries * 3,
        "understood {understood} of {tries}"
    );
}

/// Starts the real check above under a small debugger of our own: it sees with which
/// words of Windows the program ends, in which part, and what was called before.
#[allow(unsafe_code, clippy::pedantic, clippy::undocumented_unsafe_blocks)]
mod watched {
    use std::collections::{BTreeMap, VecDeque};
    use std::os::windows::process::CommandExt as _;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{CloseHandle, DBG_CONTINUE, DBG_EXCEPTION_NOT_HANDLED, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{CREATE_ALWAYS, CreateFileW, GetFinalPathNameByHandleW};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        CONTEXT, ContinueDebugEvent, DEBUG_EVENT, GetThreadContext, MiniDumpWithFullMemoryInfo, MiniDumpWithThreadInfo,
        MiniDumpWriteDump, ReadProcessMemory, WaitForDebugEvent,
    };

    const FULL: u32 = 0x0010_000B; // the whole state of a thread, 64 bit
    #[repr(C, align(16))]
    struct State(CONTEXT);

    #[derive(Default)]
    pub struct Parts(BTreeMap<u64, (u64, String)>);
    impl Parts {
        fn add(&mut self, process: HANDLE, base: u64, file: HANDLE) {
            let mut name = [0u16; 512];
            let n = unsafe { GetFinalPathNameByHandleW(file, name.as_mut_ptr(), 512, 0) } as usize;
            let name = String::from_utf16_lossy(&name[..n.min(512)]);
            // The size stands in the head of the file as it lies in memory.
            let read = |at: u64| {
                let mut four = [0u8; 4];
                unsafe { ReadProcessMemory(process, at as _, four.as_mut_ptr().cast(), 4, std::ptr::null_mut()) };
                u64::from(u32::from_le_bytes(four))
            };
            let size = read(base + read(base + 0x3c) + 0x50);
            self.0
                .insert(base, (size, name.rsplit('\\').next().unwrap_or("?").to_owned()));
        }
        pub fn place(&self, at: u64) -> Option<String> {
            let (base, (size, name)) = self.0.range(..=at).next_back()?;
            (at < base + size).then(|| format!("{name}+{:#x}", at - base))
        }
    }

    /// How it ended, and the story when it broke.
    pub fn once(kind: &str, most: Duration, dump: &std::path::Path) -> (String, Vec<String>) {
        let begun = Instant::now();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "the_owner_is_heard_while_jarvis_speaks_and_jarvis_is_not",
                "--exact",
                "--nocapture",
            ])
            .env("CHILD", kind)
            .env("_NO_DEBUG_HEAP", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(2) // DEBUG_ONLY_THIS_PROCESS
            .spawn()
            .unwrap();
        let (mut parts, mut threads, mut process) =
            (Parts::default(), BTreeMap::<u32, HANDLE>::new(), std::ptr::null_mut());
        let mut gone = VecDeque::new();
        let mut last = VecDeque::new();
        let mut story = Vec::new();
        let mut how = "still well".to_owned();
        let mut is_killed = false;
        loop {
            if begun.elapsed() > most && !is_killed {
                is_killed = true;
                let _ = child.kill();
            }
            let mut event = DEBUG_EVENT::default();
            if unsafe { WaitForDebugEvent(&raw mut event, 50) } == 0 {
                continue;
            }
            let mut answer = DBG_CONTINUE;
            let (id, ms) = (event.dwThreadId, begun.elapsed().as_millis());
            unsafe {
                match event.dwDebugEventCode {
                    3 => {
                        let new = event.u.CreateProcessInfo;
                        process = new.hProcess;
                        threads.insert(id, new.hThread);
                        parts.add(process, new.lpBaseOfImage as u64, new.hFile);
                        CloseHandle(new.hFile);
                    }
                    2 => {
                        threads.insert(id, event.u.CreateThread.hThread);
                    }
                    4 => {
                        threads.remove(&id);
                        gone.push_back(format!("{ms} ms thread {id}"));
                        if gone.len() > 6 {
                            gone.pop_front();
                        }
                    }
                    6 => {
                        let new = event.u.LoadDll;
                        parts.add(process, new.lpBaseOfDll as u64, new.hFile);
                        CloseHandle(new.hFile);
                    }
                    7 => {
                        let base = event.u.UnloadDll.lpBaseOfDll as u64;
                        if let Some((_, name)) = parts.0.get(&base) {
                            last.push_back(format!("{ms} ms thread {id}: {name} is unloaded"));
                        }
                    }
                    1 => {
                        let what = event.u.Exception;
                        let one = what.ExceptionRecord;
                        let code = one.ExceptionCode as u32;
                        let at = one.ExceptionAddress as u64;
                        let place = parts.place(at).unwrap_or(format!("{at:#x}, in no part"));
                        if code != 0x8000_0003 {
                            answer = DBG_EXCEPTION_NOT_HANDLED;
                            last.push_back(format!(
                                "{ms} ms thread {id}: {code:#x} first={} at {place} with {:x?}",
                                what.dwFirstChance,
                                &one.ExceptionInformation[..(one.NumberParameters as usize).min(4)]
                            ));
                        }
                        if code == 0xc000_0409 || (what.dwFirstChance == 0 && code != 0x8000_0003) {
                            how = format!("{code:#x}");
                            story.push(format!(
                                "BROKE after {ms} ms, thread {id}, {code:#x} at {place}, words {:x?}",
                                &one.ExceptionInformation[..4]
                            ));
                            for (thread, handle) in &threads {
                                let mut state = State(std::mem::zeroed());
                                state.0.ContextFlags = FULL;
                                if GetThreadContext(*handle, &raw mut state.0) == 0 {
                                    continue;
                                }
                                let mut stack = vec![0u64; if *thread == id { 2048 } else { 512 }];
                                let mut got = 0;
                                ReadProcessMemory(
                                    process,
                                    state.0.Rsp as _,
                                    stack.as_mut_ptr().cast(),
                                    stack.len() * 8,
                                    &raw mut got,
                                );
                                let mut ways: Vec<String> = parts.place(state.0.Rip).into_iter().collect();
                                ways.extend(stack[..got / 8].iter().filter_map(|at| parts.place(*at)));
                                ways.dedup();
                                ways.truncate(if *thread == id { 60 } else { 14 });
                                story.push(format!(
                                    "{} {thread}: {}",
                                    if *thread == id { "BROKEN THREAD" } else { "thread" },
                                    ways.join(" < ")
                                ));
                            }
                            let name: Vec<u16> = dump.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
                            let file = CreateFileW(
                                name.as_ptr(),
                                0x4000_0000,
                                0,
                                std::ptr::null(),
                                CREATE_ALWAYS,
                                0,
                                std::ptr::null_mut(),
                            );
                            let mut state = State(std::mem::zeroed());
                            state.0.ContextFlags = FULL;
                            if let Some(handle) = threads.get(&id) {
                                GetThreadContext(*handle, &raw mut state.0);
                            }
                            let mut record = one;
                            let pointers = windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS {
                                ExceptionRecord: &raw mut record,
                                ContextRecord: &raw mut state.0,
                            };
                            let info = windows_sys::Win32::System::Diagnostics::Debug::MINIDUMP_EXCEPTION_INFORMATION {
                                ThreadId: id,
                                ExceptionPointers: (&raw const pointers).cast_mut(),
                                ClientPointers: 0,
                            };
                            let done = MiniDumpWriteDump(
                                process,
                                event.dwProcessId,
                                file,
                                MiniDumpWithFullMemoryInfo | MiniDumpWithThreadInfo,
                                &raw const info,
                                std::ptr::null(),
                                std::ptr::null(),
                            );
                            CloseHandle(file);
                            story.push(format!("dump written: {}", done != 0));
                            story.push(format!("threads that ended just before: {gone:?}"));
                            story.push(format!(
                                "before it: {}",
                                last.iter().rev().take(12).cloned().collect::<Vec<_>>().join(" | ")
                            ));
                        }
                    }
                    5 => {
                        ContinueDebugEvent(event.dwProcessId, id, DBG_CONTINUE);
                        break;
                    }
                    _ => {}
                }
                ContinueDebugEvent(event.dwProcessId, id, answer);
            }
        }
        let _ = child.wait();
        (how, story)
    }
}

fn say(text: &str) {
    let letters: Vec<char> = text.chars().collect();
    for part in letters.chunks(390).take(9) {
        println!("MEASURE {}", part.iter().collect::<String>());
    }
}

/// Windows' own debugger puts names to the places, when the machine has it.
fn names(dump: &std::path::Path) {
    let cdb = r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe";
    if !std::path::Path::new(cdb).exists() {
        say("cdb is not here");
        return;
    }
    let away = std::env::temp_dir().join("symbols");
    let from = format!("srv*{}*https://msdl.microsoft.com/download/symbols", away.display());
    let out = std::process::Command::new(cdb)
        .args([
            "-z",
            &dump.to_string_lossy(),
            "-y",
            &from,
            "-c",
            ".ecxr;.exr -1;kc 45;q",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let from = text.find("ExceptionAddress").unwrap_or(0);
    for line in text[from..].lines().filter(|line| !line.trim().is_empty()).take(60) {
        println!("MEASURE | {}", line.chars().take(200).collect::<String>());
    }
}

/// One start without a debugger, as in the runs that broke. Windows itself writes the dump.
fn plain(kind: &str, most: std::time::Duration) -> String {
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "the_owner_is_heard_while_jarvis_speaks_and_jarvis_is_not",
            "--exact",
            "--nocapture",
        ])
        .env("CHILD", kind)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let end = std::time::Instant::now() + most;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return format!("{:#x}", status.code().unwrap_or_default().cast_unsigned());
        }
        if std::time::Instant::now() > end {
            child.kill().unwrap();
            child.wait().unwrap();
            return "still well".into();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn reg(args: &[&str]) {
    let _ = std::process::Command::new("reg").args(args).output();
}

fn dumps_in(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.map(|one| one.path())
        .filter(|one| one.extension().is_some_and(|end| end == "dmp"))
        .collect()
}

/// Do three programs that begin together break when Windows' settings for speech are
/// not there yet, and never when they are? In turn, so that nothing else differs.
#[test]
fn begun_again_and_again() {
    // It deletes settings of Windows: only on GitHub's machine, which is thrown away.
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
        return;
    }
    let most = std::time::Duration::from_millis(3_500);
    let folder = std::env::temp_dir().join("echo-dumps");
    std::fs::create_dir_all(&folder).unwrap();
    let wer = r"HKLM\SOFTWARE\Microsoft\Windows\Windows Error Reporting";
    let local = format!(r"{wer}\LocalDumps");
    reg(&["add", wer, "/v", "Disabled", "/t", "REG_DWORD", "/d", "0", "/f"]);
    reg(&[
        "add",
        &local,
        "/v",
        "DumpFolder",
        "/t",
        "REG_EXPAND_SZ",
        "/d",
        &folder.to_string_lossy(),
        "/f",
    ]);
    reg(&["add", &local, "/v", "DumpType", "/t", "REG_DWORD", "/d", "2", "/f"]);
    reg(&["add", &local, "/v", "DumpCount", "/t", "REG_DWORD", "/d", "20", "/f"]);
    let control = plain("breaks", most);
    std::thread::sleep(std::time::Duration::from_secs(4));
    let seen = dumps_in(&folder);
    say(&format!("control: {control}, dumps of Windows: {}", seen.len()));

    let mut ends = std::collections::BTreeMap::<String, usize>::new();
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for round in 0..22 {
        for (name, is_new, is_watched) in [
            ("settings gone", true, false),
            ("settings there", false, false),
            ("settings gone, watched", true, true),
        ] {
            if is_new {
                reg(&["delete", r"HKCU\Software\Microsoft\Speech", "/f"]);
            }
            let folder = &folder;
            let all: Vec<(String, Vec<String>, std::path::PathBuf)> = std::thread::scope(|scope| {
                let lanes: Vec<_> = (0..3)
                    .map(|lane| {
                        scope.spawn(move || {
                            let dump = folder.join(format!("watched-{round}-{lane}.dump"));
                            if is_watched {
                                let (how, story) = watched::once("1", most, &dump);
                                (how, story, dump)
                            } else {
                                (plain("1", most), Vec::new(), dump)
                            }
                        })
                    })
                    .collect();
                lanes.into_iter().map(|lane| lane.join().unwrap()).collect()
            });
            for (how, story, dump) in all {
                if how != "still well" {
                    say(&format!("round {round}, {name}: {how}"));
                }
                if !story.is_empty() && found.len() < 3 {
                    story.iter().for_each(|line| say(line));
                    found.push(dump);
                }
                *ends.entry(format!("{name}: {how}")).or_default() += 1;
            }
        }
    }
    say(&format!("{ends:?}"));
    std::thread::sleep(std::time::Duration::from_secs(4));
    let new: Vec<_> = dumps_in(&folder)
        .into_iter()
        .filter(|one| !seen.contains(one))
        .collect();
    say(&format!("dumps of Windows after it: {}", new.len()));
    new.iter()
        .take(2)
        .chain(found.iter().take(1))
        .for_each(|dump| names(dump));
    panic!("only to be read");
}
