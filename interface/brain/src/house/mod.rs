//! JARVIS as a whole: every part, and the few lines that let one ask another
//! (`jarvis.ts`). A part says in a small promise what it needs; `House` keeps
//! the promises. Nothing is decided here.

mod aloud;
mod begin;
mod console;
mod errors;
mod knows;
mod phone;
pub mod rounds;
mod tells;
mod views;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use aloud::Aloud;
pub use begin::build;
use jarvis_agents::Crew;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::request::Requests;
use jarvis_door::layer::Layer;
use jarvis_door::live::Live;
use jarvis_goals::{Book, Runner};
use jarvis_guard::Guard;
use jarvis_hands::all::Hands;
use jarvis_health::Time;
use jarvis_health::first::FirstWords;
use jarvis_health::hand::Checks;
use jarvis_health::improve::Improvements;
use jarvis_health::ledger::Ledger;
use jarvis_health::now::World;
use jarvis_health::own::Own;
use jarvis_health::problems::Problems;
use jarvis_memory::keeper::Keeper;
use jarvis_models::router::Router;
use jarvis_tools::Registry;
use jarvis_voice::ear::Way;
use jarvis_voice::line::Line;
use jarvis_voice::mouth::Mouth;
use jarvis_voice::programs::Programs;
use jiff::tz::TimeZone;

/// The parts that are there from the beginning.
pub struct House {
    pub settings: Settings,
    /// JARVIS's folder.
    pub jarvis: PathBuf,
    pub data: PathBuf,
    pub now: Time,
    pub zone: TimeZone,
    pub begun: std::time::Instant,
    pub line: Arc<Line>,
    pub mouth: Arc<Mouth>,
    pub aloud: Aloud,
    pub router: Arc<Router>,
    pub ledger: Arc<Ledger>,
    pub problems: Arc<Problems>,
    /// The end of JARVIS.
    pub stop: Stop,
    rest: OnceLock<Rest>,
}

/// The parts that ask the house, and so come after it.
struct Rest {
    guard: Arc<Guard>,
    own: Arc<Own>,
    checks: Arc<Checks>,
    keeper: Arc<Keeper>,
    crew: Arc<Crew>,
    book: Arc<Book>,
    runner: Arc<Runner>,
    improve: Arc<Improvements>,
    /// The search by meaning.
    meaning: Arc<jarvis_memory::meaning::own::Own>,
    propose: Arc<jarvis_repair::hand::Propose>,
    first: Arc<FirstWords>,
    world: World,
    registry: Arc<Registry>,
    /// Without the registry, which is on its own.
    hands: Held,
    requests: Arc<Requests>,
    way: Way,
    layer: Arc<Layer>,
    live: Arc<Live>,
    /// Set when the door for the phone is open.
    phones: OnceLock<Arc<jarvis_door::phone::Phones>>,
    programs: OnceLock<Programs>,
    /// The processor, every ten seconds, for the window.
    loads: std::sync::Mutex<std::collections::VecDeque<views::Load>>,
    /// As they were measured with the last of these.
    disks: std::sync::Mutex<Vec<jarvis_pc::machine::Disk>>,
}

/// What is left of the hands when the registry has its place.
struct Held {
    browser: Arc<jarvis_hands::browser::Browser>,
    servers: Arc<jarvis_hands::servers::Servers>,
    obscura: Arc<jarvis_hands::obscura::process::Process>,
    selection: Arc<jarvis_models::selection::Selection>,
    eyes: Arc<jarvis_hands::eyes::Eyes>,
    choice: Arc<jarvis_hands::browser::choice::Choice>,
    glance: Arc<jarvis_hands::glance::Glance>,
}

impl Held {
    fn of(hands: Hands) -> (Self, Arc<Registry>) {
        let held = Self {
            browser: hands.browser,
            servers: hands.servers,
            obscura: hands.obscura,
            selection: hands.selection,
            eyes: hands.eyes,
            choice: hands.choice,
            glance: hands.glance,
        };
        (held, Arc::new(hands.registry))
    }
}

impl House {
    /// `None`: JARVIS is still being put together.
    fn rest(&self) -> Option<&Rest> {
        self.rest.get()
    }

    /// Nobody speaks, and no request is worked on.
    fn is_quiet(&self) -> bool {
        use jarvis_core::request::states::State;
        let is_idle = self.rest().is_none_or(|rest| rest.requests.states.now() == State::Idle);
        is_idle && !self.mouth.is_open()
    }

    /// The owner may be spoken to. Without the self-aware layer nobody sees whether.
    fn is_a_good_moment(&self) -> bool {
        let scene = self.rest().and_then(|rest| rest.layer.scene());
        scene.is_none_or(|scene| scene.is_a_good_moment())
    }

    /// Says what waits, until JARVIS ends.
    async fn say_what_waits(&self) {
        const LOOK: Duration = Duration::from_millis(500);
        while !self.stop.is_stopped() {
            if let Some(text) = self.aloud.next(self.is_a_good_moment(), self.is_quiet()) {
                self.mouth.speak(&text, false);
            }
            let wait = async {
                if self.aloud.is_waiting() {
                    tokio::time::sleep(LOOK).await;
                } else {
                    self.aloud.news.notified().await;
                }
            };
            if self.stop.unless(wait).await.is_err() {
                return;
            }
        }
    }
}
