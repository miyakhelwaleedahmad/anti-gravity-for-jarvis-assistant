//! What the energy core shows for each state, and the smooth change between them.
//! The state itself always comes from outside; nothing here invents one.

use std::f32::consts::TAU;

use crate::orb::{self, Rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoreState {
    Offline,
    Ready,
    Listening,
    Understanding,
    Thinking,
    Working,
    Checking,
    Fixing,
    Speaking,
    NeedsApproval,
    Done,
    Warning,
    Error,
    Stopped,
}

impl CoreState {
    pub const ALL: [Self; 14] = [
        Self::Offline,
        Self::Ready,
        Self::Listening,
        Self::Understanding,
        Self::Thinking,
        Self::Working,
        Self::Checking,
        Self::Fixing,
        Self::Speaking,
        Self::NeedsApproval,
        Self::Done,
        Self::Warning,
        Self::Error,
        Self::Stopped,
    ];

    /// Always shown next to the core: colour alone never carries the meaning.
    pub fn words(self) -> &'static str {
        match self {
            Self::Offline => "Offline",
            Self::Ready => "Ready",
            Self::Listening => "Listening",
            Self::Understanding => "Understanding speech",
            Self::Thinking => "Thinking",
            Self::Working => "Working",
            Self::Checking => "Checking the result",
            Self::Fixing => "Fixing a step",
            Self::Speaking => "Speaking",
            Self::NeedsApproval => "Needs your approval",
            Self::Done => "Done",
            Self::Warning => "Warning",
            Self::Error => "Error",
            Self::Stopped => "Stopped",
        }
    }

    pub fn look(self) -> Look {
        let calm = Look::default();
        match self {
            Self::Offline => Look {
                ring: 0.42,
                core: 0.45,
                silk: 0.4,
                lights: 0.0,
                colour: 0.0,
                speed: 0.0,
                ..calm
            },
            Self::Ready => calm,
            Self::Listening => Look {
                ring: 1.5,
                core: 1.1,
                speed: 1.4,
                marker: Some(Marker {
                    parts: 1,
                    filled: 1.0,
                    colour: orb::CYAN,
                }),
                ..calm
            },
            Self::Understanding => Look {
                ring: 0.8,
                waves: 0.9,
                waves_inward: true,
                speed: 1.8,
                marker: Some(Marker {
                    parts: 28,
                    filled: 0.3,
                    colour: orb::CYAN,
                }),
                ..calm
            },
            Self::Thinking => Look {
                core: 1.25,
                silk: 1.6,
                ring: 0.9,
                speed: 4.0,
                ..calm
            },
            Self::Working => Look {
                runner: 1.0,
                speed: 2.0,
                ..calm
            },
            Self::Checking => Look {
                ring: 0.7,
                silk: 1.4,
                core: 1.1,
                ..calm
            },
            Self::Fixing => Look {
                tint: orb::AMBER,
                tinted: 0.45,
                runner: 0.6,
                pulse: 0.5,
                speed: 1.5,
                ..calm
            },
            Self::Speaking => Look {
                ring: 0.6,
                waves: 1.6,
                pulse: 1.0,
                core: 1.5,
                speed: 1.6,
                ..calm
            },
            Self::NeedsApproval => Look {
                tint: orb::AMBER,
                tinted: 0.88,
                lights: 0.4,
                speed: 0.3,
                marker: Some(Marker {
                    parts: 12,
                    filled: 0.55,
                    colour: orb::AMBER,
                }),
                ..calm
            },
            Self::Done => Look {
                tint: orb::TEAL,
                tinted: 0.4,
                ring: 1.25,
                marker: Some(Marker {
                    parts: 1,
                    filled: 1.0,
                    colour: orb::TEAL,
                }),
                ..calm
            },
            Self::Warning => Look {
                tint: orb::AMBER,
                tinted: 0.2,
                marker: Some(Marker {
                    parts: 2,
                    filled: 0.35,
                    colour: orb::AMBER,
                }),
                ..calm
            },
            Self::Error => Look {
                tint: orb::RED,
                tinted: 0.92,
                lights: 0.2,
                speed: 0.5,
                marker: Some(Marker {
                    parts: 3,
                    filled: 0.7,
                    colour: orb::RED,
                }),
                ..calm
            },
            Self::Stopped => Look {
                ring: 0.45,
                core: 0.6,
                silk: 0.5,
                lights: 0.2,
                speed: 0.4,
                ..calm
            },
        }
    }
}

/// The outermost line, cut into parts: the state's shape, for eyes that do not tell the colours apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub parts: u32,
    /// How much of each part is drawn, 0 to 1.
    pub filled: f32,
    pub colour: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub ring: f32,
    pub core: f32,
    pub silk: f32,
    pub lights: f32,
    /// 1 = full colour, 0 = grey.
    pub colour: f32,
    pub tint: Rgb,
    pub tinted: f32,
    pub waves: f32,
    pub waves_inward: bool,
    pub runner: f32,
    pub pulse: f32,
    /// 1 = one round of movement in `orb::PERIOD` seconds.
    pub speed: f32,
    pub marker: Option<Marker>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            ring: 1.0,
            core: 1.0,
            silk: 1.0,
            lights: 1.0,
            colour: 1.0,
            tint: [1.0; 3],
            tinted: 0.0,
            waves: 0.0,
            waves_inward: false,
            runner: 0.0,
            pulse: 0.0,
            speed: 1.0,
            marker: None,
        }
    }
}

/// Everything needed to draw one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// Slow movement, an angle from 0 to a full turn.
    pub flow: f32,
    /// Waves and the running light, also an angle.
    pub beat: f32,
    pub look: Look,
    pub marker_strength: f32,
}

/// Seconds for one wave to cross the orb.
const BEAT: f32 = 2.4;
/// How quickly a new look takes over (larger is quicker).
const CHANGE: f32 = 7.0;

#[derive(Clone, Debug)]
pub struct Core {
    state: CoreState,
    scene: Scene,
    settled: bool,
}

impl Core {
    pub fn new(state: CoreState) -> Self {
        let look = state.look();
        Self {
            state,
            scene: Scene {
                flow: 0.0,
                beat: 0.0,
                look,
                marker_strength: 1.0,
            },
            settled: true,
        }
    }

    pub fn state(&self) -> CoreState {
        self.state
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn set(&mut self, state: CoreState) {
        if self.state != state {
            self.state = state;
            self.settled = false;
            let goal = state.look();
            // Shape and direction cannot blend: the new shape fades in from nothing.
            if self.scene.look.marker != goal.marker {
                self.scene.marker_strength = 0.0;
            }
            self.scene.look.marker = goal.marker;
            self.scene.look.waves_inward = goal.waves_inward;
            // A tint that cannot be seen yet starts in the right colour; a visible one blends.
            if goal.tinted > 0.0 && self.scene.look.tinted < 0.05 {
                self.scene.look.tint = goal.tint;
            }
        }
    }

    /// Moves on by `seconds`. Without `movement` only the change of look is shown.
    pub fn advance(&mut self, seconds: f32, movement: bool) {
        // After a pause (hidden window, sleeping PC) go on from here, not with a jump.
        let dt = if seconds.is_finite() {
            seconds.clamp(0.0, 0.1)
        } else {
            0.0
        };
        if !self.settled {
            let goal = self.state.look();
            let k = 1.0 - (-dt * CHANGE).exp();
            let look = &mut self.scene.look;
            let mut largest = 0.0f32;
            let mut near = |now: &mut f32, goal: f32| {
                *now += (goal - *now) * k;
                largest = largest.max((goal - *now).abs());
            };
            near(&mut look.ring, goal.ring);
            near(&mut look.core, goal.core);
            near(&mut look.silk, goal.silk);
            near(&mut look.lights, goal.lights);
            near(&mut look.colour, goal.colour);
            near(&mut look.tinted, goal.tinted);
            near(&mut look.waves, goal.waves);
            near(&mut look.runner, goal.runner);
            near(&mut look.pulse, goal.pulse);
            near(&mut look.speed, goal.speed);
            near(&mut self.scene.marker_strength, 1.0);
            if goal.tinted > 0.0 {
                for (now, goal) in look.tint.iter_mut().zip(goal.tint) {
                    near(now, goal);
                }
            }
            if largest < 0.004 {
                self.scene.look = goal;
                self.scene.marker_strength = 1.0;
                self.settled = true;
            }
        }
        if movement {
            self.scene.flow = (self.scene.flow + dt / orb::PERIOD * TAU * self.scene.look.speed).rem_euclid(TAU);
            self.scene.beat = (self.scene.beat + dt / BEAT * TAU).rem_euclid(TAU);
        }
    }

    /// Whether the next picture would differ from this one.
    pub fn is_moving(&self, movement: bool) -> bool {
        !self.settled || (movement && self.scene.look.speed > 0.0)
    }

    /// Calm states need fewer pictures a second.
    pub fn is_calm(&self) -> bool {
        self.settled
            && matches!(
                self.state,
                CoreState::Offline
                    | CoreState::Ready
                    | CoreState::Checking
                    | CoreState::NeedsApproval
                    | CoreState::Done
                    | CoreState::Warning
                    | CoreState::Error
                    | CoreState::Stopped
            )
    }
}
