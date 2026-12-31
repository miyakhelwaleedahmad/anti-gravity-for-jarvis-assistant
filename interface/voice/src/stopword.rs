//! "Jarvis, stop" while JARVIS speaks (VOICE-006). The program for the wake word
//! closes its microphone then, so that JARVIS does not answer itself. Here Windows'
//! own small recogniser listens instead, only while JARVIS is heard, and only for
//! these few phrases. `JARVIS_STOP_WORD=on`; it is off until the owner has tried it.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;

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

struct Windows(jarvis_pc::stopword::Listener);

impl Listens for Windows {
    fn listen(&self, on: bool) -> Result<(), String> {
        self.0.listen(on).map_err(|why| why.to_string())
    }

    fn hears(&self) -> Result<bool, String> {
        use jarvis_pc::stopword::Came;
        let came = self.0.wait(200).map_err(|why| why.to_string())?;
        if matches!(came, Came::Phrase { sure: false, .. }) {
            tracing::debug!("something like \"Jarvis, stop\", and not sure enough");
        }
        Ok(matches!(came, Came::Phrase { sure: true, .. }))
    }
}

/// The recogniser of this PC.
///
/// # Errors
/// Windows has none for its language, or there is no microphone.
pub fn here() -> Result<Box<dyn Listens>, String> {
    let listener = jarvis_pc::stopword::Listener::new(&PHRASES, jarvis_pc::stopword::Against::Nothing, None)
        .map_err(|why| why.to_string())?;
    Ok(Box::new(Windows(listener)))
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
