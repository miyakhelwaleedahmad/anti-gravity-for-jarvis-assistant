//! The connection to JARVIS: its Control Center on this PC (127.0.0.1), behind
//! its login. The login token is read from JARVIS's own file, kept in memory
//! only, and never shown, logged or saved.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jarvis_link::http::{self, Lost};
use jarvis_link::place;
use serde::Deserialize;

use crate::live::{FEED_VERSION, Live};

pub(crate) use jarvis_link::http::{Answer, read_text};
pub use jarvis_link::place::{Place, find_folder, is_jarvis_folder, port, usual_places};

/// How long JARVIS holds a question open when nothing changes.
const HOLD: Duration = Duration::from_secs(8);
/// JARVIS is taken for silent when even that answer does not come.
const SILENT: Duration = Duration::from_secs(14);
/// Five wrong tokens a minute lock the login; this stays well below.
const AFTER_WRONG_TOKEN: Duration = Duration::from_secs(25);

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Starting,
    NoFolder,
    /// The folder is known, but the Control Center never ran there.
    NoToken,
    NotRunning,
    WrongToken,
    TooManyLogins,
    /// Something answers, but not in a way this program understands.
    OtherVersion,
    Silent,
    Trouble(String),
    Connected,
}

impl Link {
    pub fn words(&self) -> &'static str {
        match self {
            Self::Starting => "Looking for JARVIS",
            Self::Connected => "Connected to JARVIS",
            Self::Silent => "JARVIS is not answering",
            _ => "Not connected to JARVIS",
        }
    }

    /// What is wrong and what the owner can do.
    pub fn help(&self) -> Option<String> {
        Some(match self {
            Self::Starting | Self::Connected => return None,
            Self::NoFolder => "I cannot find the JARVIS folder. Type where it is, for example W:\\my folder\\jarvis.".into(),
            Self::NoToken | Self::NotRunning => "JARVIS is not running, or its Control Center is off. Start JARVIS as \
                usual. If it is already running, add the line JARVIS_CONTROL_CENTER=1 to its .env file and start JARVIS again."
                .into(),
            Self::WrongToken => "JARVIS refused the login. Check that this is the right JARVIS folder. If you set \
                JARVIS_CONTROL_CENTER_TOKEN in the .env file, remove that line and start JARVIS again."
                .into(),
            Self::TooManyLogins => "Too many logins failed. I will try again in a minute.".into(),
            Self::OtherVersion => "This window and JARVIS are not the same version. Update both.".into(),
            Self::Silent => "JARVIS is running but busy or stuck. I keep trying.".into(),
            Self::Trouble(what) => format!("The connection failed: {what}. I keep trying."),
        })
    }
}

/// The newest news, shared with the windows.
#[derive(Clone, Debug)]
pub struct News {
    pub link: Link,
    pub live: Option<(Live, Instant)>,
}

#[derive(Clone)]
pub struct Follower {
    news: Arc<Mutex<News>>,
    place: Arc<Mutex<Place>>,
    /// The login, for the second worker; `None` while not connected.
    access: Arc<Mutex<Option<Access>>>,
}

/// A login to JARVIS. Its `Debug` form shows nothing of it.
#[derive(Clone)]
struct Access {
    agent: ureq::Agent,
    base: String,
    cookie: String,
    csrf: String,
}

fn locked<T: Clone>(m: &Mutex<T>) -> T {
    m.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

impl Follower {
    /// Follows JARVIS on its own thread until the program ends. `wake` is called after each change.
    pub fn start(place: Place, wake: impl Fn() + Send + 'static) -> Self {
        let me = Self {
            news: Arc::new(Mutex::new(News {
                link: Link::Starting,
                live: None,
            })),
            place: Arc::new(Mutex::new(place)),
            access: Arc::new(Mutex::new(None)),
        };
        let worker = me.clone();
        let started = std::thread::Builder::new()
            .name("jarvis-link".into())
            .spawn(move || worker.follow(&wake));
        if let Err(err) = started {
            me.tell(Link::Trouble(err.to_string()), None);
        }
        me
    }

    pub fn news(&self) -> News {
        locked(&self.news)
    }

    pub fn set_place(&self, place: Place) {
        *self.place.lock().unwrap_or_else(PoisonError::into_inner) = place;
    }

    /// Asks JARVIS with the current login; `None` while not connected.
    pub(crate) fn get(&self, path: &str) -> Option<Answer> {
        let access = locked(&self.access)?;
        Some(access.get(path))
    }

    pub(crate) fn post(&self, path: &str, body: &serde_json::Value) -> Option<Answer> {
        let access = locked(&self.access)?;
        Some(access.post(path, body))
    }

    fn set_access(&self, access: Option<Access>) {
        *self.access.lock().unwrap_or_else(PoisonError::into_inner) = access;
    }

    /// Returns whether anything changed.
    fn tell(&self, link: Link, live: Option<Live>) -> bool {
        let mut news = self.news.lock().unwrap_or_else(PoisonError::into_inner);
        let same = news.link == link && news.live.as_ref().map(|l| l.0.rev) == live.as_ref().map(|l| l.rev);
        news.link = link;
        news.live = live.map(|l| (l, Instant::now()));
        !same
    }

    fn follow(&self, wake: &dyn Fn()) {
        let mut session: Option<(Place, Session)> = None;
        let mut failures = 0u32;
        loop {
            let place = locked(&self.place);
            if session.as_ref().is_some_and(|(p, _)| *p != place) {
                session = None;
            }
            let result = match &mut session {
                Some((_, s)) => s.next(),
                None => Session::open(&place).map(|(s, live)| {
                    self.set_access(Some(s.access.clone()));
                    session = Some((place.clone(), s));
                    live
                }),
            };
            match result {
                Ok(live) => {
                    failures = 0;
                    if self.tell(Link::Connected, Some(live)) {
                        wake();
                    }
                }
                Err(Failure::LoginEnded) => {
                    // JARVIS was restarted: log in again at once.
                    session = None;
                    self.set_access(None);
                }
                Err(Failure::Link(link)) => {
                    session = None;
                    self.set_access(None);
                    failures += 1;
                    let pause = match link {
                        Link::WrongToken => AFTER_WRONG_TOKEN,
                        Link::TooManyLogins => Duration::from_secs(61),
                        _ => Duration::from_secs(u64::from(failures.min(5))),
                    };
                    if self.tell(link, None) {
                        wake();
                    }
                    self.pause(pause, &place);
                }
            }
        }
    }

    /// Waits, but not when the owner has just named another folder.
    fn pause(&self, length: Duration, place: &Place) {
        let end = Instant::now() + length;
        while Instant::now() < end && locked(&self.place) == *place {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

enum Failure {
    LoginEnded,
    Link(Link),
}

struct Session {
    access: Access,
    rev: u64,
}

#[derive(Deserialize)]
struct Login {
    #[allow(
        dead_code,
        reason = "needed for sending, from phase 4 on; its presence is checked now"
    )]
    csrf: String,
}

impl Access {
    fn get(&self, path: &str) -> Answer {
        self.agent
            .get(format!("{}{path}", self.base))
            .header("Cookie", &self.cookie)
            .call()
    }

    fn post(&self, path: &str, body: &serde_json::Value) -> Answer {
        self.agent
            .post(format!("{}{path}", self.base))
            .header("Cookie", &self.cookie)
            .header("X-CSRF-Token", &self.csrf)
            .header("Content-Type", "application/json")
            .send(body.to_string())
    }
}

impl Session {
    fn open(place: &Place) -> Result<(Self, Live), Failure> {
        let folder = place.folder.as_deref().ok_or(Failure::Link(Link::NoFolder))?;
        let data_root = std::env::var_os("JARVIS_DATA_ROOT").map(PathBuf::from);
        let data = place::data_folder(folder, data_root);
        let token = place::secret(&data, "control_center_token").ok_or(Failure::Link(Link::NoToken))?;
        let agent = http::agent(SILENT);
        let base = http::base(place.port);
        let body = serde_json::json!({ "token": token }).to_string();
        let mut answer = agent
            .post(format!("{base}/api/login"))
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| Failure::Link(link_of(&e)))?;
        match answer.status().as_u16() {
            200 => {}
            401 => return Err(Failure::Link(Link::WrongToken)),
            429 => return Err(Failure::Link(Link::TooManyLogins)),
            _ => return Err(Failure::Link(Link::OtherVersion)),
        }
        let cookie = answer
            .headers()
            .get("set-cookie")
            .and_then(|c| c.to_str().ok())
            .and_then(|c| c.split(';').next())
            .filter(|c| c.starts_with("jcc_session="))
            .map(str::to_owned)
            .ok_or(Failure::Link(Link::OtherVersion))?;
        let csrf = read_json::<Login>(&mut answer)?.csrf;
        let mut session = Self {
            access: Access {
                agent,
                base,
                cookie,
                csrf,
            },
            rev: 0,
        };
        let live = session.ask(Duration::ZERO)?;
        Ok((session, live))
    }

    /// The next news, or the same again when nothing happened for a while.
    fn next(&mut self) -> Result<Live, Failure> {
        self.ask(HOLD)
    }

    fn ask(&mut self, hold: Duration) -> Result<Live, Failure> {
        let path = format!("/api/live?after={}&wait={}", self.rev, hold.as_millis());
        let mut answer = self.access.get(&path).map_err(|e| Failure::Link(link_of(&e)))?;
        match answer.status().as_u16() {
            200 => {}
            401 => return Err(Failure::LoginEnded),
            429 => return Err(Failure::Link(Link::Trouble("too many JARVIS windows are open".into()))),
            _ => return Err(Failure::Link(Link::OtherVersion)),
        }
        let live: Live = read_json(&mut answer)?;
        if live.v != FEED_VERSION {
            return Err(Failure::Link(Link::OtherVersion));
        }
        self.rev = live.rev;
        Ok(live)
    }
}

fn read_json<T: serde::de::DeserializeOwned>(answer: &mut ureq::http::Response<ureq::Body>) -> Result<T, Failure> {
    let text = read_text(answer).map_err(|e| Failure::Link(link_of(&e)))?;
    serde_json::from_str(&text).map_err(|_| Failure::Link(Link::OtherVersion))
}

fn link_of(err: &ureq::Error) -> Link {
    match http::lost(err) {
        Lost::NotRunning => Link::NotRunning,
        Lost::Silent => Link::Silent,
        Lost::Trouble(what) => Link::Trouble(what),
    }
}
