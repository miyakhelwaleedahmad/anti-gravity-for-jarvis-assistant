/**
 * core/deterministicRoutes.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The deterministic pre-router: requests JARVIS answers without the LLM
 * (stop, greetings, time, open/close an app, status, browser tabs, "what's
 * running", app trouble, "continue what I was doing", agent and goal
 * commands, desktop searches). Moved out of core/orchestrator.ts (ARCH-01,
 * step 4); tests/routeGoldenTest.ts records the route for a fixed set of
 * phrases, with the "try again?" offer open and expired, and fails on any
 * difference.
 *
 * The one change in the move: whether the orchestrator's "Shall I try it
 * again?" offer still holds is passed in (`continueOfferOpen`) instead of
 * read from the orchestrator. Matching only; nothing here runs a tool.
 */

import { normalizeVoiceInput } from './voiceInput.js';
import { matchDesktopRoute } from './desktopRouting.js';
import { matchAgentRoute } from './agentRouting.js';
import { capabilitiesReply, capabilityListReply } from './replyText.js';
import { isEnableFullControlPhrase } from './fullControlPhrase.js';
import { howAreYou } from './selfCheck.js';

export interface DeterministicRoute { type: string; target?: string; reply: string; specialist?: string; value?: string }

// Voice #2 (owner's PC, 2026-11-06): in the follow-up window "ok thanks" and
// "thank you jar" went to the LLM planner as new requests, and "close jar"
// waited behind them. Thanks with a filler word or the wake word at the end
// are small talk; "jar" counts only here, where it can only be "Jarvis".
const THANKS = /^(?:(?:ok|okay|cool|alright) )?(?:thanks|thank you)(?: (?:jarvis|jar))?$/;
// JARVIS has no voice command that closes itself; this is said, nothing is done.
const CLOSE_JARVIS = /^close (?:jarvis|jar)$/;
const CLOSE_JARVIS_REPLY = "I can't close myself by voice, sir. Close my window or press Ctrl+C.";
// PC run 2026-11-29: "are you listening me" went to the planner and two model
// calls, 20 s for "Yes, sir, I am listening." Asking whether JARVIS hears you
// needs no model. Matched after the voice clean-up, which drops "can you"
// ("can you hear me" arrives as "hear me"). "are you there" stays the greeting.
// Also as Google STT hears it: "are you listen", "r u listening", "response me".
const PRESENCE_CHECK = /^(?:(?:hello|hi|hey) )?(?:jarvis )?(?:(?:(?:are|r) (?:you|u)|you) (?:listen(?:ing)?(?: to me| me)?|still listening|awake|still there|with me)|(?:do you )?hear me|you there|(?:respond|response|reply|answer)(?: to)? me)(?: jarvis)?$/;
const PRESENCE_REPLY = "Yes, sir. I'm listening.";

/** Answered from JARVIS's own health record (core/selfCheck.ts), never with a fixed "all is well". */
const HOW_ARE_YOU = /^(?:how (?:are|r) (?:you|u)(?: (?:doing|feeling))?(?: today| now)?|(?:are|r) (?:you|u) (?:ok|okay|alright|all right|fine))(?: jarvis| jar)?$/;

/** Routes that only say something: nothing to do, nothing to wait for. */
const SMALL_TALK_ROUTES = new Set(['simple_reply', 'greeting']);

/**
 * What a voice command heard while JARVIS is busy with a request does (Voice #2).
 * Small talk is ignored: run at once, it would cancel the request in progress
 * (orchestrator.process() aborts it), as "thank you" did. Other fast routes run
 * at once as before ("stop", "cancel", ...). Anything else waits in the queue.
 */
export function voiceWhileBusy(route: DeterministicRoute | null): 'ignore' | 'run' | 'queue' {
  if (!route) return 'queue';
  return SMALL_TALK_ROUTES.has(route.type) ? 'ignore' : 'run';
}

const CAPABILITY_LIST_PHRASES = new Set([
  'list your tools', 'list your capabilities', 'list all your tools', 'show your tools',
  'what tools do you have', 'which tools do you have',
]);

/** Questions about the browser's tabs, answered from browser_state without the LLM. */
const BROWSER_TABS_PHRASES = new Set([
  'what is open in chrome', 'whats open in chrome', 'what is open in my browser', 'whats open in my browser',
  'what is open in the browser', 'whats open in the browser', 'which tabs are open', 'what tabs are open',
  'what tabs do i have open', 'which tabs do i have open',
]);

/** "Close the browser": JARVIS's own Chrome only, after the owner confirms (D3). Wider phrasing is phase A3. */
const CLOSE_BROWSER_PHRASES = new Set([
  'close the browser', 'close browser', 'close chrome', 'close the chrome', 'close google chrome',
]);

/**
 * "close [the] <name> tab": a tab in JARVIS's own Chrome, by its name (phase
 * A3). 1–3 words of 2+ letters or digits ("github.com" keeps its dot); not
 * "all", "this", "current" and the like ("close current tab" has its own
 * route; "this tab" waits for phase A4, which removes the Ctrl+W fallback),
 * and not a filler word: the tab is found by a part of its title, so "close
 * the tab" must not close a tab whose title contains "the" (review R1).
 * Each word is at most 64 characters.
 */
const TAB_NAME_WORD = '[a-z0-9]+(?:\\.[a-z0-9]+)*';
const CLOSE_NAMED_TAB = new RegExp(`^close (?:the )?((?=[a-z0-9.]{2,64} )${TAB_NAME_WORD}(?: (?=[a-z0-9.]{2,64} )${TAB_NAME_WORD}){0,2}) tab$`);
// Whole words only: "com" in "github.com" is part of a name.
const NOT_A_TAB_NAME = new RegExp('(?<![a-z0-9.])(?:all|every|other|others|this|that|these|those|current|active|new|last|browser|chrome|and'
  + '|the|a|an|my|your|his|her|our|their|it|its|one|first|second|third|next|previous|prev|left|right|old|tab|tabs'
  // A piece of nearly every URL (review round 2, N1).
  + '|www|http|https|com|org|net)(?![a-z0-9.])');

/**
 * The tab on screen in JARVIS's Chrome (phase A4): with none on screen JARVIS
 * asks which; it never presses Ctrl+W into another browser window. "close
 * that tab" (a tab named earlier) is not one of them.
 */
const CLOSE_CURRENT_TAB_PHRASES = new Set([
  'close tab', 'close this tab', 'close the tab', 'close current tab', 'close the current tab',
  'close my tab', 'close active tab', 'close the active tab',
]);

/** "What's running?": open apps and local servers. */
const RUNNING_PHRASES = new Set([
  'whats running', 'what is running', 'whats running on my pc', 'what is running on my pc',
  'whats running on my computer', 'what is running on my computer', 'what apps are running',
]);

/** "What is (currently) open in my browser?" and the like (P13; the fixed phrases above stay). */
const BROWSER_TABS_QUESTION =
  /^(?:(?:whats|what is|what do i have)(?: currently| now)? open(?: right now| now)? (?:in|on) (?:my |the )?(?:browser|chrome|google chrome)|(?:what|which) tabs? (?:is|are|do i have)(?: currently| now)? open(?: right now| now)?(?: (?:in|on) (?:my |the )?(?:browser|chrome|google chrome))?)$/;

/** "Why isn't my application working?" and the like: diagnosed from real readings (P13). */
const APP_NOUN = '(?:app|application|website|web site|site|web app|webapp|backend|back end|frontend|front end|server|dev server|local server|web server|api|page|project)';
const NOT_WORKING = '(?:working|loading|responding|running|opening|starting|work|load|respond|run|open|start|up)';
const BROKEN = '(?:down|broken|failing|crashing|crashed|dead)';
const CHECK = '(?:(?:check|find out|tell me|see|figure out|look at|look into|investigate) )?';
const APP_TROUBLE: readonly RegExp[] = [
  new RegExp(`^${CHECK}why (?:is|isnt|does|doesnt|wont|cant|did|didnt) (?:my|the) ${APP_NOUN} (?:not )?(?:${NOT_WORKING}|${BROKEN})$`),
  new RegExp(`^${CHECK}why (?:my|the) ${APP_NOUN} (?:isnt|is not|doesnt|does not|wont|will not|cant|cannot|can not|didnt|did not) ${NOT_WORKING}$`),
  new RegExp(`^${CHECK}why (?:my|the) ${APP_NOUN} is ${BROKEN}$`),
  new RegExp(`^(?:my|the) ${APP_NOUN} (?:isnt|is not|doesnt|does not|wont|will not|cant|cannot|can not|stopped|has stopped) ${NOT_WORKING}$`),
  new RegExp(`^(?:my|the) ${APP_NOUN} (?:is |keeps |seems )?${BROKEN}$`),
  new RegExp(`^(?:whats|what is) (?:wrong|going on|the problem|the issue) with (?:my|the) ${APP_NOUN}$`),
  new RegExp(`^(?:fix|repair|debug|diagnose|troubleshoot) (?:my|the) ${APP_NOUN}$`),
  new RegExp(`^(?:is|are) (?:my|the) ${APP_NOUN} working$`),
];

/** "Continue what I was doing" and the like (P13), and the answers to its offer. */
const CONTINUE_QUESTION =
  /^(?:continue|resume|carry on with|pick up|go back to|get back to|keep going with) (?:what i was doing|where i left off|where we left off|what we were doing|my (?:last )?(?:task|work))$|^what was i doing$|^where was i$/;
const CONTINUE_YES = /^(?:yes|yes please|yeah|yep|try again|yes try again|go ahead)$/;
const CONTINUE_NO = /^(?:no|no thanks|nope|leave it|dont)$/;

/**
 * Questions about JARVIS itself (core/selfCheck.ts), read-only. They name JARVIS
 * ("yourself", "self check", "your health"): "system check" and "status" stay
 * the PC's status, and "fix my app" stays the app diagnosis.
 */
const SELF = '(?:yourself|your ?self|jarvis)';
const SELF_CHECK_QUICK: readonly RegExp[] = [
  new RegExp(`^(?:please )?(?:check|test|diagnose|examine|inspect) ${SELF}(?: now)?$`),
  /^(?:run |do |start )?(?:a |your )?(?:quick )?(?:self ?check|self ?test|self ?diagnostics?|helth check|health check)(?: on yourself)?(?: now)?$/,
  /^(?:check|whats|what is|how is) (?:your|jarvis) (?:health|status|condition)$/,
  /^(?:are you|is jarvis) (?:working|running) (?:properly|correctly|ok|okay|fine|right)$/,
  /^(?:what is|whats) wrong with (?:you|yourself|jarvis)$/,
  /^(?:do you|does jarvis) have (?:any )?(?:errors|problems|issues)$/,
];
const SELF_CHECK_FULL: readonly RegExp[] = [
  /^(?:run |do |start )?(?:a |your )?(?:full|complete|deep|thorough|detailed) (?:self ?check|self ?test|self ?diagnostics?|health check|helth check|check of yourself|diagnostic(?:s)?(?: of yourself)?)(?: now)?$/,
  new RegExp(`^(?:check|test|diagnose) ${SELF} (?:fully|completely|thoroughly|in full)$`),
  new RegExp(`^(?:check|test) (?:all|every part) of ${SELF}$`),
];
const REPAIR_REPORT: readonly RegExp[] = [
  /^(?:show|give|read|tell)(?: me)? (?:the |your |my )?(?:last |latest )?(?:repair|healing|self ?healing|fix) (?:report|results?|summary|log)$/,
  /^(?:repair|healing|self ?healing) (?:report|results?|summary|status)$/,
  /^what (?:did you|have you) (?:fix|fixed|repair|repaired)(?: (?:last|recently|today))?$/,
  // "your": "what are the open issues" may be a repository's issues.
  /^(?:whats|what is|what are) your (?:open|active|current) (?:issues|problems|errors)$/,
];
const STUCK_QUESTION: readonly RegExp[] = [
  /^why (?:are|r) (?:you|u) (?:stuck|frozen|hanging|hung|so slow|taking so long|not responding|not answering|waiting)$/,
  // BUG-12: as spoken, "why you are not responding to my voice": answered from
  // the real state (investigate_stuck), not with invented reasons.
  /^why (?:are you|you are|r u|u r|are u|you r|is jarvis|jarvis is) (?:not |no longer )(?:responding|answering|listening|replying|hearing me)(?: to (?:me|my voice|my commands?|what i say))?(?: anymore| now)?$/,
  /^why (?:dont|don't|do not|didnt|didn't|did not|wont|won't) (?:you|u) (?:respond|answer|listen|reply|hear me)(?: to (?:me|my voice|my commands?|what i say))?(?: anymore| now)?$/,
  // normalizeVoiceInput drops a trailing "for": "what are you waiting for" arrives as "… waiting".
  /^(?:what are you|what r u|are you) (?:stuck on|waiting for|waiting|stuck)$/,
  /^(?:are you|r u) (?:stuck|frozen|hanging|hung)$/,
  /^why (?:is it|is this) taking so long$/,
  /^what is taking (?:you )?so long$|^whats taking (?:you )?so long$/,
];

/**
 * Repair of JARVIS itself (core/repairRun.ts). Like the self-check, these name
 * JARVIS; "fix my app" stays the app diagnosis.
 */
const HEAL: readonly RegExp[] = [
  new RegExp(`^(?:please )?(?:heal|repair|fix|recover) ${SELF}(?: now)?$`),
  /^(?:go |move |switch )?(?:in|into|to) (?:self ?)?heal(?:ing)? mode$/,
  // Not a bare "healing": a fragment of speech must not start a repair.
  /^(?:start|begin|run) (?:self ?)?healing(?: mode)?$|^self ?healing(?: mode)?$|^healing mode$/,
  /^(?:start |begin |run )?(?:a )?self ?repair$/,
];
const REPAIR_LAST: readonly RegExp[] = [
  /^(?:fix|repair) (?:only )?(?:the |that )?(?:last|latest|current|previous) (?:problem|error|issue|failure)(?: only)?$/,
  /^(?:fix|repair) (?:only )?(?:that|this) (?:problem|error|issue|failure)$/,
];
/**
 * The second brain (core/tools/secondBrainTool.ts). A command that points at
 * something earlier in the conversation ("remember this preference", "a space
 * for this subject") is left to the planner, which has that context.
 */
const BRAIN: readonly { action: string; re: RegExp }[] = [
  { action: 'init', re: /^(?:initiali[sz]e|set ?up|start|create|build) (?:your |the |my )?second brain$/ },
  { action: 'review_inbox', re: /^(?:review|organi[sz]e|sort|check|go through|clean up)(?: and (?:organi[sz]e|sort|review))? (?:the |your )?memory inbox$/ },
  { action: 'organize', re: /^(?:organi[sz]e|tidy|tidy up|clean up|sort) (?:your |the )?(?:memory|memories|notes|second brain)$/ },
  { action: 'status', re: /^(?:check|test|verify) (?:your |the )?(?:memory|second brain|vault|obsidian|obsidian vault) connection$|^(?:is|are) (?:your )?(?:memory|second brain|obsidian|vault) connected$/ },
  { action: 'lessons', re: /^what (?:have you|did you) learn(?:ed|t)? from (?:your )?(?:previous |past |earlier |recent |the )?(?:failures|mistakes|errors)$/ },
  { action: 'unresolved', re: /^(?:show|list|tell|give)(?: me)? (?:the |your |all |all the |my )?(?:unresolved|open|active) errors$|^(?:what are|whats) (?:the |your )?unresolved errors$/ },
  { action: 'find_error', re: /^(?:find|show me|tell me|when was) (?:the )?last time (.+?) (?:happened|occurred|came up|appeared)$/ },
  { action: 'remember_preference', re: /^remember (?:this|my|that|the) preference (?:that |is )?(.+)$/ },
  { action: 'create_space', re: /^(?:create|make|start|add) (?:a )?(?:new )?memory space (?:for|about|on) (.+)$/ },
  { action: 'search', re: /^(?:search|look in|look through) (?:your |my )?(?:notes|second brain|vault|obsidian(?: vault)?)(?: for)? (.+)$/ },
];
const CONTEXT_PAYLOAD = /^(?:this|that|it|these|those)(?: subject| topic| one)?$/;

/** The words after a brain command, with the speaker's own casing (for remembered text). */
export function brainPayload(raw: string, action: string): string {
  if (action === 'remember_preference') return /preference\b\s*(?:that\s+|is\s+)?[:,-]?\s*(.+)$/i.exec(raw.trim())?.[1]?.trim() ?? '';
  return '';
}

/** Code repair is only ever proposed on a branch (core/codeRepair.ts), and needs a typed approval. */
const PROPOSE_CODE_REPAIR = /^(?:propose|prepare|write|draft|make) (?:a |the )?(?:code )?(?:fix|repair|patch)(?: for (?:the |that |this )?(?:last |latest |current )?(?:code )?(?:error|issue|problem|defect|bug))?$|^(?:fix|repair) your (?:own )?code$/;
const REPAIR_CONTINUE = /^(?:continue|resume|carry on with) (?:the |your )?(?:repair|healing|self ?repair)$/;
const REPAIR_STOP = /^(?:stop|cancel|abort|end|quit) (?:the |your )?(?:healing|repair|repairing|self ?repair|self ?healing)(?: mode)?$/;
const REPAIR_EXPLAIN: readonly RegExp[] = [
  /^why (?:cant|cannot|can not|couldnt|could not|didnt|did not|wont) (?:you|u) (?:fix|repair|heal) (?:it|that|this|yourself)$/,
  /^why (?:is|was) (?:the )?(?:repair|healing) (?:blocked|stuck|failing|not working)$/,
  /^what (?:is|was) blocking (?:the )?(?:repair|healing)$/,
];

/** "status" and its plain variants: answered from system_overview. */
const SYSTEM_STATUS_PHRASES = new Set([
  'status', 'system status', 'pc status', 'computer status', 'system check',
  'how is my pc', 'how is my computer', 'how is my pc doing', 'how is my computer doing',
  'how is my system doing', 'how is the system doing',
]);

/**
 * Questions about the time or the date, after punctuation is dropped ("what's" is
 * "whats"; normalizeVoiceInput has already collapsed spaces and dropped a leading
 * "jarvis", "can you" and a trailing "please"). Whole-sentence only: "what time is
 * my meeting" and "tell me the time in london" still go to the planner. Bare
 * fragments ("what time", "the date") are left out: they may be JARVIS's own
 * words heard back (N-PC10, review T5). "what date is this" is left out too: it may
 * be about a document or photo on screen (review T15).
 */
const TIME_QUESTION = [
  /^what time is (it|this)( now| right now)?$/,
  /^(do you know )?what time it is$/,
  /^(whats|what is) the (current )?time( now| right now)?$/,
  /^tell me (the )?(current )?time( now)?$/,
  /^tell me what time (it is|is it|is)( now)?$/,
  /^give me the time$/,
  /^(current time|time now|time)$/,
];
const DATE_QUESTION = [
  /^(whats|what is) the (current )?date( today)?$/,
  /^(what|which) day is (it|today|this)( today)?$/,
  /^(what|which) date is (it|today)( today)?$/,
  /^tell me what day it is$/,
  /^(whats|what is) todays date$/,
  /^(whats|what is) today$/,
  /^(todays date|current date)$/,
  /^tell me (the |todays )?date( today)?$/,
];

/** "Is my backend running?" and the like: answered from dev_status. */
const DEV_STATUS_QUESTION =
  /^(is|are) (my|the) (backend|frontend|api|server|servers|dev server|development server|local server|app server) (still )?(running|up|on)$|^(what|which) (local |dev |development )?servers are running$|^check (my|the) (dev |local )?servers$/;

/** Words before "open / launch / start" that make the sentence a question or a "don't". */
const NOT_AN_ORDER = /^(?:why|what|how|when|where|who|which|did|didnt|do|does|doesnt|dont|is|isnt|are|arent|was|wasnt|were|have|has|had|should|never)\b/;

/**
 * ⚡ Fast-path for known "open/launch/start X", greetings, status, time commands.
 * Returns a DeterministicRoute structure if matched; null means fall through to LLM.
 */
export function matchDeterministicCommand(input: string, continueOfferOpen = false): DeterministicRoute | null {
  const normalized = normalizeVoiceInput(input);
  const clean = normalized.toLowerCase().replace(/[^a-z0-9\s]/g, '').trim();

  // 1. Stop / Interrupt commands
  if (clean === 'stop' || clean === 'cancel' || clean === 'jarvis stop' || clean === 'jarvis cancel') {
    return { type: 'stop', reply: 'Stopped, sir.' };
  }
  if (clean === 'pause') {
    return { type: 'stop', reply: 'Paused, sir.' };
  }
  if (clean === 'resume') {
    return { type: 'stop', reply: 'Resuming, sir.' };
  }
  if (clean === 'shutdown') {
    return { type: 'stop', reply: 'Shutting down, sir.' };
  }

  // ── Agents (core/agents): status questions, stopping, research ──────────
  // A delegated task keeps the user's own words (case and all), minus the wake word.
  const agentRoute = matchAgentRoute(clean, input.trim().replace(/^(?:(?:hey|ok|okay)\s+)?jarvis[\s,.:!-]+/i, '').replace(/[\s,]+please[.!?]*$/i, ''));
  if (agentRoute) return agentRoute;

  // YouTube and site searches on screen, and what is trending (core/desktopRouting.ts).
  const desktop = matchDesktopRoute(input);
  if (desktop) return { type: desktop.type, target: JSON.stringify(desktop), reply: '' };

  // ── Pre-defined Mappings ──────────────────────────────────────────────────
  if (clean === 'close youtube') {
    return { type: 'close_browser_tab', target: 'youtube', reply: 'Closing YouTube, sir.' };
  }
  const namedTab = CLOSE_NAMED_TAB.exec(normalized.toLowerCase().replace(/[^a-z0-9\s.]/g, '').trim());
  if (namedTab && !NOT_A_TAB_NAME.test(namedTab[1]!)) {
    return { type: 'close_browser_tab', target: namedTab[1]!, reply: `Closing the ${namedTab[1]} tab, sir.` };
  }
  if (CLOSE_CURRENT_TAB_PHRASES.has(clean)) {
    return { type: 'close_current_tab', reply: 'Closing current tab, sir.' };
  }
  if (clean === 'close notepad') {
    return { type: 'close_app', target: 'notepad', reply: 'Closing Notepad, sir.' };
  }
  if (CLOSE_BROWSER_PHRASES.has(clean)) {
    return { type: 'close_browser', reply: 'Closed JARVIS\'s Chrome, sir. Your own Chrome was not touched.' };
  }
  if (clean === 'close current window') {
    return { type: 'close_current_window', reply: 'Closing current window, sir.' };
  }
  if (clean === 'what is open') {
    return { type: 'get_system_state', reply: 'Checking what is open, sir.' };
  }
  if (BROWSER_TABS_PHRASES.has(clean) || BROWSER_TABS_QUESTION.test(clean)) {
    return { type: 'get_browser_tabs', reply: 'Checking open Chrome tabs, sir.' };
  }
  if (RUNNING_PHRASES.has(clean)) {
    return { type: 'whats_running', reply: '' };
  }
  if (CONTINUE_QUESTION.test(clean)) {
    return { type: 'continue_work', reply: '' };
  }
  // The answer to "Shall I try it again?", while that offer holds.
  if (continueOfferOpen) {
    if (CONTINUE_YES.test(clean)) return { type: 'continue_confirmed', reply: '' };
    if (CONTINUE_NO.test(clean)) return { type: 'continue_declined', reply: 'Understood, sir. I will leave it.' };
  }
  if (clean === 'is youtube open') {
    return { type: 'is_tab_open', target: 'youtube', reply: 'Checking if YouTube is open, sir.' };
  }
  // Near-misses too ("enable full controll mode"); the approval is still asked.
  if (isEnableFullControlPhrase(clean)) {
    return { type: 'enable_full_control_session', reply: 'Enabling full control mode, sir.' };
  }

  // 2. Simple conversational phrases (no Groq)
  const simplePhrases: Record<string, string> = {
    'thank you': 'Anytime, sir.',
    'thanks': 'Anytime, sir.',
    'good morning': 'Good morning, sir.',
    'good evening': 'Good evening, sir.',
    'good night': 'Good night, sir.',
    'okay': 'Understood.',
    'ok': 'Understood.',
    // Nothing is waiting for an answer here (a pending approval takes "yes"
    // before routing): "Confirmed." suggested that something was approved.
    'yes': 'Understood, sir. Nothing is waiting for your approval.',
    'no': 'Understood.',
  };
  if (clean in simplePhrases) {
    return { type: 'simple_reply', reply: simplePhrases[clean] };
  }
  if (HOW_ARE_YOU.test(clean)) {
    return { type: 'simple_reply', reply: howAreYou() };
  }
  if (THANKS.test(clean)) {
    return { type: 'simple_reply', reply: 'Anytime, sir.' };
  }
  if (CLOSE_JARVIS.test(clean)) {
    return { type: 'simple_reply', reply: CLOSE_JARVIS_REPLY };
  }

  const greetings = ['hello', 'hi', 'hey', 'are you there', 'jarvis hello', 'jarvis hi'];
  if (greetings.includes(clean)) {
    return { type: 'greeting', reply: 'Hello, sir. How may I assist you today?' };
  }
  if (PRESENCE_CHECK.test(clean)) {
    return { type: 'simple_reply', reply: PRESENCE_REPLY };
  }

  // 3. Capabilities / Identity — from the tool registry, not a fixed sentence.
  // "can you" is stripped as filler above, so "what can you do" arrived as
  // "what do", never matched, and went to the LLM.
  const asked = input.toLowerCase().replace(/[^a-z0-9\s]/g, ' ').replace(/\s+/g, ' ').trim()
    .replace(/^(hey )?jarvis /, '');
  if (asked === 'what can you do' || clean === 'who are you') {
    return { type: 'what_can_you_do', reply: capabilitiesReply(clean === 'who are you') };
  }
  if (CAPABILITY_LIST_PHRASES.has(clean)) {
    return { type: 'list_capabilities', reply: capabilityListReply() };
  }

  // 4. Time and date, from the PC clock. Only three exact wordings used to match;
  //    the rest went to the planner, which tried powershell and was refused (N-PC10).
  //    In English whatever the PC's regional format: the voice is English (review T2).
  //    "jarvis" at the end ("what's the time, jarvis") is dropped here only (review T3).
  const clockAsk = clean.replace(/ jarvis$/, '');
  if (TIME_QUESTION.some((pattern) => pattern.test(clockAsk))) {
    const timeStr = new Date().toLocaleTimeString('en-US', { hour: '2-digit', minute: '2-digit' });
    return { type: 'time', reply: `It is ${timeStr}, sir.` };
  }
  if (DATE_QUESTION.some((pattern) => pattern.test(clockAsk))) {
    const dateStr = new Date().toLocaleDateString('en-US', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
    return { type: 'date', reply: `Today is ${dateStr}, sir.` };
  }

  // 5. System status, read from the machine. It used to answer "All systems
  //    are operational" without looking at anything.
  if (SYSTEM_STATUS_PHRASES.has(clean)) {
    return { type: 'status', reply: '' };
  }
  if (DEV_STATUS_QUESTION.test(clean)) {
    return { type: 'dev_status', reply: '' };
  }
  // "Why isn't my application working?": diagnosed, repaired through the
  // registry where a repair is known, and checked again (P13).
  if (APP_TROUBLE.some((pattern) => pattern.test(clean))) {
    return { type: 'diagnose_app', reply: '' };
  }

  // 5b. Questions about JARVIS itself: read-only answers (core/selfCheck.ts).
  if (SELF_CHECK_FULL.some((re) => re.test(clean))) return { type: 'self_check_full', reply: '' };
  if (SELF_CHECK_QUICK.some((re) => re.test(clean))) return { type: 'health_check', reply: '' };
  if (REPAIR_REPORT.some((re) => re.test(clean))) return { type: 'repair_report', reply: '' };
  if (STUCK_QUESTION.some((re) => re.test(clean))) return { type: 'investigate_stuck', reply: '' };
  if (REPAIR_STOP.test(clean)) return { type: 'repair_stop', reply: '' };
  if (PROPOSE_CODE_REPAIR.test(clean)) return { type: 'propose_code_repair', reply: '' };
  if (REPAIR_CONTINUE.test(clean)) return { type: 'repair_continue', reply: '' };
  if (REPAIR_EXPLAIN.some((re) => re.test(clean))) return { type: 'repair_explain_block', reply: '' };
  if (REPAIR_LAST.some((re) => re.test(clean))) return { type: 'repair_last', reply: '' };
  if (HEAL.some((re) => re.test(clean))) return { type: 'heal', reply: '' };
  for (const { action, re } of BRAIN) {
    const m = re.exec(clean);
    if (!m) continue;
    let value = (m[1] ?? '').trim();
    if (action === 'find_error') value = value.replace(/^(?:this|that|the|an?)\s*/, '').replace(/^error$/, '').replace(/\s*error$/, '').trim();
    if ((action === 'create_space' || action === 'remember_preference' || action === 'search') && (!value || CONTEXT_PAYLOAD.test(value))) break;
    return { type: 'memory_brain', target: action, reply: '', ...(value ? { value } : {}) };
  }

  // 6. Help
  if (clean === 'help') {
    return { type: 'help', reply: 'I can assist you with local automation, calculations, and general queries. Just say the word, sir.' };
  }

  // 7. open_app aliases
  const ALIASES: Record<string, string> = {
    'youtube':          'youtube',
    'you tube':         'youtube',   // FIX: Whisper split-word fallback
    'google':           'google',
    'gmail':            'gmail',
    'github':           'github',
    'git hub':          'github',    // FIX: Whisper split-word fallback
    'whatsapp':         'whatsapp',
    'whats app':        'whatsapp',
    'vscode':           'vscode',
    'vs code':          'vscode',
    'code':             'vscode',
    'visual studio code': 'vscode',
    'notepad':          'notepad',
    'cmd':              'cmd',
    'command prompt':   'cmd',
    'terminal':         'cmd',
    'calculator':       'calculator',
    'calc':             'calculator',
    'spotify':          'spotify',
    'chrome':           'chrome',
    'google chrome':    'chrome',
    'firefox':          'firefox',
    'mozilla firefox':  'firefox',
    'edge':             'edge',
    'microsoft edge':   'edge',      // a browser named opens that browser (owner, 2026-10-27)
    'browser':          'chrome',    // the generic word: JARVIS's own Chrome (owner, Q1)
    'settings':         'settings',
    'ms-settings':      'settings',
    'downloads':        'downloads',
  };

  const triggers = ['open', 'launch', 'start'];
  for (const trigger of triggers) {
    const idx = clean.indexOf(trigger);
    if (idx === -1) continue;
    // Ensure trigger is a whole word at start or preceded by space
    if (idx > 0 && clean[idx - 1] !== ' ') continue;
    // A question or a "don't" is not an order: "why you are open chrome"
    // opened Chrome again (owner's PC, 2026-12-12). The planner answers those.
    if (NOT_AN_ORDER.test(clean.substring(0, idx))) continue;

    const afterTrigger = clean.substring(idx + trigger.length).trim();
    // Strip filler words — extended list to handle natural speech variants:
    // "open youtube for me" / "open youtube now" / "open youtube right now"
    const stripped = afterTrigger
      .replace(/\bfor me\b/g, '')
      .replace(/\bplease\b/g, '')
      .replace(/\bthe\b/g, '')
      .replace(/\ba\b/g, '')
      .replace(/\bright now\b/g, '')
      .replace(/\bnow\b/g, '')
      .replace(/\bquickly\b/g, '')
      .replace(/\bimmediately\b/g, '')
      .replace(/\basap\b/g, '')
      .replace(/\bup\b/g, '')
      .trim();

    for (const [alias, target] of Object.entries(ALIASES)) {
        // Exact match: stripped is exactly the alias
        if (stripped === alias) {
          return { type: 'open_app', target, reply: `Opening ${target}, sir.` };
        }
        // Prefix match: alias followed by a space
        if (stripped.startsWith(alias + ' ')) {
          const remainder = stripped.substring(alias.length).trim()
            .replace(/\bfor me\b/g, '')
            .replace(/\bplease\b/g, '')
            .replace(/\bthe\b/g, '')
            .replace(/\ba\b/g, '')
            .trim();
          if (remainder === '') {
            return { type: 'open_app', target, reply: `Opening ${target}, sir.` };
          }
        }
      }
  }
  return null;
}
