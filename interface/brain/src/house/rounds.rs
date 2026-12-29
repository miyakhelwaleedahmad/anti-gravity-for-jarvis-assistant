//! What JARVIS does by itself while it works: it keeps copies of what must not
//! be lost (`system/backupRestore.ts`), starts a voice program anew when its
//! file was changed (`self_healing/fsWatcher.ts`), and looks at its own load
//! (`monitoring/resourceMonitor.ts`).

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::time::iso;
use jarvis_voice::programs::How;
use serde_json::{Value, json};

// ── Copies ───────────────────────────────────────────────────────────────────

const USUALLY: Duration = Duration::from_secs(6 * 60 * 60);
const KEPT: usize = 5;

/// What is copied, from the folder above `data`.
const COPIED: [(&str, &str); 6] = [
    ("memory/jarvis_memory.json", "Memory DB"),
    ("memory/graphMemory.json", "Graph Memory"),
    ("data/logs/tool_audit.log", "Tool Audit Log"),
    ("data/logs/failure_analytics.jsonl", "Failure Analytics"),
    ("data/logs/alerts.jsonl", "Alert Log"),
    ("data/runtime/goals.json", "Goals and lessons"),
];

/// How often. `None`: the owner turned it off.
pub fn every(settings: &Settings) -> Option<Duration> {
    let hours = settings.raw("JARVIS_BACKUP_INTERVAL_HOURS").map(str::trim);
    let hours = hours
        .filter(|text| !text.is_empty())
        .and_then(|text| text.parse::<f64>().ok());
    match hours.filter(|hours| hours.is_finite() && *hours >= 0.0) {
        None => Some(USUALLY),
        Some(0.0) => None,
        // No more than a hundred years, so the clock can hold it.
        Some(hours) => Some(Duration::from_secs_f64((hours.min(876_000.0) * 3_600.0).max(60.0))),
    }
}

fn is_copy(name: &str) -> bool {
    hits!(r"^\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d(?:-\d+)?$", name)
}

fn name_of(source: &str) -> &str {
    source.rsplit('/').next().unwrap_or(source)
}

/// The copies that are there, the oldest first.
pub fn copies(root: &Path) -> Vec<String> {
    let Ok(all) = std::fs::read_dir(root.join("data/backups")) else {
        return Vec::new();
    };
    let folders = all
        .flatten()
        .filter(|one| one.file_type().is_ok_and(|kind| kind.is_dir()));
    let names = folders.map(|one| one.file_name().to_string_lossy().into_owned());
    let mut names: Vec<String> = names.filter(|name| is_copy(name)).collect();
    // "…-10" comes after "…-9".
    names.sort_by_key(|name| {
        let (time, number) = (name[..19].to_owned(), name.get(20..).unwrap_or("0"));
        (time, number.parse::<u64>().unwrap_or(u64::MAX))
    });
    names
}

/// Copies everything into a folder of its own, and lets the oldest copies go.
/// Gives its name and how many files could not be copied.
///
/// # Errors
/// The folder cannot be made or its list not written.
pub fn copy(root: &Path, now_ms: u64) -> io::Result<(String, usize)> {
    let all = root.join("data/backups");
    std::fs::create_dir_all(&all)?;
    let time = iso(now_ms)[..19].replace('T', "_").replace(':', "-");
    // Two within a second get their own folders.
    let mut name = time.clone();
    let mut number = 0;
    while let Err(e) = std::fs::create_dir(all.join(&name)) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(e);
        }
        number += 1;
        name = format!("{time}-{number}");
    }
    let folder = all.join(&name);
    let mut bad = 0;
    let files: Vec<Value> = COPIED
        .iter()
        .map(|(source, label)| {
            let to = folder.join(name_of(source));
            // The size of what is there now, and not of what was meant to be.
            let copied = std::fs::copy(root.join(source), &to).and_then(|_| Ok(to.metadata()?.len()));
            let copied = match copied {
                // Not written yet: nothing is missing.
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
                copied => copied,
            };
            if let Err(e) = &copied {
                bad += 1;
                tracing::warn!("{label} could not be copied: {e}");
            }
            let to = format!("data/backups/{name}/{}", name_of(source));
            json!({
                "label": label, "src": source, "dest": to,
                "sizeBytes": copied.as_ref().copied().unwrap_or_default(), "ok": copied.is_ok(),
            })
        })
        .collect();
    let list = json!({
        "createdAt": iso(now_ms), "snapshotId": name, "files": files,
        "totalFiles": COPIED.len(), "successCount": COPIED.len() - bad, "failureCount": bad,
    });
    std::fs::write(folder.join("manifest.json"), format!("{list:#}"))?;
    let there = copies(root);
    // Never the new one, also when the clock of the PC went back.
    let others = there.iter().filter(|old| **old != name);
    for old in others.take(there.len().saturating_sub(KEPT)) {
        if let Err(e) = std::fs::remove_dir_all(all.join(old)) {
            tracing::warn!("the old copy {old} could not be removed: {e}");
        }
    }
    Ok((name, bad))
}

/// Puts the files of a copy back. What was there stays beside it as `.bak`.
/// JARVIS must not run: it would write over them what it knows.
///
/// # Errors
/// There is no such copy, or a file could not be put back.
pub fn bring_back(root: &Path, name: &str) -> Result<Vec<&'static str>, String> {
    if !is_copy(name) || !copies(root).iter().any(|known| known == name) {
        return Err(format!("there is no copy \"{name}\""));
    }
    let folder = root.join("data/backups").join(name);
    let list = std::fs::read(folder.join("manifest.json")).ok();
    let list: Option<Value> = list.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let list = list.ok_or("this copy has no list of its files, so it was not finished")?;
    let is_whole = |source: &str| {
        let files = list["files"].as_array();
        files.is_some_and(|files| files.iter().any(|file| file["src"] == source && file["ok"] == true))
    };
    let mut back = Vec::new();
    for (source, label) in COPIED {
        let from = folder.join(name_of(source));
        if !is_whole(source) || !from.is_file() {
            continue;
        }
        let to = root.join(source);
        put(&from, &to).map_err(|e| format!("{label} could not be put back: {e} (done: {})", back.join(", ")))?;
        back.push(label);
    }
    Ok(back)
}

/// The old file is whole until the new one is.
fn put(from: &Path, to: &Path) -> io::Result<()> {
    let beside = |end: &str| {
        let mut path = to.as_os_str().to_owned();
        path.push(end);
        PathBuf::from(path)
    };
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if to.exists() {
        std::fs::copy(to, beside(".bak"))?;
    }
    std::fs::copy(from, beside(".new"))?;
    std::fs::rename(beside(".new"), to)
}

// ── The files of the voice programs ──────────────────────────────────────────

/// The files whose change starts a program anew.
#[derive(Default)]
pub struct Files {
    /// When each was written, as it was seen first or acted on last.
    known: HashMap<&'static str, SystemTime>,
    /// Changed at the last look: it may still be written.
    fresh: HashMap<&'static str, SystemTime>,
}

impl Files {
    /// The programs whose files were changed, and then left alone for one look.
    /// Opened is not changed.
    pub fn look(&mut self, all: &[(&'static str, Option<SystemTime>)]) -> Vec<&'static str> {
        let mut changed = Vec::new();
        for (name, written) in all {
            // Away for a moment, as some editors save.
            let Some(written) = *written else { continue };
            let known = *self.known.entry(name).or_insert(written);
            if written == known {
                self.fresh.remove(name);
            } else if self.fresh.insert(name, written) == Some(written) {
                self.fresh.remove(name);
                self.known.insert(name, written);
                changed.push(*name);
            }
        }
        changed
    }
}

/// The wake word is never taken away while it listens; the others are started anew.
pub fn may_restart(name: &str, how: Option<&How>) -> bool {
    match how {
        None | Some(How::Off) => false,
        Some(how) => name != "WakeWord" || *how != How::Runs,
    }
}

// ── The load ─────────────────────────────────────────────────────────────────

/// How JARVIS itself is.
#[derive(Clone, Copy, Debug)]
pub struct Strain {
    /// Others waited so long for JARVIS.
    pub late_ms: f64,
    /// Of one core.
    pub cpu: f64,
    pub memory_mb: f64,
}

const LATE: f64 = 200.0;
const VERY_LATE: f64 = 1_000.0;
const BUSY: f64 = 80.0;
const GROWS: f64 = 50.0;
/// Five minutes, at a look every ten seconds.
const LOOKS: usize = 30;

#[derive(Default)]
pub struct Watch {
    memory: VecDeque<f64>,
}

impl Watch {
    /// What the owner should know: how bad, which part, and the words.
    pub fn look(&mut self, now: Strain) -> Vec<(&'static str, &'static str, String)> {
        let mut found = Vec::new();
        if now.late_ms >= LATE {
            let (how, most) = if now.late_ms >= VERY_LATE {
                ("critical", VERY_LATE)
            } else {
                ("warning", LATE)
            };
            let text = format!("JARVIS answered {:.0} ms late (threshold: {most} ms)", now.late_ms);
            found.push((how, "resource::event_loop", text));
        }
        if now.cpu >= BUSY {
            let text = format!("CPU at {:.0}% (threshold: {BUSY}%)", now.cpu);
            found.push(("warning", "resource::cpu", text));
        }
        self.memory.push_back(now.memory_mb);
        if self.memory.len() >= LOOKS {
            let before = self.memory.pop_front().unwrap_or_default();
            let grew = now.memory_mb - before;
            if grew > GROWS {
                let text = format!("Memory grew +{grew:.0} MB in 5 min (now {:.0} MB)", now.memory_mb);
                found.push(("warning", "resource::memory_leak", text));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("jarvis-rounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("memory")).unwrap();
        std::fs::create_dir_all(folder.join("data/runtime")).unwrap();
        folder
    }

    /// 2026-12-29T10:20:30.400Z
    const AT: u64 = 1_798_539_630_400;

    #[test]
    fn a_copy_comes_back_whole() {
        let root = place("copy");
        let goals = root.join("data/runtime/goals.json");
        std::fs::write(&goals, "first").unwrap();
        std::fs::write(root.join("memory/jarvis_memory.json"), "facts").unwrap();
        let (one, bad) = copy(&root, AT).unwrap();
        assert_eq!((one.as_str(), bad), ("2026-12-29_10-20-30", 0));
        assert_eq!(copy(&root, AT).unwrap().0, "2026-12-29_10-20-30-1", "its own folder");
        let list = std::fs::read(root.join("data/backups").join(&one).join("manifest.json")).unwrap();
        let list: Value = serde_json::from_slice(&list).unwrap();
        assert_eq!(list["createdAt"], "2026-12-29T10:20:30.400Z");
        let (whole, last) = (&list["files"][0], &list["files"][5]);
        assert_eq!(whole["sizeBytes"], 5);
        assert_eq!(last["dest"], "data/backups/2026-12-29_10-20-30/goals.json");
        assert_eq!(
            list["files"][1]["ok"], true,
            "one that was never written is not missing"
        );

        std::fs::write(&goals, "second").unwrap();
        assert_eq!(bring_back(&root, &one).unwrap(), ["Memory DB", "Goals and lessons"]);
        assert_eq!(std::fs::read_to_string(&goals).unwrap(), "first");
        let kept = std::fs::read_to_string(root.join("data/runtime/goals.json.bak")).unwrap();
        assert_eq!(kept, "second");
        assert!(!root.join("memory/graphMemory.json").exists());
        // Only a copy, by its name.
        for wrong in ["2026-12-29_10-20-31", "..", "../..", ""] {
            assert!(bring_back(&root, wrong).is_err(), "{wrong}");
        }
        std::fs::remove_file(root.join("data/backups").join(&one).join("manifest.json")).unwrap();
        assert!(bring_back(&root, &one).unwrap_err().contains("not finished"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_that_could_not_be_copied_does_not_come_back() {
        let root = place("bad");
        // A folder where the file should be.
        std::fs::create_dir_all(root.join("memory/jarvis_memory.json")).unwrap();
        std::fs::write(root.join("data/runtime/goals.json"), "goals").unwrap();
        let (name, bad) = copy(&root, AT).unwrap();
        assert_eq!(bad, 1, "and the others are copied");
        std::fs::write(root.join("data/backups").join(&name).join("jarvis_memory.json"), "half").unwrap();
        assert_eq!(bring_back(&root, &name).unwrap(), ["Goals and lessons"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn five_are_kept_and_nothing_else_is_touched() {
        let root = place("five");
        let mine = root.join("data/backups/before the trip");
        std::fs::create_dir_all(&mine).unwrap();
        for second in 0..8 {
            copy(&root, AT + second * 1_000).unwrap();
        }
        let there = copies(&root);
        assert_eq!(there.len(), 5);
        assert_eq!((&there[0][17..], &there[4][17..]), ("33", "37"), "the newest");
        // The clock went back a year: the new copy stays all the same.
        let (new, _) = copy(&root, AT - 365 * 86_400_000).unwrap();
        assert_eq!(copies(&root)[0], new);
        assert_eq!(copies(&root).len(), 5);
        assert!(mine.is_dir(), "a folder of the owner stays");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn how_often() {
        let of =
            |text: &str| every(&Settings::of([("JARVIS_BACKUP_INTERVAL_HOURS", text)])).map(|every| every.as_secs());
        assert_eq!(every(&Settings::default()), Some(USUALLY));
        for (text, seconds) in [
            ("", 21_600),
            ("often", 21_600),
            ("-1", 21_600),
            ("12", 43_200),
            ("0.0001", 60),
        ] {
            assert_eq!(of(text), Some(seconds), "{text}");
        }
        assert_eq!(of("0"), None);
        assert!(of("1e300").is_some());
    }

    #[test]
    fn a_changed_file_starts_its_program_once() {
        let at = |seconds| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        let mut files = Files::default();
        assert!(files.look(&[("TTS", at(1)), ("STT", at(1))]).is_empty());
        // It is still being written.
        assert!(files.look(&[("TTS", at(2)), ("STT", at(1))]).is_empty());
        assert!(files.look(&[("TTS", at(3)), ("STT", None)]).is_empty());
        assert_eq!(files.look(&[("TTS", at(3)), ("STT", at(1))]), ["TTS"]);
        assert!(files.look(&[("TTS", at(3)), ("STT", at(1))]).is_empty());
        assert!(may_restart("TTS", Some(&How::Runs)) && !may_restart("WakeWord", Some(&How::Runs)));
        assert!(may_restart("WakeWord", Some(&How::Ended)));
        assert!(!may_restart("TTS", Some(&How::Off)) && !may_restart("TTS", None));
    }

    #[test]
    fn what_is_too_much() {
        let of = |late_ms, cpu, memory_mb| Strain {
            late_ms,
            cpu,
            memory_mb,
        };
        let mut watch = Watch::default();
        assert!(watch.look(of(199.0, 79.0, 40.0)).is_empty());
        let found = watch.look(of(200.0, 80.0, 40.0));
        let found: Vec<(&str, &str)> = found.iter().map(|(how, from, _)| (*how, *from)).collect();
        assert_eq!(
            found,
            [("warning", "resource::event_loop"), ("warning", "resource::cpu")]
        );
        assert_eq!(watch.look(of(1_000.0, 0.0, 40.0))[0].0, "critical");
        // It grows for five minutes, and then it is told.
        let mut watch = Watch::default();
        for look in 0..29 {
            assert!(watch.look(of(0.0, 0.0, 40.0 + f64::from(look))).is_empty());
        }
        let found = watch.look(of(0.0, 0.0, 91.0));
        assert_eq!(found[0].2, "Memory grew +51 MB in 5 min (now 91 MB)");
        assert!(watch.look(of(0.0, 0.0, 91.0)).is_empty(), "50 is not too much");
    }
}
