//! The microphone, sentence by sentence.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use jarvis_voice::ears::Opens;
use jarvis_voice::phrases::Phrases;

/// As JARVIS would wait for a call (`JARVIS_WW_PAUSE_THRESHOLD` and `_PHRASE_TIME_LIMIT`).
const PAUSE: Duration = Duration::from_millis(1_200);
const LONGEST: Duration = Duration::from_secs(8);
const ROOM: Duration = Duration::from_secs(3);
/// The click of the Enter key is no word.
const KEY: Duration = Duration::from_millis(400);

type Sounds = Receiver<Result<Vec<i16>, String>>;

/// It is off as soon as this is dropped.
pub struct Hearing {
    sounds: Sounds,
    phrases: Phrases,
}

impl Hearing {
    /// The microphone has a thread of its own: writing down takes a second or more, and Windows
    /// keeps the sound of that time for nobody.
    pub fn begin(opens: impl Opens + 'static) -> Result<Self, String> {
        let (to, sounds) = channel();
        std::thread::spawn(move || {
            let microphone = match opens.open() {
                Ok(microphone) => microphone,
                Err(why) => return drop(to.send(Err(format!("the microphone does not open: {why}")))),
            };
            while to.send(microphone.hear()).is_ok() {}
        });
        let mut hearing = Self {
            sounds,
            phrases: Phrases::new(PAUSE, LONGEST),
        };
        // Whether there is one is told before anybody is asked to speak.
        hearing.next()?;
        Ok(hearing)
    }

    fn next(&mut self) -> Result<Vec<Vec<i16>>, String> {
        let sound = self.sounds.recv().map_err(|_| "the microphone ended")?;
        Ok(self.phrases.take(&sound?))
    }

    fn for_a_time(&mut self, time: Duration) -> Result<(), String> {
        let begun = Instant::now();
        while begun.elapsed() < time {
            self.next()?;
        }
        Ok(())
    }

    pub fn learn_the_room(&mut self) -> Result<(), String> {
        self.for_a_time(ROOM)
    }

    pub fn room(&self) -> f64 {
        self.phrases.room()
    }

    /// Forgets what came before a sentence is asked for. It is done before the wait, not after it: who
    /// speaks at once would not be heard otherwise, and that would look like a missed name.
    pub fn settle(&mut self) -> Result<(), String> {
        self.throw_away()?;
        self.phrases.cut();
        self.for_a_time(KEY)
    }

    /// What was heard meanwhile only tells how loud the room is.
    pub fn throw_away(&mut self) -> Result<(), String> {
        loop {
            match self.sounds.try_recv() {
                Ok(sound) => drop(self.phrases.take(&sound?)),
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err("the microphone ended".into()),
            }
        }
    }

    /// The next sentence, when somebody begins one within the time.
    pub fn sentence(&mut self, within: Duration) -> Result<Option<Vec<i16>>, String> {
        let begun = Instant::now();
        while begun.elapsed() < within || self.phrases.is_speaking() {
            if let Some(sound) = self.next()?.into_iter().next() {
                return Ok(Some(sound));
            }
        }
        Ok(None)
    }
}
