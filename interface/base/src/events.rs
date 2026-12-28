//! What happened, told to whoever wants to know. A part says that something
//! happened; it does not know who listens. So the memory does not call the
//! repair, and the guard does not call the voice.

use tokio::sync::broadcast;

/// Events that wait for a listener that is slow. Older ones are dropped and counted.
const WAITING: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The brain is ready for a request.
    Ready,
    /// The brain ends, and why.
    Ending { why: String },
    /// What JARVIS is doing: "PLANNING", "SPEAKING" …
    State(&'static str),
    /// A part works, or does not, and what is known about it.
    Health {
        part: &'static str,
        well: bool,
        note: String,
    },
}

#[derive(Clone, Debug)]
pub struct Events(broadcast::Sender<Event>);

impl Default for Events {
    fn default() -> Self {
        Self(broadcast::channel(WAITING).0)
    }
}

impl Events {
    /// Nobody listening is no mistake.
    pub fn tell(&self, event: Event) {
        let _ = self.0.send(event);
    }

    pub fn listen(&self) -> Listener {
        Listener {
            events: self.0.subscribe(),
            missed: 0,
        }
    }
}

pub struct Listener {
    events: broadcast::Receiver<Event>,
    missed: u64,
}

impl Listener {
    /// The next event, or `None` when nobody can tell anything any more.
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.events.recv().await {
                Ok(event) => return Some(event),
                Err(broadcast::error::RecvError::Lagged(missed)) => self.missed += missed,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    /// How many events this listener was too slow for.
    pub fn missed(&self) -> u64 {
        self.missed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_slow_listener_holds_up_nobody_and_knows_what_it_missed() {
        let events = Events::default();
        events.tell(Event::Ready); // nobody listens yet
        let mut slow = events.listen();
        for n in 0..300 {
            events.tell(Event::Health {
                part: "memory",
                well: true,
                note: n.to_string(),
            });
        }
        let first = slow.next().await.unwrap();
        assert_eq!(slow.missed(), 44);
        assert!(matches!(first, Event::Health { note, .. } if note == "44"));
        drop(events);
        let mut left = 0;
        while slow.next().await.is_some() {
            left += 1;
        }
        assert_eq!(left, 255);
    }
}
