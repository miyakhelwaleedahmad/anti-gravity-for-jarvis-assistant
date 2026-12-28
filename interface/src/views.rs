//! The data of each screen, as JARVIS sends it (system/interfaceViews.ts).
//! What JARVIS does not know is `None` and is shown as unknown.

use serde::Deserialize;

macro_rules! data {
    ($($(#[$note:meta])* $name:ident { $($(#[$extra:meta])* $field:ident : $kind:ty),* $(,)? })*) => {
        $($(#[$note])* #[derive(Clone, Debug, Default, PartialEq, Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        pub struct $name { $($(#[$extra])* pub $field: $kind),* })*
    };
}

/// Milliseconds since 1970, as JARVIS counts.
pub type At = u64;

data! {
    Permission { level: u8, full_control_seconds_left: Option<u64> }
    Step {
        id: String, tool: String, description: String, status: String, retries: u32, max_retries: u32,
        started_at: Option<At>, ended_at: Option<At>, error: Option<String>, checked: Option<String>,
    }
    Task { id: String, goal: String, status: String, started_at: At, ended_at: Option<At>, steps: Vec<Step> }
    GoalCount { open: u32, waiting: u32 }
    AgentCount { active: u32, running: u32, waiting: u32, starting: u32, limit: u32 }
    System { status: String, at: At }
    Model { status: String, detail: String, provider: String, name: String, fast: String, key_set: bool }
    Notice { id: String, at: At, severity: String, from: String, message: String }
    NowFact {
        what: String, value: String, since: Option<At>, at: At, source: String, guessed: bool, old: bool,
    }
    OpenGoal { title: String, status: String, due: Option<At>, next_run: Option<At>, waiting_for: Option<String> }
    Now { facts: Vec<NowFact>, goals: Vec<OpenGoal> }
    Proven { total: u32, worked: u32, failing: u32 }
    Meters { cpu: Option<f32>, pc: Option<Ram>, tools: Option<Proven>, zone_minutes: Option<i32> }
    Overview {
        meters: Meters, now: Option<Now>,
        uptime_seconds: u64, permission: Permission, task: Option<Task>, goals: Option<GoalCount>, agents: AgentCount,
        system: Option<System>, model: Model, alerts: Vec<Notice>,
    }
    Message { id: String, from: String, at: At, text: String }
    Conversation { messages: Vec<Message> }
    VoiceService { name: String, connected: bool }
    Engines { hearing: Option<String>, speaking: Option<String>, hearing_planned: String, speaking_planned: String }
    Speech { outcome: String, detail: String, at: At }
    Pipeline { name: String, state: String, detail: String, failures_in_row: u32 }
    Voice {
        state: String, speaking: bool, services: Vec<VoiceService>, engines: Engines, last_speech: Option<Speech>,
        follow_up_seconds: u32, pipelines: Vec<Pipeline>,
    }
    Call { at: At, tool: String, ok: bool, ms: f64, error: Option<String> }
    Tasks { tasks: Vec<Task>, calls: Vec<Call> }
    Specialist { role: String, name: String, about: String }
    Agent {
        id: String, name: String, role: String, status: String, depth: u32, task: Option<String>, progress: Option<String>,
    }
    AgentEvent { id: String, at: At, #[serde(rename = "type")] kind: String, agent: Option<String> }
    Agents { counts: AgentCount, roster: Vec<Specialist>, agents: Vec<Agent>, events: Vec<AgentEvent> }
    Tool {
        name: String, about: String, risk: Option<u8>, calls: u32, failures: u32, average_ms: Option<f64>, failing: bool,
        last_error: Option<String>, ever_ok: Option<u64>, ever_failed: Option<u64>, proof: Option<String>,
    }
    Tools { tools: Vec<Tool> }
    Chrome { running: Option<bool>, note: Option<String> }
    Obscura { running: bool }
    Browser { chrome: Chrome, obscura: Obscura, calls: Vec<Call> }
    Action {
        at: Option<At>, action: String, target: String, request: String, risk: String, allowed: bool, result: String,
        error: Option<String>,
    }
    Seen {
        app: Option<String>, private: bool, owner: String, full_screen: bool, app_since: Option<At>,
        owner_since: Option<At>, at: At,
    }
    Pc { permission: Permission, seen: Option<Seen>, actions: Vec<Action> }
    Fact { id: String, text: String, source: String, at: At, importance: f64, confidence: f64 }
    Memory { facts: Vec<Fact>, fact_count: u32, recent_messages: u32 }
    Progress { percent: f32, note: String }
    GoalTask { title: String, status: String, by: String, attempts: u32 }
    Goal {
        id: String, kind: String, title: String, objective: Option<String>, status: String, progress: Option<Progress>,
        waiting_for: Option<String>, blocked: Option<String>, next_run_at: Option<At>, due_at: Option<At>, updated_at: At,
        outcome: Option<String>, tasks: Vec<GoalTask>,
    }
    Goals { goals: Vec<Goal> }
    Service { name: String, status: String, ms: Option<f64>, detail: Option<String> }
    Issue {
        id: String, status: String, severity: String, part: String, summary: String, times: u32, last_seen: Option<At>,
    }
    Repair { at: At, before: u32, after: u32, result: String }
    Improvement {
        id: String, why: String, part: String, summary: String, times: u32, can_try: bool, repair: Option<Repair>,
    }
    Sample { at: At, cpu: f32, memory_mb: f32, delay_ms: f32 }
    Ram { free_mb: f32, total_mb: f32 }
    KnownPart { name: String, standing: String }
    Mind {
        at: At, parts: Vec<KnownPart>, total: u32, worked: u32, never_tried: u32, off: u32, failing: Vec<String>,
    }
    Health {
        checked_at: Option<At>, overall: Option<String>, services: Vec<Service>, pipelines: Vec<Pipeline>,
        mind: Option<Mind>, issues: Vec<Issue>, improve: Option<Vec<Improvement>>, history: Vec<Sample>, pc: Option<Ram>,
    }
    Decision { id: String, at: At, action: String, target: String, risk: u8, approved: bool, by: String }
    Approvals { decisions: Vec<Decision> }
    FirstWord { id: String, kind: String, at: At, spoken: bool, verdict: Option<String>, text: Option<String> }
    SpeakFirst { mode: String, since: At, trial_over: bool, today: u32, words: Vec<FirstWord> }
    Notifications { first: Option<SpeakFirst>, alerts: Vec<Notice> }
    Entry { at: At, kind: String, what: String, ok: Option<bool>, detail: Option<String> }
    Activity { entries: Vec<Entry> }
    Fallback { at: At, from: String, to: String, reason: String }
    ChosenModel { name: String, model: String, chosen: Option<String>, unavailable: Option<String> }
    ModelCall {
        at: Option<At>, #[serde(rename = "use")] purpose: String, provider: String, model: String, ok: bool, ms: f64,
        words_in: Option<u64>, words_out: Option<u64>, cost_usd: Option<f64>, error: Option<String>,
    }
    Models { status: Model, fallback: Option<Fallback>, specialists: Vec<ChosenModel>, calls: Vec<ModelCall> }
}

/// The screens, in the order of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    Overview,
    Conversation,
    Voice,
    Camera,
    Tasks,
    Agents,
    Tools,
    Browser,
    Pc,
    Memory,
    Goals,
    Health,
    Approvals,
    Activity,
    Notifications,
    Models,
    Settings,
}

impl Screen {
    pub const ALL: [Self; 17] = [
        Self::Overview,
        Self::Conversation,
        Self::Voice,
        Self::Camera,
        Self::Tasks,
        Self::Agents,
        Self::Tools,
        Self::Browser,
        Self::Pc,
        Self::Memory,
        Self::Goals,
        Self::Health,
        Self::Approvals,
        Self::Activity,
        Self::Notifications,
        Self::Models,
        Self::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Conversation => "Conversation",
            Self::Voice => "Voice",
            Self::Camera => "Camera",
            Self::Tasks => "Tasks",
            Self::Agents => "Agents",
            Self::Tools => "Tools and skills",
            Self::Browser => "Browser",
            Self::Pc => "PC control",
            Self::Memory => "Memory",
            Self::Goals => "Goals and projects",
            Self::Health => "System health",
            Self::Approvals => "Approvals",
            Self::Activity => "Activity",
            Self::Notifications => "Notifications",
            Self::Models => "AI models",
            Self::Settings => "Settings",
        }
    }

    /// The name JARVIS knows the screen by; `None` when it needs nothing from JARVIS.
    pub fn view(self) -> Option<&'static str> {
        Some(match self {
            Self::Overview => "overview",
            Self::Conversation => "conversation",
            Self::Voice => "voice",
            Self::Tasks => "tasks",
            Self::Agents => "agents",
            Self::Tools => "tools",
            Self::Browser => "browser",
            Self::Pc => "pc",
            Self::Memory => "memory",
            Self::Goals => "goals",
            Self::Health => "health",
            Self::Approvals => "approvals",
            Self::Activity => "activity",
            Self::Notifications => "notifications",
            Self::Models => "models",
            Self::Camera | Self::Settings => return None,
        })
    }
}

/// One screen's data.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Overview(Box<Overview>),
    Conversation(Conversation),
    Voice(Voice),
    Tasks(Tasks),
    Agents(Agents),
    Tools(Tools),
    Browser(Browser),
    Pc(Pc),
    Memory(Memory),
    Goals(Goals),
    Health(Health),
    Approvals(Approvals),
    Activity(Activity),
    Notifications(Notifications),
    Models(Models),
    /// JARVIS answered, but could not read this screen, and why.
    Unreadable(String),
}

#[derive(Deserialize)]
struct Answer {
    ok: bool,
    #[serde(default)]
    data: serde_json::Value,
    #[serde(default)]
    reason: String,
}

impl Page {
    /// Reads JARVIS's answer for `screen`.
    pub fn read(screen: Screen, text: &str) -> Result<Self, serde_json::Error> {
        use serde_json::from_value as v;
        let answer: Answer = serde_json::from_str(text)?;
        if !answer.ok {
            return Ok(Self::Unreadable(answer.reason));
        }
        let d = answer.data;
        Ok(match screen {
            Screen::Overview => Self::Overview(v(d)?),
            Screen::Conversation => Self::Conversation(v(d)?),
            Screen::Voice => Self::Voice(v(d)?),
            Screen::Tasks => Self::Tasks(v(d)?),
            Screen::Agents => Self::Agents(v(d)?),
            Screen::Tools => Self::Tools(v(d)?),
            Screen::Browser => Self::Browser(v(d)?),
            Screen::Pc => Self::Pc(v(d)?),
            Screen::Memory => Self::Memory(v(d)?),
            Screen::Goals => Self::Goals(v(d)?),
            Screen::Health => Self::Health(v(d)?),
            Screen::Approvals => Self::Approvals(v(d)?),
            Screen::Activity => Self::Activity(v(d)?),
            Screen::Notifications => Self::Notifications(v(d)?),
            Screen::Models => Self::Models(v(d)?),
            Screen::Camera | Screen::Settings => Self::Unreadable("this screen needs nothing from JARVIS".into()),
        })
    }
}
