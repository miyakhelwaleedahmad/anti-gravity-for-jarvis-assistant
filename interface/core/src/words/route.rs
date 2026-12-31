//! What is answered without a model: stop, greetings, the time, opening and
//! closing, status, trouble with an app, agents and goals, searches on the
//! screen (`core/deterministicRoutes.ts`). Matching only; nothing runs here.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::{Pattern, any};
use jarvis_base::{pattern, replaced, rules};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::delegation::{Clock, agent_route};
use super::desktop::desktop;
use super::input::{is_full_control, normal};

pattern!(
    /// Voice #2 (owner's PC, 2026-11-06): in the follow-up window "ok thanks" and
    /// "thank you jar" went to the LLM planner as new requests, and "close jar"
    /// waited behind them. Thanks with a filler word or the wake word at the end
    /// are small talk; "jar" counts only here, where it can only be "Jarvis".
    THANKS, r"^(?:(?:ok|okay|cool|alright) )?(?:thanks|thank you)(?: (?:jarvis|jar))?$");
pattern!(
    /// JARVIS has no voice command that closes itself; this is said, nothing is done.
    /// "exit" by voice went to a model, which said "Goodbye, sir!", and JARVIS went on
    /// (the owner's PC, 2026-12-31). Typed at the console it ends JARVIS before this.
    CLOSE_JARVIS, r"^(?:(?:close|exit|quit|end) (?:jarvis|jar|yourself)|shut(?: yourself)? down jarvis|exit|quit|(?:exit|quit) (?:the )?(?:program|app))$");
const CLOSE_JARVIS_REPLY: &str = r"I can't close myself by voice, sir. Close my window or press Ctrl+C.";
pattern!(
    /// PC run 2026-11-29: "are you listening me" went to the planner and two model
    /// calls, 20 s for "Yes, sir, I am listening." Asking whether JARVIS hears you
    /// needs no model. Matched after the voice clean-up, which drops "can you"
    /// ("can you hear me" arrives as "hear me"). "are you there" stays the greeting.
    /// Also as Google STT hears it: "are you listen", "r u listening", "response me".
    PRESENCE_CHECK, r"^(?:(?:hello|hi|hey) )?(?:jarvis )?(?:(?:(?:are|r) (?:you|u)|you) (?:listen(?:ing)?(?: to me| me)?|still listening|awake|still there|with me)|(?:do you )?hear me|you there|(?:respond|response|reply|answer)(?: to)? me)(?: jarvis)?$");
const PRESENCE_REPLY: &str = r"Yes, sir. I'm listening.";
pattern!(
    /// Answered from JARVIS's own health record (core/selfCheck.ts), never with a fixed "all is well".
    HOW_ARE_YOU, r"^(?:how (?:are|r) (?:you|u)(?: (?:doing|feeling))?(?: today| now)?|(?:are|r) (?:you|u) (?:ok|okay|alright|all right|fine))(?: jarvis| jar)?$");
/// Routes that only say something: nothing to do, nothing to wait for.
#[rustfmt::skip]
const SMALL_TALK_ROUTES: &[&str] = &[
    "simple_reply", "greeting",
];
#[rustfmt::skip]
const CAPABILITY_LIST_PHRASES: &[&str] = &[
    "list your tools", "list your capabilities", "list all your tools", "show your tools",
    "what tools do you have", "which tools do you have",
];
/// Questions about the browser's tabs, answered from browser_state without the LLM.
#[rustfmt::skip]
const BROWSER_TABS_PHRASES: &[&str] = &[
    "what is open in chrome", "whats open in chrome", "what is open in my browser", "whats open in my browser",
    "what is open in the browser", "whats open in the browser", "which tabs are open", "what tabs are open",
    "what tabs do i have open", "which tabs do i have open",
];
/// "Close the browser": JARVIS's own Chrome only, after the owner confirms (D3). Wider phrasing is phase A3.
#[rustfmt::skip]
const CLOSE_BROWSER_PHRASES: &[&str] = &[
    "close the browser", "close browser", "close chrome", "close the chrome", "close google chrome",
];
/// "close [the] <name> tab": a tab in JARVIS's own Chrome, by its name (phase
/// A3). 1–3 words of 2+ letters or digits ("github.com" keeps its dot); not
/// "all", "this", "current" and the like ("close current tab" has its own
/// route; "this tab" waits for phase A4, which removes the Ctrl+W fallback),
/// and not a filler word: the tab is found by a part of its title, so "close
/// the tab" must not close a tab whose title contains "the" (review R1).
/// Each word is at most 64 characters.
const TAB_NAME_WORD: &str = r"[a-z0-9]+(?:\.[a-z0-9]+)*";
pattern!(
    CLOSE_NAMED_TAB,
    format!(
        r"^close (?:the )?((?=[a-z0-9.]{{2,64}} ){TAB_NAME_WORD}(?: (?=[a-z0-9.]{{2,64}} ){TAB_NAME_WORD}){{0,2}}) tab$"
    )
);
pattern!(
    /// Whole words only: "com" in "github.com" is part of a name.
    NOT_A_TAB_NAME, r"(?<![a-z0-9.])(?:all|every|other|others|this|that|these|those|current|active|new|last|browser|chrome|and|the|a|an|my|your|his|her|our|their|it|its|one|first|second|third|next|previous|prev|left|right|old|tab|tabs|www|http|https|com|org|net)(?![a-z0-9.])");
/// The tab on screen in JARVIS's Chrome (phase A4): with none on screen JARVIS
/// asks which; it never presses Ctrl+W into another browser window. "close
/// that tab" (a tab named earlier) is not one of them.
#[rustfmt::skip]
const CLOSE_CURRENT_TAB_PHRASES: &[&str] = &[
    "close tab", "close this tab", "close the tab", "close current tab", "close the current tab", "close my tab",
    "close active tab", "close the active tab",
];
pattern!(
    /// The owner's PC, 2026-12-29: "minimise the …" was heard without its end, and
    /// a model took the window in front, which was Chrome. A command that stops
    /// before its thing is asked about.
    WITHOUT_ITS_THING, r"^(open|start|run|close|quit|exit|end|kill|stop|restart|minimi[sz]e|maximi[sz]e|restore|hide|show|move|resize|focus|delete|remove|rename|copy|switch to) (?:the|a|an|my|your)$");
pattern!(
    /// "close the notepad" and "let's close the notepad" were not known, and no model answered.
    CLOSE_NOTEPAD, r"^(?:lets )?close (?:the |my )?notepad$");
/// "What's running?": open apps and local servers.
#[rustfmt::skip]
const RUNNING_PHRASES: &[&str] = &[
    "whats running", "what is running", "whats running on my pc", "what is running on my pc",
    "whats running on my computer", "what is running on my computer", "what apps are running",
];
pattern!(
    /// "What is (currently) open in my browser?" and the like (P13; the fixed phrases above stay).
    BROWSER_TABS_QUESTION, r"^(?:(?:whats|what is|what do i have)(?: currently| now)? open(?: right now| now)? (?:in|on) (?:my |the )?(?:browser|chrome|google chrome)|(?:what|which) tabs? (?:is|are|do i have)(?: currently| now)? open(?: right now| now)?(?: (?:in|on) (?:my |the )?(?:browser|chrome|google chrome))?)$");
/// "Why isn't my application working?" and the like: diagnosed from real readings (P13).
const APP_NOUN: &str = r"(?:app|application|website|web site|site|web app|webapp|backend|back end|frontend|front end|server|dev server|local server|web server|api|page|project)";
const NOT_WORKING: &str =
    r"(?:working|loading|responding|running|opening|starting|work|load|respond|run|open|start|up)";
const BROKEN: &str = r"(?:down|broken|failing|crashing|crashed|dead)";
const CHECK: &str = r"(?:(?:check|find out|tell me|see|figure out|look at|look into|investigate) )?";
rules!(
    APP_TROUBLE,
    [
        (
            format!(
                r"^{CHECK}why (?:is|isnt|does|doesnt|wont|cant|did|didnt) (?:my|the) {APP_NOUN} (?:not )?(?:{NOT_WORKING}|{BROKEN})$"
            ),
            ""
        ),
        (
            format!(
                r"^{CHECK}why (?:my|the) {APP_NOUN} (?:isnt|is not|doesnt|does not|wont|will not|cant|cannot|can not|didnt|did not) {NOT_WORKING}$"
            ),
            ""
        ),
        (format!(r"^{CHECK}why (?:my|the) {APP_NOUN} is {BROKEN}$"), ""),
        (
            format!(
                r"^(?:my|the) {APP_NOUN} (?:isnt|is not|doesnt|does not|wont|will not|cant|cannot|can not|stopped|has stopped) {NOT_WORKING}$"
            ),
            ""
        ),
        (format!(r"^(?:my|the) {APP_NOUN} (?:is |keeps |seems )?{BROKEN}$"), ""),
        (
            format!(r"^(?:whats|what is) (?:wrong|going on|the problem|the issue) with (?:my|the) {APP_NOUN}$"),
            ""
        ),
        (
            format!(r"^(?:fix|repair|debug|diagnose|troubleshoot) (?:my|the) {APP_NOUN}$"),
            ""
        ),
        (format!(r"^(?:is|are) (?:my|the) {APP_NOUN} working$"), ""),
    ]
);
pattern!(
    /// "Continue what I was doing" and the like (P13), and the answers to its offer.
    CONTINUE_QUESTION, r"^(?:continue|resume|carry on with|pick up|go back to|get back to|keep going with) (?:what i was doing|where i left off|where we left off|what we were doing|my (?:last )?(?:task|work))$|^what was i doing$|^where was i$");
pattern!(
    CONTINUE_YES,
    r"^(?:yes|yes please|yeah|yep|try again|yes try again|go ahead)$"
);
pattern!(CONTINUE_NO, r"^(?:no|no thanks|nope|leave it|dont)$");
/// Questions about JARVIS itself (core/selfCheck.ts), read-only. They name JARVIS
/// ("yourself", "self check", "your health"): "system check" and "status" stay
/// the PC's status, and "fix my app" stays the app diagnosis.
const SELF: &str = r"(?:yourself|your ?self|jarvis)";
rules!(
    SELF_CHECK_QUICK,
    [
        (
            format!(r"^(?:please )?(?:check|test|diagnose|examine|inspect) {SELF}(?: now)?$"),
            ""
        ),
        (
            r"^(?:run |do |start )?(?:a |your )?(?:quick )?(?:self ?check|self ?test|self ?diagnostics?|helth check|health check)(?: on yourself)?(?: now)?$",
            ""
        ),
        (
            r"^(?:check|whats|what is|how is) (?:your|jarvis) (?:health|status|condition)$",
            ""
        ),
        (
            r"^(?:are you|is jarvis) (?:working|running) (?:properly|correctly|ok|okay|fine|right)$",
            ""
        ),
        (r"^(?:what is|whats) wrong with (?:you|yourself|jarvis)$", ""),
        (r"^(?:do you|does jarvis) have (?:any )?(?:errors|problems|issues)$", ""),
    ]
);
rules!(
    SELF_CHECK_FULL,
    [
        (
            r"^(?:run |do |start )?(?:a |your )?(?:full|complete|deep|thorough|detailed) (?:self ?check|self ?test|self ?diagnostics?|health check|helth check|check of yourself|diagnostic(?:s)?(?: of yourself)?)(?: now)?$",
            ""
        ),
        (
            format!(r"^(?:check|test|diagnose) {SELF} (?:fully|completely|thoroughly|in full)$"),
            ""
        ),
        (format!(r"^(?:check|test) (?:all|every part) of {SELF}$"), ""),
    ]
);
rules!(
    REPAIR_REPORT,
    [
        (
            r"^(?:show|give|read|tell)(?: me)? (?:the |your |my )?(?:last |latest )?(?:repair|healing|self ?healing|fix) (?:report|results?|summary|log)$",
            ""
        ),
        (
            r"^(?:repair|healing|self ?healing) (?:report|results?|summary|status)$",
            ""
        ),
        (
            r"^what (?:did you|have you) (?:fix|fixed|repair|repaired)(?: (?:last|recently|today))?$",
            ""
        ),
        (
            r"^(?:whats|what is|what are) your (?:open|active|current) (?:issues|problems|errors)$",
            ""
        ),
    ]
);
rules!(
    STUCK_QUESTION,
    [
        (
            r"^why (?:are|r) (?:you|u) (?:stuck|frozen|hanging|hung|so slow|taking so long|not responding|not answering|waiting)$",
            ""
        ),
        (
            r"^why (?:are you|you are|r u|u r|are u|you r|is jarvis|jarvis is) (?:not |no longer )(?:responding|answering|listening|replying|hearing me)(?: to (?:me|my voice|my commands?|what i say))?(?: anymore| now)?$",
            ""
        ),
        (
            r"^why (?:dont|don't|do not|didnt|didn't|did not|wont|won't) (?:you|u) (?:respond|answer|listen|reply|hear me)(?: to (?:me|my voice|my commands?|what i say))?(?: anymore| now)?$",
            ""
        ),
        (
            r"^(?:what are you|what r u|are you) (?:stuck on|waiting for|waiting|stuck)$",
            ""
        ),
        (r"^(?:are you|r u) (?:stuck|frozen|hanging|hung)$", ""),
        (r"^why (?:is it|is this) taking so long$", ""),
        (r"^what is taking (?:you )?so long$|^whats taking (?:you )?so long$", ""),
    ]
);
rules!(
    /// Repair of JARVIS itself (core/repairRun.ts). Like the self-check, these name
    /// JARVIS; "fix my app" stays the app diagnosis.
    HEAL, [
    (format!(r"^(?:please )?(?:heal|repair|fix|recover) {SELF}(?: now)?$"), ""),
    (r"^(?:go |move |switch )?(?:in|into|to) (?:self ?)?heal(?:ing)? mode$", ""),
    (r"^(?:start|begin|run) (?:self ?)?healing(?: mode)?$|^self ?healing(?: mode)?$|^healing mode$", ""),
    (r"^(?:start |begin |run )?(?:a )?self ?repair$", ""),
]);
rules!(
    REPAIR_LAST,
    [
        (
            r"^(?:fix|repair) (?:only )?(?:the |that )?(?:last|latest|current|previous) (?:problem|error|issue|failure)(?: only)?$",
            ""
        ),
        (
            r"^(?:fix|repair) (?:only )?(?:that|this) (?:problem|error|issue|failure)$",
            ""
        ),
    ]
);
pattern!(
    CONTEXT_PAYLOAD,
    r"^(?:this|that|it|these|those)(?: subject| topic| one)?$"
);
pattern!(
    /// Code repair is only ever proposed on a branch (core/codeRepair.ts), and needs a typed approval.
    PROPOSE_CODE_REPAIR, r"^(?:propose|prepare|write|draft|make) (?:a |the )?(?:code )?(?:fix|repair|patch)(?: for (?:the |that |this )?(?:last |latest |current )?(?:code )?(?:error|issue|problem|defect|bug))?$|^(?:fix|repair) your (?:own )?code$");
pattern!(
    REPAIR_CONTINUE,
    r"^(?:continue|resume|carry on with) (?:the |your )?(?:repair|healing|self ?repair)$"
);
pattern!(
    REPAIR_STOP,
    r"^(?:stop|cancel|abort|end|quit) (?:the |your )?(?:healing|repair|repairing|self ?repair|self ?healing)(?: mode)?$"
);
rules!(
    REPAIR_EXPLAIN,
    [
        (
            r"^why (?:cant|cannot|can not|couldnt|could not|didnt|did not|wont) (?:you|u) (?:fix|repair|heal) (?:it|that|this|yourself)$",
            ""
        ),
        (
            r"^why (?:is|was) (?:the )?(?:repair|healing) (?:blocked|stuck|failing|not working)$",
            ""
        ),
        (r"^what (?:is|was) blocking (?:the )?(?:repair|healing)$", ""),
    ]
);
/// "status" and its plain variants: answered from system_overview.
#[rustfmt::skip]
const SYSTEM_STATUS_PHRASES: &[&str] = &[
    "status", "system status", "pc status", "computer status", "system check", "how is my pc",
    "how is my computer", "how is my pc doing", "how is my computer doing", "how is my system doing",
    "how is the system doing",
];
rules!(
    /// Questions about the time or the date, after punctuation is dropped ("what's" is
    /// "whats"; normalizeVoiceInput has already collapsed spaces and dropped a leading
    /// "jarvis", "can you" and a trailing "please"). Whole-sentence only: "what time is
    /// my meeting" and "tell me the time in london" still go to the planner. Bare
    /// fragments ("what time", "the date") are left out: they may be JARVIS's own
    /// words heard back (N-PC10, review T5). "what date is this" is left out too: it may
    /// be about a document or photo on screen (review T15).
    TIME_QUESTION, [
    (r"^what time is (it|this)( now| right now)?$", ""),
    (r"^(do you know )?what time it is$", ""),
    (r"^(whats|what is) the (current )?time( now| right now)?$", ""),
    (r"^tell me (the )?(current )?time( now)?$", ""),
    (r"^tell me what time (it is|is it|is)( now)?$", ""),
    (r"^give me the time$", ""),
    (r"^(current time|time now|time)$", ""),
]);
rules!(
    DATE_QUESTION,
    [
        (r"^(whats|what is) the (current )?date( today)?$", ""),
        (r"^(what|which) day is (it|today|this)( today)?$", ""),
        (r"^(what|which) date is (it|today)( today)?$", ""),
        (r"^tell me what day it is$", ""),
        (r"^(whats|what is) todays date$", ""),
        (r"^(whats|what is) today$", ""),
        (r"^(todays date|current date)$", ""),
        (r"^tell me (the |todays )?date( today)?$", ""),
    ]
);
pattern!(
    /// "Is my backend running?" and the like: answered from dev_status.
    DEV_STATUS_QUESTION, r"^(is|are) (my|the) (backend|frontend|api|server|servers|dev server|development server|local server|app server) (still )?(running|up|on)$|^(what|which) (local |dev |development )?servers are running$|^check (my|the) (dev |local )?servers$");
pattern!(
    /// Words before "open / launch / start" that make the sentence a question or a "don't".
    NOT_AN_ORDER, r"^(?:why|what|how|when|where|who|which|did|didnt|do|does|doesnt|dont|is|isnt|are|arent|was|wasnt|were|have|has|had|should|never)\b");
/// The second brain. A command that points at something earlier in the
/// conversation ("remember this preference") is left to the planner.
static BRAIN: LazyLock<Vec<(&str, Pattern)>> = LazyLock::new(|| {
    [
        ("init", r"^(?:initiali[sz]e|set ?up|start|create|build) (?:your |the |my )?second brain$"),
        ("review_inbox", r"^(?:review|organi[sz]e|sort|check|go through|clean up)(?: and (?:organi[sz]e|sort|review))? (?:the |your )?memory inbox$"),
        ("organize", r"^(?:organi[sz]e|tidy|tidy up|clean up|sort) (?:your |the )?(?:memory|memories|notes|second brain)$"),
        ("status", r"^(?:check|test|verify) (?:your |the )?(?:memory|second brain|vault|obsidian|obsidian vault) connection$|^(?:is|are) (?:your )?(?:memory|second brain|obsidian|vault) connected$"),
        ("lessons", r"^what (?:have you|did you) learn(?:ed|t)? from (?:your )?(?:previous |past |earlier |recent |the )?(?:failures|mistakes|errors)$"),
        ("unresolved", r"^(?:show|list|tell|give)(?: me)? (?:the |your |all |all the |my )?(?:unresolved|open|active) errors$|^(?:what are|whats) (?:the |your )?unresolved errors$"),
        ("find_error", r"^(?:find|show me|tell me|when was) (?:the )?last time (.+?) (?:happened|occurred|came up|appeared)$"),
        ("remember_preference", r"^remember (?:this|my|that|the) preference (?:that |is )?(.+)$"),
        ("create_space", r"^(?:create|make|start|add) (?:a )?(?:new )?memory space (?:for|about|on) (.+)$"),
        ("search", r"^(?:search|look in|look through) (?:your |my )?(?:notes|second brain|vault|obsidian(?: vault)?)(?: for)? (.+)$"),
    ]
    .map(|(action, rule)| (action, Pattern::fixed(rule, "")))
    .into()
});

/// A request that needs no model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Route {
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// What is said; empty when the work itself makes the reply.
    pub reply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specialist: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl Route {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            target: None,
            reply: String::new(),
            specialist: None,
            value: None,
        }
    }

    fn says(kind: &'static str, reply: impl Into<String>) -> Self {
        Self {
            reply: reply.into(),
            ..Self::new(kind)
        }
    }

    fn at(self, target: impl Into<String>) -> Self {
        Self {
            target: Some(target.into()),
            ..self
        }
    }

    /// Said by voice while JARVIS is busy with a request. Small talk is ignored:
    /// run at once, it would end the request under way, as "thank you" did.
    pub fn while_busy(&self) -> Busy {
        if SMALL_TALK_ROUTES.contains(&self.kind) {
            Busy::Ignore
        } else {
            Busy::Run
        }
    }
}

/// What a sentence heard while JARVIS is busy does. Without a route it waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Busy {
    Ignore,
    Run,
}

/// Replies that depend on JARVIS's own state.
pub trait Myself {
    /// "How are you?", from what was observed.
    fn how_i_am(&self) -> String;
    /// "What can you do", "who are you" (`named`), from the list of tools.
    fn what_i_can_do(&self, named: bool) -> String;
    /// "List your tools".
    fn my_tools(&self) -> String;
}

/// The words after "remember my preference", as the owner said them.
pub fn preference_words(raw: &str) -> String {
    pattern!(WORDS, r"preference\b\s*(?:that\s+|is\s+)?[:,-]?\s*(.+)$", "i");
    WORDS
        .find(trim(raw))
        .map_or_else(String::new, |hit| trim(hit.text(1)).to_owned())
}

/// The clock is read in English whatever the PC's own format: the voice is English.
fn told(clock: &Clock, format: &str) -> String {
    let zone = TimeZone::get(&clock.zone).unwrap_or_else(|_| TimeZone::system());
    Timestamp::from_millisecond(clock.now_ms)
        .map(|now| now.to_zoned_datetime(zone).strftime(format).to_string())
        .unwrap_or_default()
}

/// The fixed command in `input`, or `None`: then a model plans. `offer_open`:
/// JARVIS has just asked "Shall I try it again?".
pub fn route(input: &str, offer_open: bool, clock: &Clock, me: &dyn Myself) -> Option<Route> {
    let said = normal(input);
    let lower = said.to_lowercase();
    let clean = trim(&replaced!(&lower, r"[^a-z0-9\s]", "g", "")).to_owned();
    let t = clean.as_str();

    let stopped = match t {
        "stop" | "cancel" | "jarvis stop" | "jarvis cancel" => "Stopped, sir.",
        "pause" => "Paused, sir.",
        "resume" => "Resuming, sir.",
        "shutdown" => "Shutting down, sir.",
        _ => "",
    };
    if !stopped.is_empty() {
        return Some(Route::says("stop", stopped));
    }

    // A handed-over task keeps the owner's own words, without the wake word.
    let own = replaced!(trim(input), r"^(?:(?:hey|ok|okay)\s+)?jarvis[\s,.:!-]+", "i", "");
    let own = replaced!(&own, r"[\s,]+please[.!?]*$", "i", "");
    if let Some(agents) = agent_route(t, &own, clock) {
        return Some(Route {
            target: agents.target,
            specialist: agents.specialist,
            ..Route::new(agents.kind)
        });
    }
    if let Some(desktop) = desktop(input) {
        return Some(Route::new(desktop.kind()).at(serde_json::to_string(&desktop).unwrap_or_default()));
    }
    opened_or_closed(&lower, t)
        .or_else(|| going_on(t, offer_open))
        .or_else(|| small_talk(t, me))
        .or_else(|| about_me(input, t, me))
        .or_else(|| time_and_state(t, clock))
        .or_else(|| care(t))
        .or_else(|| {
            (t == "help").then(|| {
                Route::says(
                    "help",
                    "I can assist you with local automation, calculations, and general queries. Just say the word, sir.",
                )
            })
        })
        .or_else(|| open_app(t))
}

/// Closing a tab, a window, Notepad or JARVIS's Chrome. `lower` keeps the dots of "github.com".
fn opened_or_closed(lower: &str, t: &str) -> Option<Route> {
    if t == "close youtube" {
        return Some(Route::says("close_browser_tab", "Closing YouTube, sir.").at("youtube"));
    }
    let dotted = replaced!(lower, r"[^a-z0-9\s.]", "g", "");
    if let Some(hit) = CLOSE_NAMED_TAB
        .find(trim(&dotted))
        .filter(|hit| !NOT_A_TAB_NAME.hits(hit.text(1)))
    {
        let name = hit.text(1);
        return Some(Route::says("close_browser_tab", format!("Closing the {name} tab, sir.")).at(name));
    }
    if CLOSE_CURRENT_TAB_PHRASES.contains(&t) {
        return Some(Route::says("close_current_tab", "Closing current tab, sir."));
    }
    if CLOSE_BROWSER_PHRASES.contains(&t) {
        return Some(Route::says(
            "close_browser",
            "Closed JARVIS's Chrome, sir. Your own Chrome was not touched.",
        ));
    }
    if let Some(hit) = WITHOUT_ITS_THING.find(t) {
        let verb = hit.text(1);
        let (begin, rest) = verb.split_at(1);
        let ask = format!("{}{rest} what, sir? I only heard \"{t}\".", begin.to_uppercase());
        return Some(Route::says("simple_reply", ask));
    }
    match t {
        _ if CLOSE_NOTEPAD.hits(t) => Some(Route::says("close_app", "Closing Notepad, sir.").at("notepad")),
        "close current window" => Some(Route::says("close_current_window", "Closing current window, sir.")),
        _ => None,
    }
}

/// What is open and running, and going on where the owner stopped.
fn going_on(t: &str, offer_open: bool) -> Option<Route> {
    if t == "what is open" {
        return Some(Route::says("get_system_state", "Checking what is open, sir."));
    }
    if BROWSER_TABS_PHRASES.contains(&t) || BROWSER_TABS_QUESTION.hits(t) {
        return Some(Route::says("get_browser_tabs", "Checking open Chrome tabs, sir."));
    }
    if RUNNING_PHRASES.contains(&t) {
        return Some(Route::new("whats_running"));
    }
    if CONTINUE_QUESTION.hits(t) {
        return Some(Route::new("continue_work"));
    }
    if offer_open && CONTINUE_YES.hits(t) {
        return Some(Route::new("continue_confirmed"));
    }
    if offer_open && CONTINUE_NO.hits(t) {
        return Some(Route::says("continue_declined", "Understood, sir. I will leave it."));
    }
    if t == "is youtube open" {
        return Some(Route::says("is_tab_open", "Checking if YouTube is open, sir.").at("youtube"));
    }
    // Near-misses too ("enable full controll mode"); the approval is still asked.
    is_full_control(t).then(|| Route::says("enable_full_control_session", "Enabling full control mode, sir."))
}

fn small_talk(t: &str, me: &dyn Myself) -> Option<Route> {
    let reply = match t {
        "thank you" | "thanks" => "Anytime, sir.",
        "good morning" => "Good morning, sir.",
        "good evening" => "Good evening, sir.",
        "good night" => "Good night, sir.",
        "okay" | "ok" | "no" => "Understood.",
        // A waiting question takes "yes" before this: "Confirmed." said that something was approved.
        "yes" => "Understood, sir. Nothing is waiting for your approval.",
        "hello" | "hi" | "hey" | "are you there" | "jarvis hello" | "jarvis hi" => {
            return Some(Route::says("greeting", "Hello, sir. How may I assist you today?"));
        }
        _ if HOW_ARE_YOU.hits(t) => return Some(Route::says("simple_reply", me.how_i_am())),
        _ if THANKS.hits(t) => "Anytime, sir.",
        _ if CLOSE_JARVIS.hits(t) => CLOSE_JARVIS_REPLY,
        _ if PRESENCE_CHECK.hits(t) => PRESENCE_REPLY,
        _ => return None,
    };
    Some(Route::says("simple_reply", reply))
}

fn about_me(input: &str, t: &str, me: &dyn Myself) -> Option<Route> {
    // The cleaning takes "can you" off: "what can you do" arrives as "what do".
    let asked = replaced!(&input.to_lowercase(), r"[^a-z0-9\s]", "g", " ");
    let asked = trim(&replaced!(&asked, r"\s+", "g", " ")).to_owned();
    let who = t == "who are you";
    if who || replaced!(&asked, "^(hey )?jarvis ", "", "") == "what can you do" {
        return Some(Route::says("what_can_you_do", me.what_i_can_do(who)));
    }
    CAPABILITY_LIST_PHRASES
        .contains(&t)
        .then(|| Route::says("list_capabilities", me.my_tools()))
}

fn time_and_state(t: &str, clock: &Clock) -> Option<Route> {
    let ask = t.strip_suffix(" jarvis").unwrap_or(t);
    if any(&TIME_QUESTION, ask) {
        return Some(Route::says("time", format!("It is {}, sir.", told(clock, "%I:%M %p"))));
    }
    if any(&DATE_QUESTION, ask) {
        return Some(Route::says(
            "date",
            format!("Today is {}, sir.", told(clock, "%A, %B %-d, %Y")),
        ));
    }
    // Read from the machine: it used to say "All systems are operational" without looking.
    if SYSTEM_STATUS_PHRASES.contains(&t) {
        return Some(Route::new("status"));
    }
    if DEV_STATUS_QUESTION.hits(t) {
        return Some(Route::new("dev_status"));
    }
    any(&APP_TROUBLE, t).then(|| Route::new("diagnose_app"))
}

/// JARVIS's own health and repair, and the second brain.
fn care(t: &str) -> Option<Route> {
    let kind = if any(&SELF_CHECK_FULL, t) {
        "self_check_full"
    } else if any(&SELF_CHECK_QUICK, t) {
        "health_check"
    } else if any(&REPAIR_REPORT, t) {
        "repair_report"
    } else if any(&STUCK_QUESTION, t) {
        "investigate_stuck"
    } else if REPAIR_STOP.hits(t) {
        "repair_stop"
    } else if PROPOSE_CODE_REPAIR.hits(t) {
        "propose_code_repair"
    } else if REPAIR_CONTINUE.hits(t) {
        "repair_continue"
    } else if any(&REPAIR_EXPLAIN, t) {
        "repair_explain_block"
    } else if any(&REPAIR_LAST, t) {
        "repair_last"
    } else if any(&HEAL, t) {
        "heal"
    } else {
        return second_brain(t);
    };
    Some(Route::new(kind))
}

fn second_brain(t: &str) -> Option<Route> {
    let (action, hit) = BRAIN.iter().find_map(|(action, rule)| Some((*action, rule.find(t)?)))?;
    let mut value = trim(hit.text(1)).to_owned();
    if action == "find_error" {
        value = replaced!(&value, r"^(?:this|that|the|an?)\s*", "", "");
        value = replaced!(&value, "^error$", "", "");
        value = trim(&replaced!(&value, r"\s*error$", "", "")).to_owned();
    }
    if matches!(action, "create_space" | "remember_preference" | "search")
        && (value.is_empty() || CONTEXT_PAYLOAD.hits(&value))
    {
        return None;
    }
    Some(Route {
        value: Some(value).filter(|value| !value.is_empty()),
        ..Route::new("memory_brain").at(action)
    })
}

/// The names an app is opened by, and the app. "you tube" is how it is heard.
/// "browser" is JARVIS's own Chrome; a browser named opens that browser (owner, 2026-10-27).
const APPS: &[(&str, &str)] = &[
    ("youtube", "youtube"),
    ("you tube", "youtube"),
    ("google", "google"),
    ("gmail", "gmail"),
    ("github", "github"),
    ("git hub", "github"),
    ("whatsapp", "whatsapp"),
    ("whats app", "whatsapp"),
    ("vscode", "vscode"),
    ("vs code", "vscode"),
    ("code", "vscode"),
    ("visual studio code", "vscode"),
    ("notepad", "notepad"),
    ("cmd", "cmd"),
    ("command prompt", "cmd"),
    ("terminal", "cmd"),
    ("calculator", "calculator"),
    ("calc", "calculator"),
    ("spotify", "spotify"),
    ("chrome", "chrome"),
    ("google chrome", "chrome"),
    ("firefox", "firefox"),
    ("mozilla firefox", "firefox"),
    ("edge", "edge"),
    ("microsoft edge", "edge"),
    ("browser", "chrome"),
    ("settings", "settings"),
    ("ms-settings", "settings"),
    ("downloads", "downloads"),
];

fn open_app(t: &str) -> Option<Route> {
    for order in ["open", "launch", "start"] {
        let Some((before, after)) = t.split_once(order) else {
            continue;
        };
        // A question or a "don't" is no order: "why you are open chrome" opened
        // Chrome again (owner's PC, 2026-12-12).
        if !(before.is_empty() || before.ends_with(' ')) || NOT_AN_ORDER.hits(before) {
            continue;
        }
        // "for me", "now" and the like, taken away one after the other.
        pattern!(
            FILLERS,
            r"\b(?:for me|please|the|a|right now|now|quickly|immediately|asap|up)\b",
            "g"
        );
        let name = FILLERS.replace(trim(after), "");
        let name = trim(&name);
        if let Some((_, app)) = APPS.iter().find(|(called, _)| *called == name) {
            return Some(Route::says("open_app", format!("Opening {app}, sir.")).at(*app));
        }
    }
    None
}
