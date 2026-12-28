//! Which tools a model is offered for a sentence, eight at most, and whether
//! the sentence needs the long context (`core/planningToolSelection.ts`).
//! Offering a tool permits nothing: the guard judges every call.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::{Pattern, any};
use jarvis_base::{hits, pattern, replaced, rules};
use serde::Serialize;

use super::browser::{self, Browser};
use super::input::{is_full_control, normal};
use super::{camera, delegation, liking};
use crate::honesty::requested_action;

pattern!(
    CAPABILITY_QUESTION,
    r"\b(what|which) (tools|capabilities)\b|\bwhat can you do\b|\byour (tools|capabilities|abilities)\b|\blist (your |all )?(tools|capabilities)\b"
);
pattern!(
    /// Questions the planner should get system, server or git tools for.
    SYSTEM_QUESTION, r"\b(cpu|processor|memory|ram|disk|storage|free space|uptime|ip address|network address)\b");
pattern!(
    DEV_QUESTION,
    r"\b(port|ports|localhost|backend|frontend|dev server|server running|servers running)\b"
);
pattern!(
    GIT_QUESTION,
    r"\b(git|commit|commits|branch|uncommitted|repository|repo|diff)\b"
);
pattern!(
    /// Any request that names the project with a change word (review E15): git_overview, read-only,
    /// so the planner can look before it answers ("I do not have access to your project" came from the fallback).
    PROJECT_WORDS, r"\b(?:my|the|this) (?:project|code|repo|repository)\b");
pattern!(CHANGE_WORDS, r"\b(?:chang\w*|new|modif\w*|updat\w*|diff)\b");
pattern!(
    /// "Set my Chrome as default browser", "which browser is my default?" (core/tools/browserSettingsTool.ts).
    DEFAULT_BROWSER, r"\bdefault\b.*\bbrowser\b|\bbrowser\b.*\bdefault\b");
pattern!(
    /// "Use Obscura to research …", "open … in Obscura" (core/tools/obscuraBrowserTools.ts): only when Obscura is named (Phase E).
    OBSCURA_NAMED, r"\bobscura\b");
pattern!(
    /// Phase F: a page or site in the words, for Obscura as the request's browser.
    WEB_ADDRESS, r"\b[a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:com|org|net|io|dev|edu|gov|co|info|ai)\b|\bwikipedia\b|\bwebsites?\b");
pattern!(READ_WORDS, r"\b(read|summari[sz]e|title|links?|what does it say)\b");
/// JARVIS Chrome's page tools: not offered while Obscura is the request's browser (they would refuse).
#[rustfmt::skip]
const JARVIS_CHROME_PAGE_TOOLS: &[&str] = &[
    "browser_state", "browser_read_page", "browser_page_structure", "browser_navigate", "browser_tab",
    "browser_click", "browser_type", "browser_select", "browser_scroll", "browser_screenshot", "browser_download",
    "browser_upload",
];
pattern!(
    /// "Show me GitHub results for X": GitHub's results page on screen, not only its API.
    GITHUB_ON_SCREEN, r"\b(?:show|display|see)\b|\bon (?:my |the )?screen\b|\bopen\b.*\bsearch\b");
pattern!(
    BROWSER_QUESTION,
    r"\b(browser|tab|tabs|web ?page|page|website|site|chrome|link|links|form|button)\b"
);
pattern!(
    FILE_ACTION,
    r"\b(files?|folders?|directory|rename|move|delete|trash|restore|compare)\b"
);
pattern!(
    GIT_ACTION,
    r"\b(git|commit|commits|branch|branches|push|repo|repository)\b"
);
pattern!(
    /// "stop my web server" did not offer `dev` (P13): the server may have a name.
    DEV_ACTION, r"\b(tests?|build|lint|typecheck|type check|dev server|(?:start|stop|restart) (?:the |my )?(?:[a-z]+ )?server|npm|pnpm|script|scripts)\b");
pattern!(
    /// Whether JARVIS may speak without being asked (core/firstWords.ts).
    pub QUIET_WORDS, r"\b(?:quiet mode|be quiet|(?:do not|don ?t|never|may|can|could|you) (?:you )?(?:speak|talk) (?:first|unless|without|by yourself|on your own)|speak(?:ing)? first)\b");
pattern!(
    /// What JARVIS should improve in itself, and whether a repair helped. "We" only at the end: "should we improve my essay" is something else.
    pub IMPROVE_WORDS, r"\b(?:improve yourself|(?:you|jarvis) (?:should |could |must |need to )?improve|improvements|(?:we (?:should|could|can|must|need to)|(?:should|could|can|must) we) improve(?=\W*$)|what (?:keeps|is always) (?:failing|breaking|going wrong)|what fails (?:often|most|again)|(?:did|does|has) the (?:last )?(?:repair|fix) (?:help|helped|work|worked)|write (?:that|the|this) proposal)\b");
pattern!(
    SELF_QUESTION,
    r"\b(?:yourself|your (?:health|errors?|issues|problems|status|repairs?)|self ?check|self ?test|(?:are|were) you (?:stuck|broken|ok|okay))\b"
);
pattern!(
    TROUBLE_WORDS,
    r"\b(not working|isnt working|doesnt work|wont load|not loading|broken|crash(?:ed|es|ing)?|(?:is|went|keeps going) down|error page|blank page|failing)\b"
);
pattern!(
    /// Pressing or typing in a Windows app, a dialog or a window (P14).
    DESKTOP_UI, r"\b(dialog|window|notepad|calculator|explorer|settings|app|application|program|desktop|popup|pop up|message box|installer)\b");
pattern!(
    UI_ACTION_WORDS,
    r"\b(click|press|tap|type|fill|enter|select|choose|tick|check|uncheck|focus)\b"
);
pattern!(
    SCREENSHOT_WORDS,
    r"\b(screenshot|screen shot|capture (?:the |my )?screen|picture of (?:the |my )?screen)\b"
);
pattern!(
    /// Questions about this PC's hardware and software the other tools do not answer (P14).
    WINDOWS_QUESTION, r"\b(gpu|graphics card|video card|display|displays|monitor|monitors|screen resolution|resolution|sound device|audio device|speakers?|microphones?|mic|webcam|camera|cameras|installed|programs|services?|listening|which program|what program)\b");
pattern!(
    /// "What is on my screen": the open windows, which JARVIS may always read. The planner took PowerShell for it,
    /// which asks for approval (owner's PC, 2026-12-27; speech recognition heard "what you are saying at my screen").
    SCREEN_QUESTION, r"\b(?:what|which|whats|tell me)\b.*\b(?:on|at|in) (?:my|the|this) (?:screen|display|monitor|desktop)\b");
/// The whole sentence, nothing before or after: the camera and the notifications have words that offered other tools.
const POLITE: &str = r"(?:(?:hey |ok )?jarvis )?(?:please )?";
const PANEL: &str =
    r"(?:the |my )?(?:notifications?(?: (?:bar|panel|cent(?:er|re)))?|action cent(?:er|re))(?: please)?";
pattern!(
    ONE,
    format!(
        r"^{POLITE}(open|close) (?:the |my )?(?:((?:web ?cam ?)?camera|web ?cam)(?: app)?|notification settings)(?: please)?$"
    )
);
pattern!(
    OPEN_PANEL,
    format!(r"^{POLITE}(?:open|show(?: me)?|maximi[sz]e) {PANEL}$")
);
pattern!(CLOSE_PANEL, format!(r"^{POLITE}close {PANEL}$"));
pattern!(
    BROWSER_CONTEXT,
    r"\b(browser|tab|tabs|web ?page|page|website|site|chrome|link|links|form|button|field|box|url|address)\b"
);
pattern!(
    /// A question about what was asked or done before.
    HISTORY_QUESTION, r"\bwhat (did|have) you (just )?(do|done|run|change|changed)\b|\b(recent|last|your) (actions|commands|tool calls)\b|\baction history\b|\b(what|when|which) (did|have) (i|we) (last )?(ask|asked|do|done|work|talk|say|said|tell|told)\b|\bwhat (were|was) (i|we) (doing|working on|talking about) \w");
pattern!(
    /// A question about the owner that a remembered fact answers: home, birthday, family, what they like or once said.
    pub ABOUT_THE_OWNER, r"\b(where|when) (do|did|was|were|am|have) i (live|lived|born|work|worked|study|studied|from|move|moved)\b|\bhow old am i\b|\bwho (is|was|are) my \w|\bwhat(s| is| was| are| were) my (old |new |previous |last )?(name|birthday|age|address|home|job|hobby|hobbies|favou?rite|wife|husband|brother|sister|father|mother|son|daughter|friend|blood|phone|car|university|school|college)\b|\bdid i (say|tell)\b|\bwhat do i (like|love|hate|prefer|eat)\b");
pattern!(
    /// A story, poem, joke, riddle or song for JARVIS to make up itself. On the
    /// owner's PC (2026-11-30) "tell me a story about the moon" matched no tool
    /// words, was offered the default set with web_search, and was answered with
    /// a search result (night-time weather).
    pub CREATIVE_REQUEST, r"\b(tell|write|make|compose|create|sing|recite|give|read)\b(?:\s+[\w']+){0,4}?\s+(stor(?:y|ies)|poems?|jokes?|riddles?|songs?|limericks?|haikus?|tales?|fables?|rhymes?)\b");
pattern!(
    /// …unless it also asks for something a tool does: save or send it, a file, a
    /// search, the web. Phrases, not single words: a story about a door that would
    /// not open, a poem about Google or kids who play is still only a story
    /// (second review finding on PR #19).
    CREATIVE_NEEDS_TOOL, r"\b(?:save|send|email|copy|paste|print)\s+(?:it|this|that|them)\b|\b(?:to|in|into|from|on)\s+(?:a |an |the |my )?(?:files?|folders?|documents?|desktop|clipboard|notepad)\b|\b[\w-]+\.(?:txt|md|docx?|pdf)\b|\bsearch (?:for|the|online|on|google)\b|\blook ?up\b|\b(?:on|from) (?:the )?(?:web|internet|google|you ?tube)\b|\bonline\b");
pattern!(
    /// Where one request asks for two things: "tell me a joke and then close notepad".
    CLAUSE_BREAK, r"\s*(?:[,;]|\band then\b|\band also\b|\bafter that\b|\bthen\b|\balso\b|\bplus\b|\band\b)\s*");
pattern!(
    /// Words before a statement that are not part of it: "well, I love cricket".
    OPENING_WORDS, r"^(?:(?:ok|okay|well|yes|yeah|no|oh|hey|jarvis|sir|also|actually|then|by the way|you know) )+");
/// One thing in front of the owner, not a lasting fact: "I love this song", "I like the second one", "I love you".
const ONE_THING: &str =
    r"(?:this|that|these|those|it|its|them|him|her|you|your|yours|the|how|what|when|where|who|if)\b";
pattern!(
    NOT_AN_ANSWER,
    r"^(?:no|nope|nah|never ?mind|nothing|cancel|forget|what|whats|which|who|whos|when|where|why|how|is|are|do|does|did|can|could|will|show|search|find|tell|give|check|look|turn|set|go|read)\b"
);
rules!(
    /// Questions about recent changes in the project. Questions only: "undo my changes" is none.
    CHANGES_QUESTION,
    [
        // "change" and "changes", too: that is how it was heard on the owner's PC.
        (r"\bwhat(?:s| has| have)? chang(?:e|ed|es) in (?:my|the|this) (?:project|code|repo|repository|files?)\b"),
        (r"\bwhat (?:did|have) i changed?\b"),
        (r"\bwhat changes did i make\b"),
        (r"\b(?:show|list|tell)(?: me)? (?:my |the )?(?:recent |latest )?(?:code )?changes\b"),
        (r"\bany changes in (?:my|the|this) (?:project|code|repo|repository)\b"),
    ]
);
static BROWSER_ACTIONS: LazyLock<Vec<(Pattern, &str)>> = LazyLock::new(|| {
    [
        (r"\b(click|press|tap|tick|check|uncheck)\b", "browser_click"),
        (r"\b(type|fill|enter|write|search for)\b", "browser_type"),
        (r"\b(select|choose|pick)\b", "browser_select"),
        (r"\bscroll\b", "browser_scroll"),
        (
            r"\b(go back|go forward|back|forward|reload|refresh|navigate|go to|open)\b",
            "browser_navigate",
        ),
        (r"\b(new tab|switch|close)\b", "browser_tab"),
        (r"\b(screenshot|screen shot)\b", "browser_screenshot"),
        (r"\bdownload\b", "browser_download"),
        (r"\b(upload|attach)\b", "browser_upload"),
    ]
    .map(|(rule, tool)| (Pattern::fixed(rule, ""), tool))
    .into()
});
pattern!(
    /// A lasting fact the owner tells about themself, at the start of a part of
    /// the sentence ("I'm" is "im" here). Not a wish ("I want …"), not a state of
    /// the moment ("I'm tired"), and no phone number, address or password: those
    /// are kept only when the owner says "remember".
    OWNER_FACT,
    [
        format!(
            r"i (?:(?:really|also|just|still|now|truly|absolutely|always|do) )*(?:love|like|enjoy|prefer|adore|hate|dislike|detest|(?:do not|dont|no longer|never) (?:love|like|enjoy|eat|drink)|cannot stand|cant stand) (?!{ONE_THING})[a-z0-9]"
        ),
        "i (?:live|work|study|was born|grew up) (?:in|at|for|as|on|near|with) [a-z0-9]".into(),
        format!("i (?:speak|play|drive|study|own) (?!{ONE_THING})[a-z0-9]"),
        r"i have (?:a|an|one|two|three|four|five|[0-9]+) (?:[a-z]+ )?(?:cats?|dogs?|pets?|sons?|daughters?|kids?|child|children|brothers?|sisters?|siblings?|cars?|bikes?|allergy|allergies)\b".into(),
        r"(?:im|i am) (?:not )?(?:an? (?!bit\b|little\b|lot\b)|allergic to |from |married|single|engaged|vegetarian|vegan|[0-9]+ years old)".into(),
        "my (?:favou?rite|preferred) (?:[a-z0-9]+ ){1,3}(?:is|are) [a-z0-9]".into(),
        "my (?:[a-z]+ )?(?:name|nickname|birthday|date of birth|age|job|profession|hobby|hobbies|hometown|religion|diet) (?:is|are) [a-z0-9]".into(),
    ]
    .iter()
    .fold(String::new(), |all: String, one: &String| if all.is_empty() { format!("^(?:{one}") } else { format!("{all}|{one}") })
        + ")"
);

/// The one thing to open or close, when that is all the owner asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AppAction {
    pub action: &'static str,
    pub target: &'static str,
}

/// "Open my webcam", "close the notifications".
pub fn one_app(input: &str) -> Option<AppAction> {
    let t = replaced!(&normal(input), r"[?!.,]+", "g", " ");
    let t = trim(&replaced!(&t, r"\s+", "g", " ")).to_owned();
    if OPEN_PANEL.hits(&t) || CLOSE_PANEL.hits(&t) {
        return Some(AppAction {
            action: if OPEN_PANEL.hits(&t) { "open" } else { "close" },
            target: "notifications",
        });
    }
    let hit = ONE.find(&t)?;
    Some(AppAction {
        action: if hit.text(1) == "open" { "open" } else { "close" },
        target: if hit.group(2).is_some() {
            "camera"
        } else {
            "notification settings"
        },
    })
}

/// "Open chrome" and "what time is it" need no memory and no history.
pub fn needs_long_context(input: &str) -> bool {
    rules!(
        SIMPLE,
        [
            (r"^(open|launch|start)\s+[a-z0-9 ]{1,40}$"),
            (r"^(close|stop|pause|resume)\b"),
            (r"^(what time is it|time|status|system status|help)$"),
            (r"^(is .+ open|what is open|what is open in chrome)$"),
        ]
    );
    let t = normal(input);
    !t.is_empty() && !any(&SIMPLE, &t)
}

fn states_a_fact(input: &str) -> bool {
    pattern!(PARTS, r"[,;.!?\n]|\b(?:and|but|because|so)\b");
    let t = input.to_lowercase();
    PARTS
        .split(&t)
        .into_iter()
        .flatten()
        .any(|part| OWNER_FACT.hits(&OPENING_WORDS.replace(&normal(part), "")))
}

/// The last thing JARVIS said was a question about what to remember, and this
/// is a short answer: "Tell me the object and I'll save it to memory" … "red".
fn answers_memory_question(clean: &str, last_said: Option<&str>) -> bool {
    if clean.is_empty()
        || clean.split(' ').count() > 6
        || NOT_AN_ANSWER.hits(clean)
        || requested_action(clean).is_some()
    {
        return false;
    }
    last_said.is_some_and(|said| {
        hits!(r"\b(?:remember|memory)\b", "i", said)
            && hits!(r"\?|\b(?:tell me|let me know|fill in|give me|say)\b", "i", said)
    })
}

/// What the choice depends on besides the sentence.
pub struct Around<'a> {
    /// The tool exists and can run on this computer.
    pub has: &'a dyn Fn(&str) -> bool,
    /// The camera knows the owner's face.
    pub face_known: bool,
    /// The browser of the task under way.
    pub task_browser: Option<Browser>,
    pub default_browser: Browser,
    /// What JARVIS said last.
    pub last_said: Option<&'a str>,
}

/// Offered at most.
const MOST: usize = 8;

/// The tools in the order they are offered, each once.
struct Offer<'a, 'b> {
    around: &'a Around<'b>,
    tools: Vec<&'static str>,
}

impl Offer<'_, '_> {
    fn add(&mut self, when: bool, tools: &[&'static str]) {
        if when {
            for tool in tools {
                if !self.tools.contains(tool) && (self.around.has)(tool) {
                    self.tools.push(tool);
                }
            }
        }
    }
}

pub fn offered(input: &str, around: &Around<'_>) -> Vec<&'static str> {
    offer(input, around, false)
}

/// `part`: the rest of a sentence whose other part is dealt with.
fn offer(input: &str, around: &Around<'_>, part: bool) -> Vec<&'static str> {
    const OBSCURA: [&str; 5] = [
        "obscura_browse",
        "obscura_read",
        "obscura_tabs",
        "obscura_wait",
        "obscura_view",
    ];
    let clean = normal(input);
    let t = clean.as_str();

    // Something for JARVIS's memory in the owner's words. A story asked in the
    // same breath is made up by the model; another part picks its own tools.
    if !part && !liking::detect(input).is_nothing() && (around.has)("memory_brain") {
        // The owner's words, and not `t`: the cleaning drops the commas.
        let lower = input.to_lowercase();
        let rest: Vec<&str> = liking::clauses(&lower)
            .into_iter()
            .filter(|p| liking::detect(p).is_nothing() && !CREATIVE_REQUEST.hits(&normal(p)))
            .collect();
        let mut tools = vec!["memory_brain"];
        if !rest.is_empty() {
            tools.extend(offer(&rest.join(" and "), around, true));
        }
        tools.truncate(MOST);
        return tools;
    }
    // Made up by the model: a search would answer something nobody asked. The
    // other part of the sentence still picks its tools ("… and then close notepad").
    if !part && CREATIVE_REQUEST.hits(t) && !CREATIVE_NEEDS_TOOL.hits(t) {
        let rest: Vec<&str> = CLAUSE_BREAK
            .split(t)
            .into_iter()
            .flatten()
            .filter(|p| !trim(p).is_empty() && !CREATIVE_REQUEST.hits(p))
            .collect();
        return if rest.is_empty() {
            Vec::new()
        } else {
            offer(&rest.join(" and "), around, true)
        };
    }

    let mut o = Offer {
        around,
        tools: Vec::new(),
    };
    // Offered the list of cameras as well, a model listed them and opened nothing.
    o.add(!part && one_app(input).is_some(), &["control_app"]);
    if o.tools.is_empty() {
        // Alone: with the memory tools beside it, "remember my face" would be noted as a fact.
        o.add(
            !part && camera::face(input, around.face_known).is_some(),
            &["owner_face"],
        );
    }
    if !o.tools.is_empty() {
        return o.tools;
    }

    o.add(DEFAULT_BROWSER.hits(t), &["browser_settings"]);
    o.add(OBSCURA_NAMED.hits(t), &OBSCURA);
    // Obscura as the browser of the request without being named. The owner's own
    // words: the cleaning drops the apostrophe of "jarvis's chrome".
    let browser = browser::named_in(input)
        .or(around.task_browser)
        .unwrap_or(around.default_browser);
    let in_obscura = browser == Browser::Obscura;
    let about_a_page = BROWSER_QUESTION.hits(t)
        || BROWSER_CONTEXT.hits(t)
        || WEB_ADDRESS.hits(t)
        || (around.task_browser == Some(Browser::Obscura) && READ_WORDS.hits(t));
    o.add(in_obscura && about_a_page, &OBSCURA);

    o.add(CAPABILITY_QUESTION.hits(t), &["list_capabilities"]);
    o.add(HISTORY_QUESTION.hits(t), &["action_history"]);
    o.add(
        hits!(
            r"\b(research|investigate|compare|comparison|in the background|delegate|specialist)\b",
            t
        ) || delegation::fit(t).delegate,
        &["delegate_task"],
    );
    o.add(
        delegation::is_about_a_goal(t),
        &["goal_create", "goal_status", "goal_control"],
    );
    let words = t.split(' ').count();
    o.add(
        hits!(r"\byou ?tube\b", t) && hits!(r"\b(search|find|play|watch|video|videos|results|look)\b", t) && words > 2,
        &["youtube_search", "youtube_play"],
    );
    o.add(
        hits!(
            r"\b(news|latest|headlines|trending|this week|today'?s|developments)\b",
            t
        ),
        &["news_search"],
    );
    o.add(
        hits!(r"\b(trending|popular)\b", t) && hits!(r"\b(you ?tube|videos?)\b", t),
        &["youtube_trending"],
    );
    // A site's results on the screen, with something to search for.
    o.add(
        hits!(
            r"\b(google|bing|wikipedia|amazon|reddit|stack ?overflow|duckduckgo)\b",
            t
        ) && hits!(
            r"\b(?:open|go to|show)\b.*\bsearch\b|\bsearch \w+ for \w+|\bsearch .+ on \w+",
            t
        ) && words >= 4,
        &["site_search"],
    );
    let github = hits!(r"\bgithub\b", t);
    o.add(
        github && hits!(r"\b(search|results?|find)\b", t) && GITHUB_ON_SCREEN.hits(t),
        &["site_search"],
    );
    o.add(
        hits!(r"\b(agents?|sub ?agents|workers?)\b", t),
        &["agent_status", "cancel_agent_task"],
    );
    o.add(
        github
            && hits!(
                r"\b(find|search|projects?|repos?|repositor(?:y|ies)|librar(?:y|ies))\b",
                t
            ),
        &["github_search", "github_repo"],
    );

    let ends = hits!(r"\b(close|kill|stop|terminate|exit|minimi[sz]e|maximi[sz]e)\b", t);
    let launches = !ends
        && hits!(
            r"\b(open|launch|start|run|app|application|desktop|whatsapp|youtube|chrome|calculator|vscode|code|notepad|spotify|browser|gmail|github)\b",
            t
        );
    let searches = hits!(r"\b(search|lookup|find|internet|online|research)\b", t);
    o.add(launches, &["open_app", "control_app"]);
    // Closing comes first, so that the limit never drops the tools that can do it.
    // A tab is closed with the tab tools: given "youtube", the window tools would
    // close the whole window. JARVIS's own Chrome is closed after asking.
    let tab = ends && hits!(r"\btabs?\b", t);
    let closes_browser = hits!(r"\b(close|kill|exit|quit)\b", t) && hits!(r"\b(browser|chrome)\b", t);
    if tab || closes_browser {
        o.add(true, &["control_browser", "browser_tab"]);
        // "Close notepad and chrome": the other thing is an app.
        o.add(
            closes_browser && hits!(r"\band\b", t),
            &["control_app", "control_window"],
        );
    } else {
        o.add(ends, &["control_app", "control_window"]);
    }

    let on_a_page = BROWSER_CONTEXT.hits(t);
    if on_a_page {
        for (rule, tool) in BROWSER_ACTIONS.iter() {
            o.add(rule.hits(t), &[tool]);
        }
    }

    o.add(
        DESKTOP_UI.hits(t) && UI_ACTION_WORDS.hits(t),
        &["ui_elements", "ui_action"],
    );
    o.add(SCREENSHOT_WORDS.hits(t) && !on_a_page, &["screenshot"]);
    o.add(hits!(r"\b(clipboard|copied|paste)\b", t), &["clipboard"]);
    o.add(camera::asks_for_photo(input), &["take_photo"]);
    o.add(camera::look(input).is_some(), &["look_through_camera"]);
    let screen = SCREEN_QUESTION.hits(t);
    o.add(WINDOWS_QUESTION.hits(t) || screen, &["windows_overview"]);

    o.add(FILE_ACTION.hits(t), &["files"]);
    let git = GIT_ACTION.hits(t);
    o.add(git, &["git"]);
    o.add(git && hits!(r"\bpush\b", t), &["git_push"]);
    o.add(DEV_ACTION.hits(t), &["dev"]);
    o.add(TROUBLE_WORDS.hits(t), &["diagnose_app"]);

    // Tools that only look come after those that act, and before the long lists below.
    o.add(SYSTEM_QUESTION.hits(t), &["system_overview"]);
    o.add(DEV_QUESTION.hits(t), &["dev_status"]);
    o.add(
        GIT_QUESTION.hits(t) || any(&CHANGES_QUESTION, t) || (PROJECT_WORDS.hits(t) && CHANGE_WORDS.hits(t)),
        &["git_overview"],
    );
    o.add(
        BROWSER_QUESTION.hits(t),
        &["browser_state", "browser_read_page", "browser_page_structure"],
    );
    o.add(SELF_QUESTION.hits(t), &["self_check"]);
    o.add(QUIET_WORDS.hits(t), &["speak_first"]);
    o.add(IMPROVE_WORDS.hits(t), &["improvements"]);

    o.add(
        searches || (!launches && hits!(r"\b(google|web|internet|online|research)\b", t)),
        &["web_search", "deep_search"],
    );
    o.add(
        hits!(r"\b(weather|forecast|temperature|rain|humidity)\b", t),
        &["get_weather"],
    );
    o.add(
        hits!(r"\b(file|folder|read|write|save|edit|create)\b", t),
        &["read_file", "write_file", "control_file"],
    );
    o.add(
        hits!(r"\b(keyboard|type|press|key|hotkey|shortcut)\b", t),
        &["control_keyboard"],
    );
    o.add(
        hits!(r"\b(mouse|click|right click|double click|scroll|drag|cursor)\b", t),
        &["control_mouse"],
    );
    o.add(
        hits!(r"\b(kill|process|task|pid|stop app|terminate)\b", t),
        &["control_process"],
    );
    // In a question about the screen the word "screen" is no reason to offer it.
    let without_screen = if screen {
        replaced!(t, r"\bscreen\b", "g", "")
    } else {
        t.to_owned()
    };
    o.add(
        hits!(
            r"\b(screenshot|screen|volume|mute|service|network|disk|powershell|settings|system control)\b",
            &without_screen
        ),
        &["control_system"],
    );
    o.add(
        hits!(r"\b(window|minimize|maximize|resize|move window|close window)\b", t),
        &["control_window"],
    );
    o.add(
        hits!(r"\b(tab|browser|url|open url|close tab|refresh)\b", t),
        &["control_browser"],
    );
    o.add(hits!(r"\b(cancel|abort|stop action)\b", t), &["cancel_current_action"]);
    o.add(
        hits!(r"\b(full control|admin|permission|level 2|session)\b", t)
            || is_full_control(&replaced!(t, r"[^a-z0-9\s]", "g", "")),
        &[
            "enable_full_control_session",
            "disable_full_control_session",
            "get_permission_status",
        ],
    );
    o.add(
        hits!(
            r"\b(system|status|pc|computer|windows|chrome|browser|app|running|open apps|active window)\b",
            t
        ),
        &[
            "get_system_info",
            "get_system_state",
            "get_pc_state",
            "get_open_apps",
            "get_active_window",
            "get_browser_tabs",
            "is_app_open",
            "is_tab_open",
        ],
    );
    if hits!(r"\b(memory|remember|recall|forget|relation|preference)\b", t) {
        o.add(true, &["search_memory", "save_relation"]);
        o.add(
            hits!(r"\bforget\b", t) && !hits!(r"\b(?:do not|don ?t|never|did you) forget\b", t),
            &["forget_memory"],
        );
    } else {
        o.add(ABOUT_THE_OWNER.hits(t), &["search_memory"]);
    }
    o.add(
        hits!(
            r"\b(code|explain|debug|typescript|javascript|python|error|stack trace)\b",
            t
        ),
        &["explain_code", "read_file"],
    );
    o.add(
        hits!(r"\b(command|terminal|shell|npm|pnpm|npx|git|test|build|tsc)\b", t),
        &["run_command"],
    );
    // Nothing fits: tools to answer from, never a shell and never a launch.
    let nothing = o.tools.is_empty() && !part;
    o.add(nothing, &["list_capabilities", "web_search", "get_system_info"]);

    // Added to the others, and first, so that the limit keeps it. It permits
    // nothing: the owner is asked before a fact is kept.
    let mut tools = o.tools;
    let keeps = states_a_fact(input) || (!part && answers_memory_question(t, around.last_said));
    if keeps && (around.has)("save_relation") {
        tools.retain(|tool| *tool != "save_relation");
        tools.insert(0, "save_relation");
    }
    if in_obscura && tools.contains(&"obscura_browse") {
        tools.retain(|tool| !JARVIS_CHROME_PAGE_TOOLS.contains(tool));
    }
    tools.truncate(MOST);
    tools
}
