//! Loads the screen the owner is looking at, and hands over what they type.
//! It works on its own thread, so a slow answer never freezes the window.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::link::{Follower, read_text};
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
    Accepted,
    Refused(String),
}

enum Order {
    Say(String),
}

struct State {
    wanted: Option<Screen>,
    pages: HashMap<Screen, Loaded>,
    sent: Option<Sent>,
}

pub struct Desk {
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
    pub fn start(follower: Follower, wake: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State {
            wanted: None,
            pages: HashMap::new(),
            sent: None,
        }));
        let (orders, inbox) = mpsc::channel();
        let shared = Arc::clone(&state);
        let started = std::thread::Builder::new()
            .name("jarvis-desk".into())
            .spawn(move || work(&shared, &inbox, &follower, &wake));
        if let Err(err) = started {
            locked(&state).sent = Some(Sent::Refused(format!("This window cannot load screens: {err}")));
        }
        Self { state, orders }
    }

    /// The screen to keep fresh; `None` while the window is not visible.
    pub fn look_at(&self, screen: Option<Screen>) {
        locked(&self.state).wanted = screen;
    }

    pub fn page(&self, screen: Screen) -> Option<Arc<Page>> {
        locked(&self.state).pages.get(&screen).map(|l| Arc::clone(&l.page))
    }

    pub fn sent(&self) -> Option<Sent> {
        locked(&self.state).sent.clone()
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

fn work(state: &Mutex<State>, inbox: &mpsc::Receiver<Order>, follower: &Follower, wake: &dyn Fn()) {
    let mut last: Option<(Screen, u64, Instant)> = None;
    loop {
        match inbox.recv_timeout(Duration::from_millis(150)) {
            Ok(Order::Say(text)) => {
                let result = say(follower, &text);
                locked(state).sent = Some(result);
                last = None; // show it in the conversation at once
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
                last = None;
                wake();
            }
            continue;
        };
        let rev = live.0.rev;
        let Some(screen) = locked(state).wanted else { continue };
        let fresh = last.is_some_and(|(s, r, at)| s == screen && r == rev && at.elapsed() < every(screen));
        if fresh {
            continue;
        }
        last = Some((screen, rev, Instant::now()));
        if let Some(loaded) = load(follower, screen) {
            let mut s = locked(state);
            let same = s.pages.get(&screen).is_some_and(|old| old.text == loaded.text);
            if !same {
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

fn say(follower: &Follower, text: &str) -> Sent {
    let Some(result) = follower.post("/api/message", &json!({ "text": text })) else {
        return Sent::Refused("Not connected to JARVIS. The message was not sent.".into());
    };
    let mut answer = match result {
        Ok(a) => a,
        // It may have arrived: sending it again by itself could do the work twice.
        Err(_) => {
            return Sent::Refused("No answer from JARVIS. Look at the conversation before you send it again.".into());
        }
    };
    if answer.status().as_u16() == 202 {
        return Sent::Accepted;
    }
    let reason = read_text(&mut answer)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["error"].as_str().map(str::to_owned));
    Sent::Refused(reason.unwrap_or_else(|| "JARVIS refused the message.".into()))
}
