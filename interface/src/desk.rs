//! Loads the screen the owner is looking at, and hands over what they type.
//! It works on its own thread, so a slow answer never freezes the window.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::link::{Follower, read_text};
use crate::screens::Act;
use crate::views::{Page, Screen};

/// The last answer for a screen.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub page: Arc<Page>,
    text: Arc<str>,
}

/// What became of the last message or action.
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    Sending,
    /// With JARVIS's answer, when it gave one at once.
    Accepted(Option<String>),
    Refused(String),
}

enum Order {
    Say(String),
    Do(Act),
}

struct State {
    wanted: Vec<Screen>,
    pages: HashMap<Screen, Loaded>,
    sent: Option<Sent>,
    /// The last button's result, in JARVIS's words.
    done: Option<Sent>,
}

pub struct Desk {
    follower: Follower,
    wake: Arc<dyn Fn() + Send + Sync>,
    state: Arc<Mutex<State>>,
    orders: mpsc::Sender<Order>,
}

fn locked(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How often an open screen is read again. News from JARVIS reads it at once.
fn every(screen: Screen) -> Duration {
    match screen {
        Screen::Tools | Screen::Memory | Screen::Goals | Screen::Health | Screen::Models => Duration::from_secs(5),
        _ => Duration::from_secs(2),
    }
}

impl Desk {
    pub fn start(follower: Follower, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let (worker, call) = (follower.clone(), Arc::clone(&wake));
        let state = Arc::new(Mutex::new(State {
            wanted: Vec::new(),
            pages: HashMap::new(),
            sent: None,
            done: None,
        }));
        let (orders, inbox) = mpsc::channel();
        let shared = Arc::clone(&state);
        let started = std::thread::Builder::new()
            .name("jarvis-desk".into())
            .spawn(move || work(&shared, &inbox, &worker, &*call));
        if let Err(err) = started {
            locked(&state).sent = Some(Sent::Refused(format!("This window cannot load screens: {err}")));
        }
        Self {
            follower,
            wake,
            state,
            orders,
        }
    }

    /// The screens that are visible now, to be kept fresh.
    pub fn look_at(&self, screens: Vec<Screen>) {
        locked(&self.state).wanted = screens;
    }

    pub fn page(&self, screen: Screen) -> Option<Arc<Page>> {
        locked(&self.state).pages.get(&screen).map(|l| Arc::clone(&l.page))
    }

    pub fn sent(&self) -> Option<Sent> {
        locked(&self.state).sent.clone()
    }

    /// The result of the last button.
    pub fn done(&self) -> Option<Sent> {
        locked(&self.state).done.clone()
    }

    /// Forgets the last button's result, when another screen is opened.
    pub fn clear_done(&self) {
        locked(&self.state).done = None;
    }

    pub fn act(&self, act: Act) {
        locked(&self.state).done = Some(Sent::Sending);
        if self.orders.send(Order::Do(act)).is_err() {
            locked(&self.state).done = Some(Sent::Refused(
                "This window cannot send anything. Close it and open it again.".into(),
            ));
        }
    }

    pub fn urgent(&self, what: Urgent) {
        locked(&self.state).done = Some(Sent::Sending);
        let (follower, state, wake) = (self.follower.clone(), Arc::clone(&self.state), Arc::clone(&self.wake));
        let started = std::thread::Builder::new().name("jarvis-urgent".into()).spawn(move || {
            let result = match what {
                Urgent::Stop => match ask(&follower, "/api/stop", &json!({})) {
                    Sent::Accepted(_) => Sent::Accepted(Some("JARVIS was told to stop.".into())),
                    other => other,
                },
                Urgent::ShutDown => match ask(&follower, "/api/shutdown", &json!({ "sure": true })) {
                    Sent::Accepted(_) => Sent::Accepted(Some("JARVIS is shutting down.".into())),
                    other => other,
                },
            };
            locked(&state).done = Some(result);
            wake();
        });
        if let Err(err) = started {
            locked(&self.state).done = Some(Sent::Refused(format!("Could not send it: {err}")));
        }
    }

    pub fn say(&self, text: String) {
        locked(&self.state).sent = Some(Sent::Sending);
        if self.orders.send(Order::Say(text)).is_err() {
            locked(&self.state).sent = Some(Sent::Refused(
                "This window cannot send anything. Close it and open it again.".into(),
            ));
        }
    }
}

/// What must not wait behind a screen that is still loading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgent {
    /// The same as saying "stop".
    Stop,
    /// JARVIS itself, not only this window. The owner has confirmed it.
    ShutDown,
}

fn work(state: &Mutex<State>, inbox: &mpsc::Receiver<Order>, follower: &Follower, wake: &dyn Fn()) {
    let mut last: HashMap<Screen, (u64, Instant)> = HashMap::new();
    loop {
        match inbox.recv_timeout(Duration::from_millis(150)) {
            Ok(Order::Say(text)) => {
                let result = ask(follower, "/api/message", &json!({ "text": text }));
                locked(state).sent = Some(result);
                last.clear(); // show it in the conversation at once
                wake();
            }
            Ok(Order::Do(act)) => {
                let result = ask(follower, "/api/action", &act.body());
                locked(state).done = Some(result);
                last.clear();
                wake();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return, // the window is gone
        }
        let Some(live) = follower.news().live else {
            // Old data must not look like now.
            let mut s = locked(state);
            if !s.pages.is_empty() {
                s.pages.clear();
                drop(s);
                last.clear();
                wake();
            }
            continue;
        };
        let rev = live.0.rev;
        let wanted = locked(state).wanted.clone();
        for screen in wanted {
            if last
                .get(&screen)
                .is_some_and(|(r, at)| *r == rev && at.elapsed() < every(screen))
            {
                continue;
            }
            last.insert(screen, (rev, Instant::now()));
            let Some(loaded) = load(follower, screen) else { continue };
            let mut s = locked(state);
            if s.pages.get(&screen).is_none_or(|old| old.text != loaded.text) {
                s.pages.insert(screen, loaded);
                drop(s);
                wake();
            }
        }
    }
}

/// `None` when JARVIS could not be asked; the connection itself tells why.
fn load(follower: &Follower, screen: Screen) -> Option<Loaded> {
    let mut answer = follower.get(&format!("/api/view?name={}", screen.view()?))?.ok()?;
    let status = answer.status().as_u16();
    if status == 401 {
        return None; // JARVIS restarted: the follower logs in again
    }
    let text = read_text(&mut answer).ok()?;
    let page = if status == 200 {
        Page::read(screen, &text).ok()
    } else {
        None
    };
    let page =
        page.unwrap_or_else(|| Page::Unreadable("this window and JARVIS are not the same version. Update both".into()));
    Some(Loaded {
        page: Arc::new(page),
        text: text.into(),
    })
}

/// The sentence in a tool's answer. Many tools answer with fields (JSON);
/// fields without a sentence are nothing to read.
pub fn for_people(answer: &str) -> Option<String> {
    let Ok(fields) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(answer) else {
        return Some(answer.to_owned());
    };
    ["message", "error"]
        .iter()
        .find_map(|k| fields.get(*k)?.as_str().filter(|t| !t.is_empty()).map(str::to_owned))
}

/// Sends one request, once.
fn ask(follower: &Follower, path: &str, body: &serde_json::Value) -> Sent {
    let Some(result) = follower.post(path, body) else {
        return Sent::Refused("Not connected to JARVIS. Nothing was sent.".into());
    };
    let mut answer = match result {
        Ok(a) => a,
        // It may have arrived: sending it again by itself could do the work twice.
        Err(_) => return Sent::Refused("No answer from JARVIS. Look at what happened before you try again.".into()),
    };
    let good = matches!(answer.status().as_u16(), 200 | 202);
    let said = read_text(&mut answer)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| {
            ["error", "output"]
                .iter()
                .find_map(|k| v[k].as_str().filter(|t| !t.is_empty()).and_then(for_people))
        });
    if good {
        Sent::Accepted(said)
    } else {
        Sent::Refused(said.unwrap_or_else(|| "JARVIS refused it.".into()))
    }
}
