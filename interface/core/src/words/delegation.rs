//! What goes to the specialists, what becomes a goal, and what JARVIS does at
//! once: decided from what the request is (`core/delegationRouting.ts`,
//! `core/agentRouting.ts`, and the choice of a specialist in
//! `core/agents/jarvisAgents.ts`).

use std::sync::LazyLock;

use jarvis_base::numbers::{number, trim};
use jarvis_base::pattern::Pattern;
use jarvis_base::{found, hits, pattern, replaced};
use serde::Serialize;

// ── The specialist ───────────────────────────────────────────────────────────

pattern!(
    /// Calculations, statistics over given numbers, log analysis: the Data agent, even when the words say "compare".
    DATA_REQUEST, r"\d\s*%|\b(calculate|compute|work out|average|mean|median|sum of|total of|percent(?:age)?|statistics|stats|standard deviation)\b|\d\s*[-+*/^%×÷]\s*\d|\b(analy[sz]e|summari[sz]e)\b.*\blogs?\b", "i");
pattern!(
    /// The specialist for a request: data for numbers and logs, verification when asked to check, research for find/compare/best questions.
    /// "Analyse these numbers: 10, 12, 15": a list of three or more numbers to analyse.
    NUMBER_LIST, r"\d+(?:\.\d+)?(?:\s*,\s*\d+(?:\.\d+)?){2,}");
pattern!(
    ANALYSE_WORDS,
    r"\b(analy[sz]e|analysis|trend|statistic\w*|growth|average|spread)\b",
    "i"
);
static BY_WORD: LazyLock<Vec<(Pattern, &str)>> = LazyLock::new(|| {
    [
        (
            r"\b(verify|validate|double[- ]check|fact[- ]check|security review|audit)\b",
            "qa_agent",
        ),
        (r"\b(test|tests|lint|type ?check|build fails?|qa)\b", "qa_agent"),
        (
            r"\b(git ?hub|pull request|\bpr\b|issues?|ci\b|commit|branch|push)\b",
            "coding_agent",
        ),
        (
            r"\b(code|function|file|refactor|bug|compile|typescript|source)\b",
            "coding_agent",
        ),
        (r"\b(tab|tabs|page|website|browser|chrome|url)\b", "browser_agent"),
        (
            r"\b(window|windows|app|apps|desktop|pc|computer|cpu|memory usage|process)\b",
            "pc_agent",
        ),
        (r"\b(remember|recall|memory|notes|documents?)\b", "memory_agent"),
    ]
    .map(|(rule, agent)| (Pattern::fixed(rule, "i"), agent))
    .into()
});
static BY_NAME: LazyLock<Vec<(Pattern, &str)>> = LazyLock::new(|| {
    [
        (r"^research(?: and intelligence)?$", "research_agent"),
        (r"^(?:data|maths?|calculation)$", "data_agent"),
        (
            r"^(?:software|engineering|software engineering|coding|code|github)$",
            "coding_agent",
        ),
        (r"^(?:browser|web)$", "browser_agent"),
        (r"^(?:desktop|pc|system)$", "pc_agent"),
        (r"^memory$", "memory_agent"),
        (r"^(?:verification|qa|security)$", "qa_agent"),
    ]
    .map(|(rule, agent)| (Pattern::fixed(rule, ""), agent))
    .into()
});

/// The specialist for a task: numbers go to the data agent, checking to the QA
/// agent, finding and comparing to the research agent.
pub fn specialist(task: &str) -> &'static str {
    if DATA_REQUEST.hits(task) || (NUMBER_LIST.hits(task) && ANALYSE_WORDS.hits(task)) {
        return "data_agent";
    }
    // "Verify the research result" is checking, and no research.
    if hits!(
        r"^\s*(please\s+)?(verify|validate|double[- ]check|fact[- ]check)\b",
        "i",
        task
    ) {
        return "qa_agent";
    }
    if hits!(
        r"\b(research|investigate|compare|comparison|best|recommend|alternatives?|find (?:me )?(?:the )?(?:best|good|top))\b",
        "i",
        task
    ) {
        return "research_agent";
    }
    BY_WORD
        .iter()
        .find(|(rule, _)| rule.hits(task))
        .map_or("research_agent", |(_, agent)| agent)
}

/// "data" and "engineering", as they are said.
pub fn specialist_named(name: &str) -> Option<&'static str> {
    let name = trim(name).to_lowercase();
    BY_NAME
        .iter()
        .find(|(rule, _)| rule.hits(&name))
        .map(|(_, agent)| *agent)
}

/// "Ask the data agent to …", "delegate: …", "in the background, …".
fn handed_over(text: &str) -> Option<(&'static str, String)> {
    let t = replaced!(trim(text), r"[.!?]+$", "", "");
    if let Some(hit) = found!(
        r"^(?:please\s+)?(?:ask|tell|have|get|use)\s+(?:the\s+|your\s+)?([a-z ]+?)\s+agent(?:\s+to)?[,:]?\s+(.{3,})$",
        "i",
        &t
    ) {
        return Some((specialist_named(hit.text(1))?, trim(hit.text(2)).to_owned()));
    }
    let hit = found!(
        r"^(?:please\s+)?(?:delegate(?:\s+this)?|in the background)[,:]?\s+(.{3,})$",
        "i",
        &t
    )?;
    Some((specialist(hit.text(1)), trim(hit.text(1)).to_owned()))
}

/// Plainly research about software projects.
fn is_research(text: &str) -> bool {
    let t = text.to_lowercase();
    hits!(r"^(please )?(research|do (some )?research (on|about|into))\b", &t)
        || (hits!(r"\b(find|search for|recommend|compare|best|alternatives?)\b", &t)
            && hits!(
                r"\b(github|repositor(?:y|ies)|repos|open[- ]source|librar(?:y|ies)|frameworks?|sdks?)\b",
                &t
            ))
}

// ── Now, in the background, or worth a specialist ────────────────────────────

pattern!(
    BACKGROUND,
    r"\b(in the background|while i(?:'m| am)? (?:work|working|busy|away|do (?:my|other) (?:work|things))|let me know when (?:it'?s|you'?re|you are|it is) (?:done|finished|ready)|report back|without (?:disturbing|interrupting|bothering) me|don'?t (?:disturb|interrupt) me|quietly)\b"
);
pattern!(
    FOREGROUND_START,
    r"^(?:please |can you |could you |jarvis,? )?(?:open|launch|start|close|quit|click|press|play|pause|resume playing|type|scroll|show me|go to|navigate to|switch to|maximi[sz]e|minimi[sz]e|focus|bring up|watch|put on)\b"
);
pattern!(
    ON_SCREEN,
    r"\b(on youtube|in chrome|in the browser|on my screen|in (?:a )?new tab|on the desktop)\b"
);
pattern!(
    SUBSTANTIAL,
    r"\b(research|investigate|analy[sz]e|analysis|compare|comparison|evaluate|assess|review|audit|summari[sz]e|study|find out|look into|dig into|deep dive|report on|gather|survey|benchmark|pros and cons|trade-?offs|recommend(?:ation)?s?|latest (?:news|developments|updates))\b|\b(?:write|prepare|make|give me) (?:a|an|me a) (?:report|summary|comparison|overview|analysis|brief(?:ing)?)\b"
);
pattern!(
    MULTI_STEP,
    r";|\band then\b|\bafter that\b|\bthen\b|\bfirst\b[\s\S]*\bthen\b|(?:^|\s)\d+[.)]\s"
);
pattern!(
    /// Words that mean a goal, a schedule or something to keep doing.
    GOAL_WORDS, r"\b(goals?|long[- ]term|keep (?:doing|working on|checking|monitoring|improving|an eye on)|from now on|every (?:day|morning|evening|night|week|weekday|hour|monday|tuesday|wednesday|thursday|friday|saturday|sunday|\d+ (?:minutes?|hours?|days?))|each (?:day|morning|evening|week)|daily|weekly|hourly|on weekdays|remind me)\b");
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fit {
    pub delegate: bool,
    /// Asked for as background work: handed over without a plan.
    pub background: bool,
    /// It acts on what the owner sees: never sent to the background.
    pub foreground: bool,
    pub specialist: &'static str,
    #[serde(rename = "reason")]
    pub why: &'static str,
}

/// "Research X in the background" → "Research X".
pub fn without_background(text: &str) -> String {
    let t = replaced!(
        text,
        r"[,;\s]*(?:and )?(?:please )?(?:do (?:it|this|that) )?(?:in the background|while i(?:'m| am)? (?:work|working|busy|away)|and let me know when (?:it'?s|you'?re|you are|it is) (?:done|finished|ready)|and report back|without (?:disturbing|interrupting|bothering) me)[.!]*$",
        "i",
        ""
    );
    trim(&replaced!(&t, r"^(?:in the background|quietly)[,:]?\s+", "i", "")).to_owned()
}

pub fn fit(text: &str) -> Fit {
    let t = trim(&replaced!(&text.to_lowercase(), r"\s+", "g", " ")).to_owned();
    let words = t.split(' ').filter(|w| !w.is_empty()).count();
    let background = BACKGROUND.hits(&t);
    let of = |delegate, background, foreground, why| Fit {
        delegate,
        background,
        foreground,
        specialist: specialist(&without_background(text)),
        why,
    };
    if FOREGROUND_START.hits(&t) || (ON_SCREEN.hits(&t) && !background) {
        of(false, false, true, "acts on what you see: done now, on the desktop")
    } else if background && words >= 4 {
        of(true, true, false, "asked for as background work")
    } else if words < 5 {
        of(false, false, false, "short and simple: answered directly")
    } else if SUBSTANTIAL.hits(&t) {
        of(true, false, false, "research, analysis or a report: worth a specialist")
    } else if MULTI_STEP.hits(&t) && words >= 12 {
        of(true, false, false, "several steps in one request")
    } else {
        of(false, false, false, "a single, direct request")
    }
}

// ── Goals and when they run ──────────────────────────────────────────────────

pub fn is_about_a_goal(text: &str) -> bool {
    GOAL_WORDS.hits(&text.to_lowercase())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Schedule {
    Interval {
        #[serde(rename = "everyMs")]
        every_ms: u64,
    },
    Daily {
        /// "09:00"
        time: String,
        timezone: String,
        /// 0 is Sunday.
        #[serde(skip_serializing_if = "Option::is_none")]
        weekdays: Option<Vec<u8>>,
    },
    /// Milliseconds since 1970.
    Once { at: i64 },
}

const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

fn clock_time(hour: &str, minute: Option<&str>, half: Option<&str>) -> Option<String> {
    let mut hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.unwrap_or("0").parse().ok()?;
    if let Some(half) = half {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if half == "pm" { 12 } else { 0 };
    }
    (hour <= 23 && minute <= 59).then(|| format!("{hour:02}:{minute:02}"))
}

/// What the clock says and where: the moment, and the owner's time zone.
#[derive(Clone, Debug)]
pub struct Clock {
    pub now_ms: i64,
    pub zone: String,
}

fn unit_ms(unit: &str) -> i64 {
    match unit.as_bytes().first() {
        Some(b'm') => 60_000,
        Some(b'h') => 3_600_000,
        _ => 86_400_000,
    }
}

/// "every 2 hours", "daily at 9", "weekdays at 8am", "every monday at 18:00",
/// "in 30 minutes", "once at 2026-10-11T09:00" (`core/goalTools.ts`).
///
/// # Errors
/// What cannot be read.
pub fn schedule(text: &str, clock: &Clock) -> Result<Schedule, String> {
    let t = replaced!(&trim(text).to_lowercase(), r"\s+", "g", " ");
    let count = |digits: &str| {
        #[allow(clippy::cast_possible_truncation, reason = "digits only, and far away is far away")]
        let n = number(digits) as i64;
        n
    };
    if let Some(hit) = found!(r"^every (\d+) ?(minutes?|mins?|hours?|hrs?|days?)$", &t) {
        let every = count(hit.text(1)).saturating_mul(unit_ms(hit.text(2)));
        return Ok(Schedule::Interval {
            every_ms: every.unsigned_abs(),
        });
    }
    if t == "hourly" || t == "every hour" {
        return Ok(Schedule::Interval { every_ms: 3_600_000 });
    }
    let daily = |time: Option<String>, weekdays: Option<Vec<u8>>, wrong: &str| {
        time.map(|time| Schedule::Daily {
            time,
            timezone: clock.zone.clone(),
            weekdays,
        })
        .ok_or_else(|| format!("\"{text}\" {wrong}"))
    };
    const NO_TIME: &str = "has no valid time of day";
    if let Some(hit) = found!(r"^(?:daily|every day)(?: at)? (\d{1,2})(?::(\d{2}))? ?(am|pm)?$", &t) {
        return daily(clock_time(hit.text(1), hit.group(2), hit.group(3)), None, NO_TIME);
    }
    if let Some(hit) = found!(
        r"^(?:weekdays|every weekday|on weekdays)(?: at)? (\d{1,2})(?::(\d{2}))? ?(am|pm)?$",
        &t
    ) {
        return daily(
            clock_time(hit.text(1), hit.group(2), hit.group(3)),
            Some(vec![1, 2, 3, 4, 5]),
            NO_TIME,
        );
    }
    if let Some(hit) = found!(
        r"^(?:every |on )?((?:sunday|monday|tuesday|wednesday|thursday|friday|saturday)s?(?:(?:,| and|, and) (?:sunday|monday|tuesday|wednesday|thursday|friday|saturday)s?)*)(?: at)? (\d{1,2})(?::(\d{2}))? ?(am|pm)?$",
        &t
    ) {
        pattern!(AND, ",| and ");
        let mut days = Vec::new();
        for day in AND.split(hit.text(1)).into_iter().flatten() {
            let day = trim(day);
            let day = day.strip_suffix('s').unwrap_or(day);
            if let Some(n) = WEEKDAYS
                .iter()
                .position(|d| *d == day)
                .and_then(|n| u8::try_from(n).ok())
                && !days.contains(&n)
            {
                days.push(n);
            }
        }
        let time = clock_time(hit.text(2), hit.group(3), hit.group(4)).filter(|_| !days.is_empty());
        return daily(time, Some(days), "is not a schedule I can read");
    }
    if let Some(hit) = found!(
        r"^(?:once )?(?:at |on )?(\d{4}-\d{2}-\d{2}[t ]\d{2}:\d{2}(?::\d{2})?(?:z|[+-]\d{2}:?\d{2})?)$",
        &t
    ) {
        let written = hit.text(1).to_uppercase().replacen(' ', "T", 1);
        return moment(&written, &clock.zone)
            .map(|at| Schedule::Once { at })
            .ok_or_else(|| format!("\"{text}\" is not a date I can read"));
    }
    if let Some(hit) = found!(r"^in (\d+) ?(minutes?|mins?|hours?|hrs?|days?)$", &t) {
        let ahead = count(hit.text(1)).saturating_mul(unit_ms(hit.text(2)));
        return Ok(Schedule::Once {
            at: clock.now_ms.saturating_add(ahead),
        });
    }
    Err(format!(
        "\"{text}\" is not a schedule I can read (try \"every 2 hours\", \"daily at 9\", \"weekdays at 8am\", \"every \
         monday at 18:00\", \"in 30 minutes\")"
    ))
}

/// "2026-10-11T09:00" on the owner's clock, or with its own zone behind it.
///
/// "2027-02-30" is read as 2 March, as JavaScript does: a mistake that is
/// copied until the owner decides (tests/recordings/README.md).
fn moment(written: &str, zone: &str) -> Option<i64> {
    use jiff::ToSpan;
    use jiff::civil::{Date, Time};
    let hit = found!(
        r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?(Z|[+-]\d{2}:?\d{2})?$",
        written
    )?;
    let part = |n: usize| hit.group(n).map_or(Some(0), |digits| digits.parse::<i8>().ok());
    let day = part(3).filter(|day| (1..=31).contains(day))?;
    let first = Date::new(hit.text(1).parse().ok()?, part(2)?, 1).ok()?;
    let mut date = first.checked_add(i64::from(day - 1).days()).ok()?;
    let mut hour = part(4)?;
    if hour == 24 && (part(5)?, part(6)?) == (0, 0) {
        (date, hour) = (date.tomorrow().ok()?, 0);
    }
    let local = date.to_datetime(Time::new(hour, part(5)?, part(6)?, 0).ok()?);
    let at = match hit.group(7) {
        None => return Some(local.in_tz(zone).ok()?.timestamp().as_millisecond()),
        Some("Z") => 0,
        Some(offset) => {
            let digits = offset[1..].replace(':', "");
            let minutes = digits[..2].parse::<i64>().ok()? * 60 + digits[2..].parse::<i64>().ok()?;
            if offset.starts_with('-') { -minutes } else { minutes }
        }
    };
    let utc = local
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_millisecond();
    Some(utc - at * 60_000)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GoalRequest {
    /// temporary, permanent or recurring
    pub kind: &'static str,
    pub objective: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    #[serde(rename = "scheduleText", skip_serializing_if = "Option::is_none")]
    pub schedule_text: Option<String>,
}

/// A request that plainly asks for a goal: "make it a goal to …", "keep
/// improving …", "every morning at 9, check …".
pub fn goal(text: &str, clock: &Clock) -> Option<GoalRequest> {
    let t = replaced!(trim(text), r"[.!]+$", "", "");
    if let Some(hit) = found!(
        r"^(?:please )?(?:make it|set|create|add|start)(?: me)?(?: a| an)? (permanent |long[- ]term |ongoing |background |temporary )?goal(?: to|:|,)\s+(.{6,})$",
        "i",
        &t
    ) {
        let lasting = hits!("permanent|long|ongoing", "i", hit.text(1));
        return Some(GoalRequest {
            kind: if lasting { "permanent" } else { "temporary" },
            objective: trim(hit.text(2)).to_owned(),
            schedule: None,
            schedule_text: None,
        });
    }
    if let Some(hit) = found!(
        r"^(?:please )?keep (improving|maintaining|working on|monitoring|an eye on) (.{6,})$",
        "i",
        &t
    ) {
        return Some(GoalRequest {
            kind: "permanent",
            objective: trim(&format!("{} {}", hit.text(1), hit.text(2))).to_owned(),
            schedule: None,
            schedule_text: None,
        });
    }
    let hit = found!(
        r"^(every (?:day|morning|evening|night|afternoon|weekday|week|hour|\d+ (?:minutes?|hours?|days?)|monday|tuesday|wednesday|thursday|friday|saturday|sunday)(?: and \w+day)*(?: at [\d:]+ ?(?:am|pm)?)?|daily at [\d:]+ ?(?:am|pm)?|hourly|weekdays at [\d:]+ ?(?:am|pm)?|on weekdays at [\d:]+ ?(?:am|pm)?)[,:]\s*(.{6,})$",
        "i",
        &t
    )?;
    let mut when = hit.text(1).to_lowercase();
    if let Some(part) = found!(r"^every (morning|evening|night|afternoon)(?: at (.+))?$", &when) {
        let usual = match part.text(1) {
            "morning" => "9:00",
            "evening" => "18:00",
            "night" => "21:00",
            _ => "14:00",
        };
        when = format!("daily at {}", part.group(2).unwrap_or(usual));
    }
    match when.as_str() {
        "every day" => when = "daily at 9:00".into(),
        "every weekday" => when = "weekdays at 9:00".into(),
        "every week" => when = "every monday at 9:00".into(),
        _ => {}
    }
    if hits!(
        r"^every (monday|tuesday|wednesday|thursday|friday|saturday|sunday)(?: and \w+day)*$",
        &when
    ) {
        when.push_str(" at 9:00");
    }
    let schedule = schedule(&when, clock).ok()?;
    let once = matches!(schedule, Schedule::Once { .. });
    Some(GoalRequest {
        kind: if once { "temporary" } else { "recurring" },
        objective: trim(hit.text(2)).to_owned(),
        schedule: Some(schedule),
        schedule_text: Some(when),
    })
}

// ── Sentences about agents and goals that need no plan ───────────────────────

/// What a sentence about the agents or the goals means: the kind of route, its
/// target, and the specialist when one was named.
pub struct AgentRoute {
    pub kind: &'static str,
    pub target: Option<String>,
    pub specialist: Option<&'static str>,
}

/// `clean`: small letters without signs. `original`: the owner's own words.
pub fn agent_route(clean: &str, original: &str, clock: &Clock) -> Option<AgentRoute> {
    let of = |kind, target: Option<&str>| {
        Some(AgentRoute {
            kind,
            target: target.map(str::to_owned),
            specialist: None,
        })
    };
    let status = |what: &str| of("agent_status", Some(what));
    if hits!(
        r"^(how many|how much) (sub ?)?(agents|workers) (are|is) (running|working|active)",
        clean
    ) {
        return status("count");
    }
    if hits!(
        r"\b(show|display|give|tell)( me)? (the |your )?task (tree|graph)\b|^task (tree|graph)$",
        clean
    ) {
        return status("tree");
    }
    if hits!(
        r"^what (has|have|did) (each|the|your) (worker|workers|agent|agents|sub ?agents?) (discovered|found|find|discover)",
        clean
    ) {
        return status("findings");
    }
    if hits!(
        r"^(which|what) (agents?|workers?|sub ?agents?) (failed|have failed|are waiting|is waiting|are stuck|are blocked)",
        clean
    ) {
        return status("failures");
    }
    if hits!(
        r"^how much (work )?(remains|is left|is remaining)|^how much of the (research|task|work) is (left|done)",
        clean
    ) {
        return status("remaining");
    }
    if let Some(agent) = found!(
        r"^(what|which) (sub ?agents|subagents|workers|agents) did (the |your )?([a-z ]+?) agent (create|make|start|spawn)",
        clean
    )
    .and_then(|hit| specialist_named(hit.text(4)))
    {
        return status(&format!("spawns|{agent}"));
    }
    if hits!(
        r"^what (are|is) (your|the) (agents?|sub ?agents|workers) (doing|up to|working on)|^(agent|agents) status$|^status of (the |your )?agents$",
        clean
    ) {
        return status("summary");
    }
    if hits!(
        r"^(stop|cancel|abort|end) (this|the|that|your) (research|agents|agent work|background task|delegated task)$",
        clean
    ) {
        return of("agent_stop", Some("latest"));
    }
    if hits!(
        r"^(stop|cancel|abort) (all|all the|all your) (agents|research|background tasks)$",
        clean
    ) {
        return of("agent_stop", Some("all"));
    }
    if hits!(
        r"^(?:what are|show|list|tell me)(?: me)? (?:your|my|the) (?:background )?goals$|^(?:goals|goal status|my goals|status of (?:my|the|your) goals)$|^how (?:are|is) (?:my|the|your) goals? (?:going|doing)$",
        clean
    ) {
        return of("goal_status", None);
    }
    if let Some(hit) = found!(
        r"^(pause|resume|continue|cancel|stop|confirm|approve) (?:the |my |that |this )?goal(?: (?:called |named |about )?(.+))?$",
        clean
    ) {
        let action = match hit.text(1) {
            "continue" => "resume",
            "stop" => "pause",
            "approve" => "confirm",
            other => other,
        };
        return of(
            "goal_control",
            Some(&format!("{action}|{}", hit.group(2).unwrap_or("latest"))),
        );
    }
    if let Some(goal) = goal(original, clock) {
        return of("goal_create", serde_json::to_string(&goal).ok().as_deref());
    }
    if let Some((specialist, task)) = handed_over(original) {
        return Some(AgentRoute {
            kind: "delegate",
            target: Some(task),
            specialist: Some(specialist),
        });
    }
    // "… while I work": background work, unless it acts on the screen.
    let fit = fit(original);
    if fit.background {
        return Some(AgentRoute {
            kind: "delegate",
            target: Some(without_background(original)),
            specialist: Some(fit.specialist),
        });
    }
    if is_research(clean) {
        of("delegate", Some(trim(original)))
    } else {
        None
    }
}
