//! "Jarvis, stop" while JARVIS speaks (VOICE-006). The program for the wake word
//! closes its microphone then, so that JARVIS does not answer itself. Here Windows'
//! own small recogniser listens instead, only while JARVIS is heard, and only for
//! these few phrases; JARVIS's own voice is taken out of the sound before. `JARVIS_STOP_WORD=on`; it is off until the owner has tried it.

use std::cell::RefCell;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_pc::microphone::{Microphone, RATE, Without};
use jarvis_pc::stopword::{Found, find};

/// JARVIS never says one of them itself.
pub const PHRASES: [&str; 3] = ["Jarvis stop", "stop Jarvis", "Jarvis be quiet"];
/// Between two looks at whether JARVIS speaks.
const LOOK: Duration = Duration::from_millis(100);

/// Listens for the phrases. It stays on one thread.
pub trait Listens {
    /// Takes the microphone, or gives it back.
    ///
    /// # Errors
    /// There is none.
    fn listen(&self, on: bool) -> Result<(), String>;
    /// Waits for a moment: whether one of them was said for sure.
    ///
    /// # Errors
    /// The recogniser broke.
    fn hears(&self) -> Result<bool, String>;
}

/// So long a piece is looked at, a new one each time after `STEP`: the order takes
/// about a second, and must be whole in one of them.
const PIECE: usize = RATE as usize * 14 / 10;
const STEP: Duration = Duration::from_millis(300);

/// Whether it was the order. The recogniser knows nothing else, so it finds the order
/// now and then in JARVIS's own words too, but then it is not sure of every word.
#[must_use]
pub fn is_order(found: Option<Found>) -> bool {
    found.is_some_and(|found| found.weakest >= 0 && found.engine >= 0.8)
}

/// The last moments of a sound that goes on.
#[derive(Default)]
pub struct Last(Vec<i16>);

impl Last {
    /// Puts more to it, and gives the piece to look at.
    pub fn and(&mut self, more: &[i16]) -> &[i16] {
        self.0.extend_from_slice(more);
        let old = self.0.len().saturating_sub(PIECE);
        self.0.drain(..old);
        &self.0
    }
}

/// The microphone without JARVIS's own voice, and Windows' recogniser.
#[derive(Default)]
struct Windows {
    microphone: RefCell<Option<Microphone>>,
    last: RefCell<Last>,
}

impl Listens for Windows {
    fn listen(&self, on: bool) -> Result<(), String> {
        // What was heard at the end belongs to a speech that is over.
        self.last.take();
        let microphone = on.then(|| Microphone::open(Without::Echo)).transpose();
        *self.microphone.borrow_mut() = microphone.map_err(|why| why.to_string())?;
        Ok(())
    }

    fn hears(&self) -> Result<bool, String> {
        let microphone = self.microphone.borrow();
        let microphone = microphone.as_ref().ok_or("the microphone is closed")?;
        let new = microphone.hear(STEP).map_err(|why| why.to_string())?;
        if new.is_empty() {
            return Ok(false);
        }
        let found = find(&PHRASES, self.last.borrow_mut().and(&new)).map_err(|why| why.to_string())?;
        if let (Some(found), false) = (found, is_order(found)) {
            tracing::debug!("something like \"Jarvis, stop\", and not sure enough: {found:?}");
        }
        Ok(is_order(found))
    }
}

/// The microphone and the recogniser of this PC.
///
/// # Errors
/// Windows has none for its language.
pub fn here() -> Result<Box<dyn Listens>, String> {
    find(&PHRASES, &[0; PIECE]).map_err(|why| why.to_string())?;
    Ok(Box::new(Windows::default()))
}

pub fn is_wanted(settings: &Settings) -> bool {
    settings.is_on("JARVIS_STOP_WORD")
}

type Made = Box<dyn FnOnce() -> Result<Box<dyn Listens>, String> + Send>;

/// Listens on a thread of its own until JARVIS stops. `speaks`: whether JARVIS is
/// heard now. `stopped`: what is done when the owner said it.
///
/// # Errors
/// The thread could not begin.
pub fn listen(
    make: Made,
    speaks: Arc<dyn Fn() -> bool + Send + Sync>,
    stopped: Arc<dyn Fn() + Send + Sync>,
    stop: Stop,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("stop-word".into()).spawn(move || {
        let listener = match make() {
            Ok(listener) => listener,
            Err(why) => {
                tracing::warn!("\"Jarvis, stop\" is not heard while JARVIS speaks: {why}");
                return;
            }
        };
        tracing::info!("\"Jarvis, stop\" is heard while JARVIS speaks (Windows' recogniser)");
        while !stop.is_stopped() {
            if !speaks() {
                sleep(LOOK);
                continue;
            }
            if let Err(why) = while_it_speaks(&*listener, &*speaks, &*stopped, &stop) {
                tracing::warn!("\"Jarvis, stop\" is not heard any more: {why}");
                return;
            }
        }
    })
}

fn while_it_speaks(
    listener: &dyn Listens,
    speaks: &dyn Fn() -> bool,
    stopped: &dyn Fn(),
    stop: &Stop,
) -> Result<(), String> {
    listener.listen(true)?;
    let mut heard = Ok(false);
    while speaks() && !stop.is_stopped() && heard == Ok(false) {
        heard = listener.hears();
    }
    // The microphone goes back whatever happened.
    listener.listen(false)?;
    if heard? {
        tracing::info!("the owner said stop while JARVIS spoke");
        stopped();
        // The answer to it ("Stopped, sir.") is a new speech.
        while speaks() && !stop.is_stopped() {
            sleep(LOOK);
        }
    }
    Ok(())
}
