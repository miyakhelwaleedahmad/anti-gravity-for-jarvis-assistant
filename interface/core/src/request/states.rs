//! What JARVIS is doing right now (`core/agentStateMachine.ts`). The window
//! shows it, and it decides what a new sentence does. A move that is not
//! allowed is refused and written down; it breaks nothing.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use jarvis_base::events::{Event, Events};
use jarvis_base::time::now_ms;

/// Moves that are remembered, for the window.
const KEPT: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Listening,
    ProcessingStt,
    Speaking,
    Interrupted,
    Planning,
    Executing,
    Observing,
    Reflecting,
    Repairing,
}

use State::{
    Executing, Idle, Interrupted, Listening, Observing, Planning, ProcessingStt, Reflecting, Repairing, Speaking,
};

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Idle => "IDLE",
            Listening => "LISTENING",
            ProcessingStt => "PROCESSING_STT",
            Speaking => "SPEAKING",
            Interrupted => "INTERRUPTED",
            Planning => "PLANNING",
            Executing => "EXECUTING",
            Observing => "OBSERVING",
            Reflecting => "REFLECTING",
            Repairing => "REPAIRING",
        }
    }

    fn leads_to(self) -> &'static [Self] {
        match self {
            Idle => &[Listening, Planning, Speaking, ProcessingStt],
            Listening => &[ProcessingStt, Interrupted, Idle],
            ProcessingStt => &[Planning, Interrupted, Idle],
            Planning => &[Executing, Interrupted, Idle, Speaking],
            Executing => &[Observing, Interrupted],
            Observing => &[Reflecting, Interrupted],
            Reflecting => &[Repairing, Speaking, Idle],
            Repairing => &[Executing, Planning, Idle],
            Speaking => &[Idle, Interrupted],
            Interrupted => &[Idle, Speaking, Listening, ProcessingStt],
        }
    }
}

pub struct States {
    now: Mutex<State>,
    /// The last moves and when they were, in milliseconds since 1970.
    moves: Mutex<VecDeque<(State, u64)>>,
    events: Events,
}

impl States {
    pub fn new(events: Events) -> Self {
        Self {
            now: Mutex::default(),
            moves: Mutex::default(),
            events,
        }
    }

    /// The last moves, the newest at the end.
    pub fn moves(&self) -> Vec<(State, u64)> {
        let moves = self.moves.lock().unwrap_or_else(PoisonError::into_inner);
        moves.iter().copied().collect()
    }

    pub fn now(&self) -> State {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, allowed: impl Fn(State) -> bool, to: State) -> bool {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if *now == to {
            return true;
        }
        if !allowed(*now) {
            tracing::warn!("{} does not lead to {}", now.name(), to.name());
            return false;
        }
        *now = to;
        let mut moves = self.moves.lock().unwrap_or_else(PoisonError::into_inner);
        if moves.len() == KEPT {
            moves.pop_front();
        }
        moves.push_back((to, now_ms()));
        drop(moves);
        // Told while nobody else can move: listeners hear the moves in their order.
        self.events.tell(Event::State(to.name()));
        true
    }

    /// Whether JARVIS is in this state now.
    pub fn go(&self, to: State) -> bool {
        self.set(|now| now.leads_to().contains(&to), to)
    }

    /// Whatever was going on is over.
    pub fn reset(&self) {
        self.set(|_| true, Idle);
    }

    /// "Stop": possible from everything that is something.
    pub fn interrupt(&self) -> bool {
        self.set(|now| now != Idle, Interrupted)
    }

    /// To speaking, over the states that lie between.
    pub fn speak(&self) {
        let way: &[State] = match self.now() {
            Speaking | Interrupted => return,
            Executing => &[Observing, Reflecting, Speaking],
            Observing => &[Reflecting, Speaking],
            Repairing | Listening | ProcessingStt => &[Idle, Speaking],
            Idle | Planning | Reflecting => &[Speaking],
        };
        for state in way {
            self.go(*state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_move_that_leads_somewhere_is_made() {
        let states = States::new(Events::default());
        assert!(!states.go(Executing), "nothing runs without a plan");
        assert_eq!(states.now(), Idle);
        assert!(states.go(Planning) && states.go(Executing) && !states.go(Speaking));
        states.speak();
        assert_eq!(states.now(), Speaking);
        assert!(states.interrupt());
        states.speak();
        assert_eq!(states.now(), Interrupted, "after \"stop\" nothing is said");
        states.reset();
        assert!(!states.go(Reflecting) && states.now() == Idle);
    }

    #[test]
    fn every_way_to_an_answer_ends_in_speaking() {
        for way in [
            &[][..],
            &[Planning],
            &[Planning, Executing],
            &[Planning, Executing, Observing],
            &[Planning, Executing, Observing, Reflecting],
            &[Planning, Executing, Observing, Reflecting, Repairing],
            &[Listening],
            &[Listening, ProcessingStt],
        ] {
            let states = States::new(Events::default());
            assert!(way.iter().all(|state| states.go(*state)));
            states.speak();
            assert_eq!(states.now(), Speaking, "{way:?}");
        }
    }
}
