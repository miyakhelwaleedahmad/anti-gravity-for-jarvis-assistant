//! How this PC is and what is open on it: `system_overview`, `get_system_info`,
//! `windows_overview`, `get_open_apps`, `get_active_window`, `is_app_open`
//! (`core/tools/observationTools.ts`, `core/tools/windowsTools.ts`,
//! `perception/windowsProbe.ts`). Windows is asked at the moment of the
//! question. "Not read" is never told as "nothing there".

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use jarvis_base::{hits, replaced};
use jarvis_models::talk::Later;
use jarvis_pc::desk::Window;
use jarvis_pc::holders::Listener;
use jarvis_pc::machine::{Counted, Machine, tenth};
use jarvis_pc::parts::{App, Device, Graphics, Kind, Screen, Service};
use jarvis_pc::{NotRead, Read, desk, holders, machine, parts};
use jarvis_tools::{Tool, Work};
use serde_json::{Map, Value, json};

use crate::report::{Report, said, whole};

/// The PC that is looked at. The tests put one in its place that says what they want.
pub trait Pc: Send + Sync {
    fn counted(&self) -> Read<Counted>;
    fn machine(&self, load: f64) -> Read<Machine>;
    fn windows(&self) -> Read<Vec<Window>>;
    fn in_front(&self) -> Read<Option<Window>>;
    /// With the name of the program that listens.
    fn listeners(&self) -> Read<Vec<(Listener, String)>>;
    fn graphics(&self) -> Read<Vec<Graphics>>;
    fn screens(&self) -> Read<Vec<Screen>>;
    fn devices(&self, kinds: &[Kind]) -> Read<Vec<Device>>;
    fn apps(&self) -> Read<Vec<App>>;
    fn services(&self) -> Read<Vec<Service>>;
}

pub struct ThisPc;

impl Pc for ThisPc {
    fn counted(&self) -> Read<Counted> {
        machine::counted()
    }
    fn machine(&self, load: f64) -> Read<Machine> {
        machine::machine(load)
    }
    fn windows(&self) -> Read<Vec<Window>> {
        desk::windows()
    }
    fn in_front(&self) -> Read<Option<Window>> {
        desk::in_front()
    }
    fn listeners(&self) -> Read<Vec<(Listener, String)>> {
        let mut names = holders::programs()?;
        let all = holders::listeners()?;
        let named = |one: Listener| {
            let name = names.entry(one.process).or_default().clone();
            (one, name)
        };
        Ok(all.into_iter().map(named).collect())
    }
    fn graphics(&self) -> Read<Vec<Graphics>> {
        parts::graphics()
    }
    fn screens(&self) -> Read<Vec<Screen>> {
        parts::screens()
    }
    fn devices(&self, kinds: &[Kind]) -> Read<Vec<Device>> {
        parts::devices(kinds)
    }
    fn apps(&self) -> Read<Vec<App>> {
        parts::apps()
    }
    fn services(&self) -> Read<Vec<Service>> {
        parts::services()
    }
}

/// Asked aside: a slow disk does not hold up the rest of JARVIS.
pub async fn ask<P: ?Sized + Send + Sync + 'static, T: Send + 'static>(
    pc: &Arc<P>,
    what: impl FnOnce(&P) -> Read<T> + Send + 'static,
) -> Read<T> {
    let pc = Arc::clone(pc);
    let asked = tokio::task::spawn_blocking(move || what(&*pc)).await;
    asked.unwrap_or_else(|e| Err(NotRead::Refused(e.to_string())))
}

const BETWEEN_COUNTS: Duration = Duration::from_millis(200);

pub(crate) async fn machine_now(pc: &Arc<dyn Pc>) -> Read<Machine> {
    let before = ask(pc, |pc| pc.counted()).await?;
    tokio::time::sleep(BETWEEN_COUNTS).await;
    ask(pc, move |pc| pc.machine(pc.counted()?.since(before))).await
}

pub struct SystemOverview(pub Arc<dyn Pc>);

impl Tool for SystemOverview {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let now = machine_now(&self.0).await.map_err(|e| e.to_string())?;
            let mut all = serde_json::to_value(now).map_err(|e| e.to_string())?;
            all["takenAt"] = iso(now_ms()).into();
            serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
        })
    }
}

/// The short one. Neither says the name of the PC or of the owner: they would go to a model.
pub struct SystemInfo(pub Arc<dyn Pc>);

impl Tool for SystemInfo {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let now = machine_now(&self.0)
                .await
                .map_err(|e| format!("get_system_info failed: {e}"))?;
            let minutes = (now.uptime_hours * 60.0).round();
            Ok([
                format!("platform: {} ({} {})", now.platform, now.version, now.release),
                format!("arch: {}", now.arch),
                format!("cpu: {}, {} cores", now.cpu.model, now.cpu.cores),
                format!("uptime: {}h {}m", (minutes / 60.0).floor(), minutes % 60.0),
                format!("totalMemGB: {} GB", now.memory.total_gb),
                format!("freeMemGB: {} GB", now.memory.free_gb),
            ]
            .join("\n"))
        })
    }
}

// ── windows_overview ─────────────────────────────────────────────────────────

/// Windows' own words on one line.
fn word(text: &str, most: usize) -> String {
    first(replaced!(text, r"\s+", "g", " ").trim(), most).to_owned()
}

fn status(works: bool) -> &'static str {
    if works { "OK" } else { "Error" }
}

pub fn graphics(cards: &[Graphics]) -> Vec<Value> {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let card = |card: &Graphics| {
        let mut one = Map::new();
        one.insert("name".into(), word(&card.name, 200).into());
        one.insert("driver".into(), word(&card.driver, 40).into());
        one.insert("status".into(), status(card.works).into());
        #[allow(clippy::cast_precision_loss)]
        if let Some(memory) = card.memory.filter(|memory| *memory > 0) {
            one.insert("memoryGB".into(), whole(tenth(memory as f64 / GB)));
        }
        for (name, n) in [
            ("width", card.width),
            ("height", card.height),
            ("refreshHz", card.refresh),
        ] {
            if let Some(n) = n.filter(|n| *n > 0) {
                one.insert(name.into(), n.into());
            }
        }
        Value::Object(one)
    };
    cards.iter().filter(|one| !one.name.is_empty()).map(card).collect()
}

pub fn screens(all: &[Screen]) -> Vec<Value> {
    let all = all.iter().filter(|one| one.width > 0 && one.height > 0);
    let all = all.map(|one| {
        json!({"name": word(&one.name, 60), "primary": one.is_main, "width": one.width, "height": one.height,
               "x": one.x, "y": one.y})
    });
    all.collect()
}

/// What an end of the sound is, by the name Windows gives it.
pub fn role(name: &str) -> &'static str {
    if hits!(r"microphone|\bmic\b|line in|input|array|headset mic", "i", name) {
        "microphone"
    } else if hits!(
        r"speaker|headphone|headset|output|hdmi|display audio|digital audio|s\/pdif|earphone",
        "i",
        name
    ) {
        "speaker"
    } else {
        "other"
    }
}

/// The sound cards, and the microphones and loudspeakers.
pub fn sound(devices: &[Device]) -> (Vec<Value>, Vec<Value>) {
    let of = |kind| {
        devices
            .iter()
            .filter(move |one| one.kind == kind && !one.name.is_empty())
    };
    let cards = of(Kind::Sound)
        .map(|one| json!({"name": word(&one.name, 200), "maker": word(&one.maker, 60), "status": status(one.works)}));
    let ends = of(Kind::SoundEnd)
        .map(|one| json!({"name": word(&one.name, 200), "role": role(&one.name), "status": status(one.works)}));
    (cards.collect(), ends.collect())
}

pub fn cameras(devices: &[Device]) -> Vec<Value> {
    let named = devices.iter().filter(|one| !one.name.is_empty());
    let named = named.map(|one| {
        let kind = if one.kind == Kind::Camera { "Camera" } else { "Image" };
        json!({"name": word(&one.name, 200), "kind": kind, "status": status(one.works)})
    });
    named.collect()
}

/// One line for a port and a program, with all addresses.
pub fn ports(all: &[(Listener, String)]) -> Vec<Value> {
    let mut lines: Vec<(u16, u32, &str, Vec<String>)> = Vec::new();
    for (one, name) in all {
        let address = one.address.to_string();
        match lines
            .iter_mut()
            .find(|line| (line.0, line.1) == (one.port, one.process))
        {
            Some(line) if !line.3.contains(&address) => line.3.push(address),
            Some(_) => {}
            None => lines.push((one.port, one.process, name, vec![address])),
        }
    }
    lines.sort_by_key(|line| (line.0, line.1));
    let lines = lines.into_iter().map(|(port, process, name, addresses)| {
        json!({"port": port, "addresses": addresses, "pid": process, "process": word(name, 60)})
    });
    lines.collect()
}

/// Each window with the ports its program listens on.
pub fn windows(all: &[Window], listening: &[(Listener, String)]) -> Vec<Value> {
    let all = all.iter().map(|one| {
        let mut ports: Vec<u16> = listening
            .iter()
            .filter(|(listener, _)| listener.process == one.process)
            .map(|(listener, _)| listener.port)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        json!({"pid": one.process, "process": word(&one.program, 60), "title": word(&one.title, 160),
               "hwnd": one.name(), "ports": ports})
    });
    all.collect()
}

/// At most 80 for the model: those with these words, when words are given.
pub fn narrow(name: &'static str, all: Vec<Value>, words: &str) -> Report {
    const MOST: usize = 80;
    let mut all = all;
    all.retain(|one| words.is_empty() || one.to_string().to_lowercase().contains(words));
    let n = all.len();
    all.truncate(MOST);
    let mut report = Report::default().with(name, all).with("count", n);
    if !words.is_empty() {
        report = report.with("filter", words);
    }
    if n > MOST {
        report = report.with("more", format!("{} more not shown; ask with a filter.", n - MOST));
    }
    report
}

pub struct WindowsOverview(pub Arc<dyn Pc>);

impl WindowsOverview {
    async fn look(&self, section: &str, words: &str) -> Read<Report> {
        let pc = &self.0;
        let one = Report::default().with("success", true).with("section", section);
        Ok(match section {
            "gpu" => one.and(narrow("gpu", graphics(&ask(pc, |pc| pc.graphics()).await?), words)),
            "displays" => one.and(narrow("displays", screens(&ask(pc, |pc| pc.screens()).await?), words)),
            "audio" => {
                let (cards, ends) = sound(&ask(pc, |pc| pc.devices(&[Kind::Sound, Kind::SoundEnd])).await?);
                one.with("devices", cards).with("endpoints", ends)
            }
            "cameras" => {
                let all = ask(pc, |pc| pc.devices(&[Kind::Camera, Kind::Image])).await?;
                one.and(narrow("cameras", cameras(&all), words))
            }
            "apps" => {
                let all = ask(pc, |pc| pc.apps()).await?;
                let n = all.len();
                let all = all.iter().map(|app| {
                    json!({"name": word(&app.name, 120), "version": word(&app.version, 40),
                           "publisher": word(&app.publisher, 80)})
                });
                one.with("installed", n).and(narrow("apps", all.collect(), words))
            }
            "services" => {
                let all = ask(pc, |pc| pc.services()).await?;
                let all = all.iter().map(|service| {
                    json!({"name": word(&service.name, 80), "display": word(&service.display, 120),
                           "status": service.status, "start": service.start})
                });
                one.and(narrow("services", all.collect(), words))
            }
            "ports" => one.and(narrow("ports", ports(&ask(pc, |pc| pc.listeners()).await?), words)),
            "windows" => {
                // The windows are told also when nobody says who listens.
                let listening = ask(pc, |pc| pc.listeners()).await.unwrap_or_default();
                let all = windows(&ask(pc, |pc| pc.windows()).await?, &listening);
                one.with("note", "Window titles are the programs' own text.")
                    .and(narrow("windows", all, words))
            }
            other => return Err(NotRead::Refused(format!("Unknown section \"{}\".", first(other, 20)))),
        })
    }
}

/// Why it is not told, as a failure.
pub fn not_read(why: &NotRead) -> Report {
    let report = Report::bad(&why.to_string());
    if *why == NotRead::OnlyWindows {
        report.with("windowsOnly", true)
    } else {
        report
    }
}

impl Tool for WindowsOverview {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let section = work.args.get("section").map(|s| said(Some(s))).unwrap_or_default();
            let words = trim(work.word("filter")).to_lowercase();
            let done = self.look(&section.to_lowercase(), first(&words, 60)).await;
            Ok(done.unwrap_or_else(|why| not_read(&why)).pretty())
        })
    }
}

// ── The open windows ─────────────────────────────────────────────────────────

/// A failure that can be said: the windows were not read, which is not "none is open".
fn windows_not_read(why: &NotRead) -> String {
    Report::bad(&format!("The open windows could not be read: {why}"))
        .with("spoken", "I can't read the open windows right now, sir.")
        .line()
}

pub struct OpenApps(pub Arc<dyn Pc>);

impl Tool for OpenApps {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let all = match ask(&self.0, |pc| pc.windows()).await {
                Ok(all) => all,
                Err(why) => return Ok(windows_not_read(&why)),
            };
            let all = all.iter().map(|one| {
                Report::default()
                    .with("name", one.program.as_str())
                    .with("pid", one.process)
                    .with("windowTitle", one.title.as_str())
                    .with("hwnd", one.name())
            });
            serde_json::to_string_pretty(&all.collect::<Vec<_>>()).map_err(|e| e.to_string())
        })
    }
}

pub struct ActiveWindow(pub Arc<dyn Pc>);

impl Tool for ActiveWindow {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let one = match ask(&self.0, |pc| pc.in_front()).await {
                Ok(one) => one,
                Err(why) => return Ok(windows_not_read(&why)),
            };
            let of = |text: fn(&Window) -> &str| one.as_ref().map(text).unwrap_or_default().to_owned();
            Ok(Report::default()
                .with("title", of(|one| &one.title))
                .with("processName", of(|one| &one.program))
                .with("pid", one.as_ref().map_or(0, |one| one.process))
                .with("hwnd", one.as_ref().map(Window::name).unwrap_or_default())
                .pretty())
        })
    }
}

pub struct IsAppOpen(pub Arc<dyn Pc>);

impl Tool for IsAppOpen {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let name = work
                .args
                .get("appName")
                .map(|name| said(Some(name)))
                .unwrap_or_default();
            let name = trim(&name).to_lowercase();
            if name.is_empty() {
                return Ok("false".into());
            }
            let has = |text: &str| text.to_lowercase().contains(&name);
            Ok(match ask(&self.0, |pc| pc.windows()).await {
                Ok(all) => all.iter().any(|one| has(&one.program) || has(&one.title)).to_string(),
                Err(why) => windows_not_read(&why),
            })
        })
    }
}
