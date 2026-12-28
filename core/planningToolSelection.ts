/**
 * core/planningToolSelection.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Which tools the planner is offered for a request, and whether the request
 * needs the heavy planning context. Moved out of core/orchestrator.ts
 * unchanged (ARCH-01, step 2); tests/routeGoldenTest.ts records the answers
 * for a fixed set of phrases and fails on any difference.
 *
 * Only tools the registry holds are offered, at most 8. The planner decides;
 * offering a tool grants nothing (the risk engine and approval gate still
 * apply to every call).
 */

import { toolRegistryV2 } from './toolRegistryV2.js';
import { isEnableFullControlPhrase } from './fullControlPhrase.js';
import { delegationFit, goalIntent } from './delegationRouting.js';
import { normalizeVoiceInput } from './voiceInput.js';
import { browserNamedIn, currentTaskBrowser, defaultBrowser } from './browserChoice.js';
import { detectMemory, splitClauses } from '../memory/memoryIntelligence.js';
import { requestedAction } from './actionHonesty.js';

const CAPABILITY_QUESTION =
  /\b(what|which) (tools|capabilities)\b|\bwhat can you do\b|\byour (tools|capabilities|abilities)\b|\blist (your |all )?(tools|capabilities)\b/;

/** Questions the planner should get system, server or git tools for. */
const SYSTEM_QUESTION = /\b(cpu|processor|memory|ram|disk|storage|free space|uptime|ip address|network address)\b/;
const DEV_QUESTION = /\b(port|ports|localhost|backend|frontend|dev server|server running|servers running)\b/;
const GIT_QUESTION = /\b(git|commit|commits|branch|uncommitted|repository|repo|diff)\b/;
// Questions about recent changes in the project (phase A5e review E1, E10, E11): they reached the
// fallback, which no longer offers a shell. Questions only: "undo my changes" is not one.
const CHANGES_QUESTION = new RegExp([
  // "change" / "changes" too: speech-to-text gave "what change in my project" on the owner's PC.
  /\bwhat(?:s| has| have)? chang(?:e|ed|es) in (?:my|the|this) (?:project|code|repo|repository|files?)\b/.source,
  /\bwhat (?:did|have) i changed?\b/.source,
  /\bwhat changes did i make\b/.source,
  /\b(?:show|list|tell)(?: me)? (?:my |the )?(?:recent |latest )?(?:code )?changes\b/.source,
  /\bany changes in (?:my|the|this) (?:project|code|repo|repository)\b/.source,
].join('|'));
// Any request that names the project with a change word (review E15): git_overview, read-only,
// so the planner can look before it answers ("I do not have access to your project" came from the fallback).
const PROJECT_WORDS = /\b(?:my|the|this) (?:project|code|repo|repository)\b/;
const CHANGE_WORDS = /\b(?:chang\w*|new|modif\w*|updat\w*|diff)\b/;
/** "Set my Chrome as default browser", "which browser is my default?" (core/tools/browserSettingsTool.ts). */
const DEFAULT_BROWSER = /\bdefault\b.*\bbrowser\b|\bbrowser\b.*\bdefault\b/;
/** "Use Obscura to research …", "open … in Obscura" (core/tools/obscuraBrowserTools.ts): only when Obscura is named (Phase E). */
const OBSCURA_NAMED = /\bobscura\b/;
/** Phase F: a page or site in the words, for Obscura as the request's browser. */
const WEB_ADDRESS = /\b[a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:com|org|net|io|dev|edu|gov|co|info|ai)\b|\bwikipedia\b|\bwebsites?\b/;
const READ_WORDS = /\b(read|summari[sz]e|title|links?|what does it say)\b/;
/** JARVIS Chrome's page tools: not offered while Obscura is the request's browser (they would refuse). */
const JARVIS_CHROME_PAGE_TOOLS = new Set([
  'browser_state', 'browser_read_page', 'browser_page_structure', 'browser_navigate', 'browser_tab', 'browser_click',
  'browser_type', 'browser_select', 'browser_scroll', 'browser_screenshot', 'browser_download', 'browser_upload',
]);
/** "Show me GitHub results for X": GitHub's results page on screen, not only its API. */
const GITHUB_ON_SCREEN = /\b(?:show|display|see)\b|\bon (?:my |the )?screen\b|\bopen\b.*\bsearch\b/;
const BROWSER_QUESTION = /\b(browser|tab|tabs|web ?page|page|website|site|chrome|link|links|form|button)\b/;
const FILE_ACTION = /\b(files?|folders?|directory|rename|move|delete|trash|restore|compare)\b/;
const GIT_ACTION = /\b(git|commit|commits|branch|branches|push|repo|repository)\b/;
// "stop my web server" did not offer `dev` (P13): the server may have a name.
const DEV_ACTION = /\b(tests?|build|lint|typecheck|type check|dev server|(?:start|stop|restart) (?:the |my )?(?:[a-z]+ )?server|npm|pnpm|script|scripts)\b/;
/** Whether JARVIS may speak without being asked (core/firstWords.ts). */
export const QUIET_WORDS = /\b(?:quiet mode|be quiet|(?:do not|don ?t|never|may|can|could|you) (?:you )?(?:speak|talk) (?:first|unless|without|by yourself|on your own)|speak(?:ing)? first)\b/;
/** What JARVIS should improve in itself, and whether a repair helped. "We" only at the end: "should we improve my essay" is something else. */
export const IMPROVE_WORDS = /\b(?:improve yourself|(?:you|jarvis) (?:should |could |must |need to )?improve|improvements|(?:we (?:should|could|can|must|need to)|(?:should|could|can|must) we) improve(?=\W*$)|what (?:keeps|is always) (?:failing|breaking|going wrong)|what fails (?:often|most|again)|(?:did|does|has) the (?:last )?(?:repair|fix) (?:help|helped|work|worked)|write (?:that|the|this) proposal)\b/;
const SELF_QUESTION = /\b(?:yourself|your (?:health|errors?|issues|problems|status|repairs?)|self ?check|self ?test|(?:are|were) you (?:stuck|broken|ok|okay))\b/;
const TROUBLE_WORDS = /\b(not working|isnt working|doesnt work|wont load|not loading|broken|crash(?:ed|es|ing)?|(?:is|went|keeps going) down|error page|blank page|failing)\b/;
/** Pressing or typing in a Windows app, a dialog or a window (P14). */
const DESKTOP_UI = /\b(dialog|window|notepad|calculator|explorer|settings|app|application|program|desktop|popup|pop up|message box|installer)\b/;
const UI_ACTION_WORDS = /\b(click|press|tap|type|fill|enter|select|choose|tick|check|uncheck|focus)\b/;
const SCREENSHOT_WORDS = /\b(screenshot|screen shot|capture (?:the |my )?screen|picture of (?:the |my )?screen)\b/;
/** Questions about this PC's hardware and software the other tools do not answer (P14). */
const WINDOWS_QUESTION = /\b(gpu|graphics card|video card|display|displays|monitor|monitors|screen resolution|resolution|sound device|audio device|speakers?|microphones?|mic|webcam|camera|cameras|installed|programs|services?|listening|which program|what program)\b/;
/**
 * "What is on my screen": the open windows, which JARVIS may always read. The planner took PowerShell for it,
 * which asks for approval (owner's PC, 2026-12-27; speech recognition heard "what you are saying at my screen").
 */
export const SCREEN_QUESTION = /\b(?:what|which|whats|tell me)\b.*\b(?:on|at|in) (?:my|the|this) (?:screen|display|monitor|desktop)\b/;
/** "What do you see", "what am I holding": one look through the camera (core/tools/cameraTool.ts). */
const LOOK_WORDS = new RegExp([
  'what (?:do|can) you see(?= *$| (?:now|right now|here|in front of (?:you|the camera)|around|through|with the camera|in (?:my|the) room))',
  '^(?:can you |do you )?see (?:me|us)(?= *$| (?:now|right now|here))', // "can you" is taken off as politeness
  'look at (?:me|us|this|my hands?)(?= *$| (?:now|and|with|through))',
  '(?:look|see) (?:through|with|from) (?:the|my|your) (?:camera|webcam)',
  'use (?:the|my|your) (?:camera|webcam)',
  'in front of (?:the|my|your) (?:camera|webcam)',
  'what (?:am i|im|i am) holding',
  'what(?:s| is) (?:this )?in my hands?',
].map((w) => `(?:${w})`).join('|'));
const NOT_LOOK = /\b(?:dont|don ?t|do not|never|not|stop|screen|display|monitor|desktop|page|website|tabs?|window|code|file|folder|document)\b/;

/** Whether the owner asks JARVIS to look through the camera. The camera goes on only for such words. */
export function asksToLook(input: string): boolean {
  const clean = normalizeVoiceInput(input).toLowerCase().replace(/[?!.,']+/g, ' ').replace(/\s+/g, ' ').trim();
  return LOOK_WORDS.test(clean) && !NOT_LOOK.test(clean);
}

/** The whole sentence, nothing before or after: the camera and the notifications have words that offered other tools. */
const POLITE = '(?:(?:hey |ok )?jarvis )?(?:please )?';
const PANEL = '(?:the |my )?(?:notifications?(?: (?:bar|panel|cent(?:er|re)))?|action cent(?:er|re))(?: please)?';
const OPEN_ONE = new RegExp(`^${POLITE}open (?:the |my )?(?:((?:web ?cam ?)?camera|web ?cam)(?: app)?|notification settings)(?: please)?$`);
const OPEN_PANEL = new RegExp(`^${POLITE}(?:open|show(?: me)?|maximi[sz]e) ${PANEL}$`);
const CLOSE_PANEL = new RegExp(`^${POLITE}close ${PANEL}$`);

/** "Open my webcam", "close the notifications": the control_app call, when that is all the owner asks for. Other apps have their own ways. */
export function oneAppAction(input: string): { action: 'open' | 'close'; target: 'camera' | 'notifications' | 'notification settings' } | undefined {
  const clean = normalizeVoiceInput(input).toLowerCase().replace(/[?!.,]+/g, ' ').replace(/\s+/g, ' ').trim();
  if (OPEN_PANEL.test(clean)) return { action: 'open', target: 'notifications' };
  if (CLOSE_PANEL.test(clean)) return { action: 'close', target: 'notifications' };
  const m = OPEN_ONE.exec(clean);
  return m ? { action: 'open', target: m[1] ? 'camera' : 'notification settings' } : undefined;
}

const BROWSER_CONTEXT = /\b(browser|tab|tabs|web ?page|page|website|site|chrome|link|links|form|button|field|box|url|address)\b/;
const BROWSER_ACTIONS: ReadonlyArray<readonly [RegExp, string]> = [
  [/\b(click|press|tap|tick|check|uncheck)\b/, 'browser_click'],
  [/\b(type|fill|enter|write|search for)\b/, 'browser_type'],
  [/\b(select|choose|pick)\b/, 'browser_select'],
  [/\bscroll\b/, 'browser_scroll'],
  [/\b(go back|go forward|back|forward|reload|refresh|navigate|go to|open)\b/, 'browser_navigate'],
  [/\b(new tab|switch|close)\b/, 'browser_tab'],
  [/\b(screenshot|screen shot)\b/, 'browser_screenshot'],
  [/\bdownload\b/, 'browser_download'],
  [/\b(upload|attach)\b/, 'browser_upload'],
];

/** A question about what was asked or done before. */
const HISTORY_QUESTION =
  /\bwhat (did|have) you (just )?(do|done|run|change|changed)\b|\b(recent|last|your) (actions|commands|tool calls)\b|\baction history\b|\b(what|when|which) (did|have) (i|we) (last )?(ask|asked|do|done|work|talk|say|said|tell|told)\b|\bwhat (were|was) (i|we) (doing|working on|talking about) \w/;
/** A question about the owner that a remembered fact answers: home, birthday, family, what they like or once said. */
export const ABOUT_THE_OWNER =
  /\b(where|when) (do|did|was|were|am|have) i (live|lived|born|work|worked|study|studied|from|move|moved)\b|\bhow old am i\b|\bwho (is|was|are) my \w|\bwhat(s| is| was| are| were) my (old |new |previous |last )?(name|birthday|age|address|home|job|hobby|hobbies|favou?rite|wife|husband|brother|sister|father|mother|son|daughter|friend|blood|phone|car|university|school|college)\b|\bdid i (say|tell)\b|\bwhat do i (like|love|hate|prefer|eat)\b/;

export function shouldUseHeavyContext(input: string): boolean {
  const clean = normalizeVoiceInput(input).toLowerCase();
  if (!clean) return false;

  const simplePatterns = [
    /^(open|launch|start)\s+[a-z0-9 ]{1,40}$/,
    /^(close|stop|pause|resume)\b/,
    /^(what time is it|time|status|system status|help)$/,
    /^(is .+ open|what is open|what is open in chrome)$/,
  ];

  return !simplePatterns.some((pattern) => pattern.test(clean));
}

/**
 * A story, poem, joke, riddle or song for JARVIS to make up itself. On the
 * owner's PC (2026-11-30) "tell me a story about the moon" matched no tool
 * words, was offered the default set with web_search, and was answered with
 * a search result (night-time weather).
 */
export const CREATIVE_REQUEST = /\b(tell|write|make|compose|create|sing|recite|give|read)\b(?:\s+[\w']+){0,4}?\s+(stor(?:y|ies)|poems?|jokes?|riddles?|songs?|limericks?|haikus?|tales?|fables?|rhymes?)\b/;
/**
 * …unless it also asks for something a tool does: save or send it, a file, a
 * search, the web. Phrases, not single words: a story about a door that would
 * not open, a poem about Google or kids who play is still only a story
 * (second review finding on PR #19).
 */
const CREATIVE_NEEDS_TOOL = /\b(?:save|send|email|copy|paste|print)\s+(?:it|this|that|them)\b|\b(?:to|in|into|from|on)\s+(?:a |an |the |my )?(?:files?|folders?|documents?|desktop|clipboard|notepad)\b|\b[\w-]+\.(?:txt|md|docx?|pdf)\b|\bsearch (?:for|the|online|on|google)\b|\blook ?up\b|\b(?:on|from) (?:the )?(?:web|internet|google|you ?tube)\b|\bonline\b/;
/** Where one request asks for two things: "tell me a joke and then close notepad". */
const CLAUSE_BREAK = /\s*(?:[,;]|\band then\b|\band also\b|\bafter that\b|\bthen\b|\balso\b|\bplus\b|\band\b)\s*/;

/** Words before a statement that are not part of it: "well, I love cricket". */
const OPENING_WORDS = /^(?:(?:ok|okay|well|yes|yeah|no|oh|hey|jarvis|sir|also|actually|then|by the way|you know) )+/;
/** One thing in front of the owner, not a lasting fact: "I love this song", "I like the second one", "I love you". */
const ONE_THING = '(?:this|that|these|those|it|its|them|him|her|you|your|yours|the|how|what|when|where|who|if)\\b';
/**
 * A lasting fact the owner states about himself or herself, at the start of a
 * part of the sentence, as normalizeVoiceInput() leaves it ("I'm" → "im").
 * Requests ("I want …", "I'd like …") and states of the moment ("I'm tired")
 * are not. No phone number, address or password: those are kept only when the
 * owner says "remember".
 */
const OWNER_FACT = new RegExp(`^(?:${[
  `i (?:(?:really|also|just|still|now|truly|absolutely|always|do) )*(?:love|like|enjoy|prefer|adore|hate|dislike|detest|(?:do not|dont|no longer|never) (?:love|like|enjoy|eat|drink)|cannot stand|cant stand) (?!${ONE_THING})[a-z0-9]`,
  'i (?:live|work|study|was born|grew up) (?:in|at|for|as|on|near|with) [a-z0-9]',
  'i (?:speak|play|drive|study|own) (?!' + ONE_THING + ')[a-z0-9]',
  'i have (?:a|an|one|two|three|four|five|[0-9]+) (?:[a-z]+ )?(?:cats?|dogs?|pets?|sons?|daughters?|kids?|child|children|brothers?|sisters?|siblings?|cars?|bikes?|allergy|allergies)\\b',
  '(?:im|i am) (?:not )?(?:an? (?!bit\\b|little\\b|lot\\b)|allergic to |from |married|single|engaged|vegetarian|vegan|[0-9]+ years old)',
  'my (?:favou?rite|preferred) (?:[a-z0-9]+ ){1,3}(?:is|are) [a-z0-9]',
  'my (?:[a-z]+ )?(?:name|nickname|birthday|date of birth|age|job|profession|hobby|hobbies|hometown|religion|diet) (?:is|are) [a-z0-9]',
].join('|')})`);

function statesOwnerFact(input: string): boolean {
  return input.toLowerCase().split(/[,;.!?\n]|\b(?:and|but|because|so)\b/)
    .some((p) => OWNER_FACT.test(normalizeVoiceInput(p).replace(OPENING_WORDS, '')));
}

const NOT_AN_ANSWER = /^(?:no|nope|nah|never ?mind|nothing|cancel|forget|what|whats|which|who|whos|when|where|why|how|is|are|do|does|did|can|could|will|show|search|find|tell|give|check|look|turn|set|go|read)\b/;
/**
 * A short answer to JARVIS's own question about what to remember (owner's PC,
 * 2026-12-24): "Tell me the object and I'll save it to memory" … "red".
 * `history` ends with JARVIS's last reply, or with `input` after it.
 */
function answersMemoryQuestion(clean: string, history: readonly ConversationLine[]): boolean {
  if (!clean || clean.split(' ').length > 6 || NOT_AN_ANSWER.test(clean) || requestedAction(clean)) return false;
  const last = history[history.length - 1]?.role === 'user' ? history[history.length - 2] : history[history.length - 1];
  return last?.role === 'assistant' && /\b(?:remember|memory)\b/i.test(last.content)
    && /\?|\b(?:tell me|let me know|fill in|give me|say)\b/i.test(last.content);
}

export interface ConversationLine { role: string; content: string }

/** `history`: the last lines of the conversation, for a short answer to JARVIS's question. */
export function selectPlanningToolNames(input: string, part = false, history: readonly ConversationLine[] = []): string[] {
  const clean = normalizeVoiceInput(input).toLowerCase();
  const requested = new Set<string>();

  // Something for JARVIS's memory in the owner's words ("I like funny stories",
  // "what are my story preferences", "forget my story preferences"):
  // memory_brain, whose learn action runs the memory lifecycle
  // (memory/memoryIntelligence.ts). A story asked in the same breath is made up
  // by the model; another part of the request still picks its own tools.
  if (!part && detectMemory(input).op !== 'none' && toolRegistryV2.has('memory_brain') && !toolRegistryV2.unavailableBecause('memory_brain')) {
    // Split the owner's words, not `clean`: the voice clean-up drops the commas (review finding on PR #23).
    const rest = splitClauses(input.toLowerCase())
      .filter((p) => detectMemory(p).op === 'none' && !CREATIVE_REQUEST.test(normalizeVoiceInput(p).toLowerCase())).join(' and ');
    return ['memory_brain', ...(rest ? selectPlanningToolNames(rest, true) : [])].slice(0, 8);
  }

  // Made up by the model: the creative part picks no tools (a web search or
  // the weather tool would answer something that was not asked). Another
  // part of the same request still picks its own ("… and then close
  // notepad"), with no default set (review finding on PR #19).
  if (!part && CREATIVE_REQUEST.test(clean) && !CREATIVE_NEEDS_TOOL.test(clean)) {
    const rest = clean.split(CLAUSE_BREAK).filter((p) => p.trim() && !CREATIVE_REQUEST.test(p)).join(' and ');
    return rest ? selectPlanningToolNames(rest, true) : [];
  }

  // Only tools that can run on this computer (phase A5e, TRA-09): a Windows-only
  // tool is not offered elsewhere, and takes no place in the 8 below.
  const addIfRegistered = (...names: string[]) => {
    for (const name of names) {
      if (toolRegistryV2.has(name) && !toolRegistryV2.unavailableBecause(name)) requested.add(name);
    }
  };

  // Offered the list of cameras as well, the model listed them and opened nothing (owner's PC, 2026-12-27).
  if (!part && oneAppAction(input)) {
    addIfRegistered('control_app');
    if (requested.size) return [...requested];
  }

  // The default browser is a setting, not a page to open: its tool comes first.
  if (DEFAULT_BROWSER.test(clean)) addIfRegistered('browser_settings');
  // Named by the owner: Obscura's tools first, so the eight-tool limit keeps them.
  if (OBSCURA_NAMED.test(clean)) addIfRegistered('obscura_browse', 'obscura_read', 'obscura_tabs', 'obscura_wait', 'obscura_view');
  // Phase F: Obscura as the request's browser without being named (the task's
  // browser, then the default; words naming another browser win).
  const taskBrowser = currentTaskBrowser();
  // The owner's own words: the clean-up drops the apostrophe of "jarvis's chrome".
  const obscuraIsBrowser = (browserNamedIn(input) ?? taskBrowser ?? defaultBrowser()) === 'obscura';
  if (obscuraIsBrowser && (BROWSER_QUESTION.test(clean) || BROWSER_CONTEXT.test(clean) || WEB_ADDRESS.test(clean) || (taskBrowser === 'obscura' && READ_WORDS.test(clean)))) {
    addIfRegistered('obscura_browse', 'obscura_read', 'obscura_tabs', 'obscura_wait', 'obscura_view');
  }

  if (CAPABILITY_QUESTION.test(clean)) {
    addIfRegistered('list_capabilities');
  }
  if (HISTORY_QUESTION.test(clean)) {
    addIfRegistered('action_history');
  }
  // Larger work for the specialist agents, and questions about them (core/agents):
  // offered when the request is substantial (core/delegationRouting.ts); the planner decides.
  if (/\b(research|investigate|compare|comparison|in the background|delegate|specialist)\b/.test(clean) || delegationFit(clean).delegate) {
    addIfRegistered('delegate_task');
  }
  // Goals the Goal Runtime keeps working on (core/goalTools.ts).
  if (goalIntent(clean)) {
    addIfRegistered('goal_create', 'goal_status', 'goal_control');
  }
  // YouTube on screen; news and trending in the background.
  if (/\byou ?tube\b/.test(clean) && /\b(search|find|play|watch|video|videos|results|look)\b/.test(clean) && clean.split(/\s+/).length > 2) {
    addIfRegistered('youtube_search', 'youtube_play');
  }
  if (/\b(news|latest|headlines|trending|this week|today'?s|developments)\b/.test(clean)) {
    addIfRegistered('news_search');
  }
  if (/\b(trending|popular)\b/.test(clean) && /\b(you ?tube|videos?)\b/.test(clean)) {
    addIfRegistered('youtube_trending');
  }
  // A site's results on screen: "open Wikipedia and search for X", "search X on Amazon" (with a query, not "search Google").
  if (/\b(google|bing|wikipedia|amazon|reddit|stack ?overflow|duckduckgo)\b/.test(clean)
    && /\b(?:open|go to|show)\b.*\bsearch\b|\bsearch \w+ for \w+|\bsearch .+ on \w+/.test(clean) && clean.split(/\s+/).length >= 4) {
    addIfRegistered('site_search');
  }
  if (/\bgithub\b/.test(clean) && /\b(search|results?|find)\b/.test(clean) && GITHUB_ON_SCREEN.test(clean)) {
    addIfRegistered('site_search');
  }
  if (/\b(agents?|sub ?agents|workers?)\b/.test(clean)) {
    addIfRegistered('agent_status', 'cancel_agent_task');
  }
  if (/\bgithub\b/.test(clean) && /\b(find|search|projects?|repos?|repositor(?:y|ies)|librar(?:y|ies))\b/.test(clean)) {
    addIfRegistered('github_search', 'github_repo');
  }
  // "minimise" / "maximise" too (phase A5e: "no minimise" fell through to the fallback).
  const isKillOrClose = /\b(close|kill|stop|terminate|exit|minimi[sz]e|maximi[sz]e)\b/i.test(clean);
  const isLaunchIntent = !isKillOrClose && /\b(open|launch|start|run|app|application|desktop|whatsapp|youtube|chrome|calculator|vscode|code|notepad|spotify|browser|gmail|github)\b/i.test(clean);
  const isExplicitSearch = /\b(search|lookup|find|internet|online|research)\b/i.test(clean);

  // 1. App / Desktop launch requests: ALWAYS include open_app & control_app at top priority
  if (isLaunchIntent) {
    addIfRegistered('open_app', 'control_app');
  }

  // Close / minimize requests need the tools that can do them, first so the
  // 8-tool cap below never drops them. "close chrome" used to offer only
  // read-only state tools, so the model had no way to close anything.
  // A tab is closed with the tab tools: given "youtube", the app and window
  // tools matched the title "YouTube - Google Chrome" and closed the whole
  // window (TRA-18), so a request about tabs is not offered them.
  // "maximize the window with the youtube tab" still gets control_window: the
  // window branch below does not depend on this one.
  // Closing the browser is control_browser close_browser: JARVIS's own Chrome,
  // after asking (D3); the app and window tools refuse browsers anyway.
  const isTabRequest = isKillOrClose && /\btabs?\b/.test(clean);
  const isBrowserClose = /\b(close|kill|exit|quit)\b/i.test(clean) && /\b(browser|chrome)\b/i.test(clean);
  if (isTabRequest || isBrowserClose) {
    addIfRegistered('control_browser', 'browser_tab');
    // "close notepad and chrome": the other thing named is an app (phase A2
    // review R14); the app and window tools still refuse browsers (phase A1).
    if (isBrowserClose && /\band\b/.test(clean)) addIfRegistered('control_app', 'control_window');
  } else if (isKillOrClose) {
    addIfRegistered('control_app', 'control_window');
  }

  // Browser actions (P9), when the request is about a page or a tab: after
  // the launch and close tools, before the read-only ones.
  if (BROWSER_CONTEXT.test(clean)) {
    for (const [words, tool] of BROWSER_ACTIONS) {
      if (words.test(clean)) addIfRegistered(tool);
    }
  }

  // Windows apps, the screen and the clipboard (P14).
  if (DESKTOP_UI.test(clean) && UI_ACTION_WORDS.test(clean)) addIfRegistered('ui_elements', 'ui_action');
  if (SCREENSHOT_WORDS.test(clean) && !BROWSER_CONTEXT.test(clean)) addIfRegistered('screenshot');
  if (/\b(clipboard|copied|paste)\b/.test(clean)) addIfRegistered('clipboard');
  if (asksToLook(input)) addIfRegistered('look_through_camera');
  if (WINDOWS_QUESTION.test(clean) || SCREEN_QUESTION.test(clean)) addIfRegistered('windows_overview');

  // Files, git and project scripts (P10).
  if (FILE_ACTION.test(clean)) addIfRegistered('files');
  if (GIT_ACTION.test(clean)) {
    addIfRegistered('git');
    if (/\bpush\b/.test(clean)) addIfRegistered('git_push');
  }
  if (DEV_ACTION.test(clean)) addIfRegistered('dev');
  // Something does not work: the diagnosis, for phrasings the route above does not take (P13).
  if (TROUBLE_WORDS.test(clean)) addIfRegistered('diagnose_app');

  // The read-only observation tools (P6, P8) come after the launch and close
  // tools, so "open chrome" still offers open_app first, and before the
  // generic lists below, so the 8-tool cap does not drop them.
  if (SYSTEM_QUESTION.test(clean)) {
    addIfRegistered('system_overview');
  }
  if (DEV_QUESTION.test(clean)) {
    addIfRegistered('dev_status');
  }
  if (GIT_QUESTION.test(clean) || CHANGES_QUESTION.test(clean) || (PROJECT_WORDS.test(clean) && CHANGE_WORDS.test(clean))) {
    addIfRegistered('git_overview');
  }
  if (BROWSER_QUESTION.test(clean)) {
    addIfRegistered('browser_state', 'browser_read_page', 'browser_page_structure');
  }
  // Questions about JARVIS itself that the fixed routes do not take (core/selfCheck.ts).
  if (SELF_QUESTION.test(clean)) addIfRegistered('self_check');
  if (QUIET_WORDS.test(clean)) addIfRegistered('speak_first');
  if (IMPROVE_WORDS.test(clean)) addIfRegistered('improvements');

  // 2. Web search: ONLY if explicit search intent or not a pure app launch request
  if (isExplicitSearch || (!isLaunchIntent && /\b(google|web|internet|online|research)\b/i.test(clean))) {
    addIfRegistered('web_search', 'deep_search');
  }

  if (/\b(weather|forecast|temperature|rain|humidity)\b/.test(clean)) {
    addIfRegistered('get_weather');
  }

  if (/\b(file|folder|read|write|save|edit|create)\b/.test(clean)) {
    addIfRegistered('read_file', 'write_file', 'control_file');
  }

  if (/\b(keyboard|type|press|key|hotkey|shortcut)\b/.test(clean)) {
    addIfRegistered('control_keyboard');
  }

  if (/\b(mouse|click|right click|double click|scroll|drag|cursor)\b/.test(clean)) {
    addIfRegistered('control_mouse');
  }

  if (/\b(kill|process|task|pid|stop app|terminate)\b/.test(clean)) {
    addIfRegistered('control_process');
  }

  // For a question about the screen the word "screen" is no reason to offer it.
  if (/\b(screenshot|screen|volume|mute|service|network|disk|powershell|settings|system control)\b/.test(SCREEN_QUESTION.test(clean) ? clean.replace(/\bscreen\b/g, '') : clean)) {
    addIfRegistered('control_system');
  }

  if (/\b(window|minimize|maximize|resize|move window|close window)\b/.test(clean)) {
    addIfRegistered('control_window');
  }

  if (/\b(tab|browser|url|open url|close tab|refresh)\b/.test(clean)) {
    addIfRegistered('control_browser');
  }

  if (/\b(cancel|abort|stop action)\b/.test(clean)) {
    addIfRegistered('cancel_current_action');
  }

  if (/\b(full control|admin|permission|level 2|session)\b/.test(clean) || isEnableFullControlPhrase(clean.replace(/[^a-z0-9\s]/g, ''))) {
    addIfRegistered('enable_full_control_session', 'disable_full_control_session', 'get_permission_status');
  }

  if (/\b(system|status|pc|computer|windows|chrome|browser|app|running|open apps|active window)\b/.test(clean)) {
    addIfRegistered(
      'get_system_info',
      'get_system_state',
      'get_pc_state',
      'get_open_apps',
      'get_active_window',
      'get_browser_tabs',
      'is_app_open',
      'is_tab_open'
    );
  }

  if (/\b(memory|remember|recall|forget|relation|preference)\b/.test(clean)) {
    addIfRegistered('search_memory', 'save_relation');
    // Never offered before, so "forget my old address" could not be done.
    if (/\bforget\b/.test(clean) && !/\b(?:do not|don ?t|never|did you) forget\b/.test(clean)) addIfRegistered('forget_memory');
  } else if (ABOUT_THE_OWNER.test(clean)) {
    addIfRegistered('search_memory');
  }

  if (/\b(code|explain|debug|typescript|javascript|python|error|stack trace)\b/.test(clean)) {
    addIfRegistered('explain_code', 'read_file');
  }

  if (/\b(command|terminal|shell|npm|pnpm|npx|git|test|build|tsc)\b/.test(clean)) {
    addIfRegistered('run_command');
  }

  // Nothing matched: tools to answer from, never a shell or a launch (phase A5e,
  // owner's choice Q2). Offered run_command and open_app, a question such as
  // "you have full access, so why can't you" was answered with a shell command.
  // (Not for the other part of a creative request: "a story about salt and pepper".)
  if (requested.size === 0 && !part) {
    addIfRegistered('list_capabilities', 'web_search', 'get_system_info');
  }

  // Added to the tools chosen above, first so that the limit keeps it. It
  // grants nothing: save_relation asks the owner before it stores a fact (but
  // for the owner's own "remember that …" under JARVIS_LEVEL2_POLICY=trust).
  const keepsFact = statesOwnerFact(input) || (!part && answersMemoryQuestion(clean, history));
  const offered = [...(keepsFact && toolRegistryV2.has('save_relation') ? new Set(['save_relation', ...requested]) : requested)];
  return (requested.has('obscura_browse') && obscuraIsBrowser ? offered.filter((t) => !JARVIS_CHROME_PAGE_TOOLS.has(t)) : offered).slice(0, 8);
}
