/**
 * core/browserChoice.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Which Chrome a request is for (Phase B, owner's decision of 2026-12-11):
 *
 *   everyday  the owner's own Chrome, with their profiles, tabs and sessions.
 *             JARVIS can open pages there (Chrome's own program, the address
 *             only); it cannot read, search or click there yet.
 *   jarvis    JARVIS's own Chrome (control/jarvisChrome.ts), which JARVIS can
 *             read and act in.
 *
 * In order: the browser the request names ("… in my Chrome", "… in JARVIS
 * Chrome"), then the browser of the task under way (the last page JARVIS
 * opened), then the saved default. The default starts as the everyday Chrome
 * and is changed by voice (core/tools/browserSettingsTool.ts). It is saved in
 * the existing settings file, next to the model choices
 * (data/models/model-selection.json, core/modelSelection.ts): no other store.
 *
 * Never a silent switch: while the everyday Chrome is the browser of the
 * request, a tool that works only in JARVIS's Chrome does nothing there and
 * says so (jarvisChromeLimit). Outside a request (background readers) nothing
 * changes.
 *
 * Phase F (owner's decisions of 2026-12-12): Obscura is a third browser.
 *
 *   obscura   JARVIS's research browser (control/obscura): public pages, read
 *             in the background, without the owner's sign-ins, and no window.
 *
 * It is named ("… in Obscura"), the task's browser (after an Obscura call), or
 * the saved default. A page the owner wants on screen needs a window, so with
 * Obscura as the default it is shown in the everyday Chrome, and JARVIS says
 * so. Nothing of Chrome's (cookies, sessions, credentials) is given to Obscura.
 */

import * as fs from 'fs';
import * as path from 'path';
import { dataRoot, getWorkspaceRoot } from './workspaceRoot.js';
import { getRequestText } from './traceContext.js';
import { normalizeVoiceInput } from './voiceInput.js';

export type BrowserId = 'everyday' | 'jarvis' | 'obscura';
export const BROWSER_NAMES: Readonly<Record<BrowserId, string>> = { everyday: 'your everyday Chrome', jarvis: 'JARVIS Chrome', obscura: 'Obscura' };
const FIRST_DEFAULT: BrowserId = 'everyday';

/** The existing settings file (core/modelSelection.ts owns its other fields). */
export function settingsFile(): string {
  return path.join(dataRoot(getWorkspaceRoot()), 'data', 'models', 'model-selection.json');
}

/** The browser the words name, or undefined when they name none (or more than one). */
export function browserNamedIn(text: string | undefined): BrowserId | undefined {
  const t = String(text ?? '').toLowerCase().replace(/[’`]/g, "'");
  const named: BrowserId[] = [];
  if (/\b(?:jarvis(?:'s)?|your)\s+(?:own\s+)?chrome\b/.test(t)) named.push('jarvis');
  if (/\b(?:my|everyday|normal|regular|personal)\s+(?:own\s+|everyday\s+|normal\s+|regular\s+)?chrome\b/.test(t)) named.push('everyday');
  // Also as speech wrote it ("obscure of browser", core/voiceInput.ts).
  if (/\bobscura\b/.test(t) || /\bobscura\b/.test(normalizeVoiceInput(t))) named.push('obscura');
  return named.length === 1 ? named[0] : undefined;
}

/** "everyday" / "jarvis", or a word for one of them; undefined for anything else. */
export function browserFromWord(word: unknown): BrowserId | undefined {
  const w = String(word ?? '').toLowerCase().replace(/[’`]/g, "'").trim();
  if (/^(everyday|my|mine|my chrome|my everyday chrome|everyday chrome|normal|regular|personal|user)$/.test(w)) return 'everyday';
  if (/^(jarvis|jarvis chrome|jarvis's chrome|jarvis's|your|your chrome)$/.test(w)) return 'jarvis';
  if (/^(obscura|obscura browser)$/.test(w)) return 'obscura';
  return undefined;
}

interface SavedChoice { default: BrowserId; by: string; at: string }

function readFile(): Record<string, unknown> | undefined {
  try { return JSON.parse(fs.readFileSync(settingsFile(), 'utf8')) as Record<string, unknown>; } catch { return undefined; }
}

/** The saved default, or the everyday Chrome when none (or an unreadable one) is saved. */
export function defaultBrowser(): BrowserId {
  const saved = (readFile()?.['browser'] as Partial<SavedChoice> | undefined)?.default;
  return saved === 'everyday' || saved === 'jarvis' || saved === 'obscura' ? saved : FIRST_DEFAULT;
}

/** Saves the default in the settings file, keeping every other field; the error when it could not be written. */
export function setDefaultBrowser(browser: BrowserId, by: string, now = Date.now()): string | undefined {
  const file = settingsFile();
  const existing = readFile();
  if (existing === undefined && fs.existsSync(file)) return `${file} could not be read, so it was left as it is`;
  const next = { ...(existing ?? { schemaVersion: 1, selections: {}, changes: [] }), browser: { default: browser, by, at: new Date(now).toISOString() } };
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    const tmp = `${file}.${process.pid}.tmp`;
    fs.writeFileSync(tmp, JSON.stringify(next, null, 2));
    fs.renameSync(tmp, file);
    // A new default starts a new task: the next request follows it (Phase F).
    taskBrowser = undefined;
    obscuraWindowUsed = false;
    return undefined;
  } catch (err) {
    return (err as Error).message;
  }
}

/** The browser of the task under way: where JARVIS last opened a page (this run only). */
let taskBrowser: BrowserId | undefined;
/** open_app's last page went to the everyday Chrome because Obscura was the browser (until its reply takes it). */
let obscuraWindowUsed = false;
/**
 * A page shown on screen (open_app, a search on screen). Obscura has no window:
 * open_app shows anything that is not for JARVIS Chrome in the everyday Chrome,
 * so a page shown while Obscura was the browser is in the everyday Chrome.
 */
export function noteTaskBrowser(browser: BrowserId): void {
  obscuraWindowUsed = browser === 'obscura';
  taskBrowser = browser === 'obscura' ? 'everyday' : browser;
}
/** An Obscura call: follow-ups that name no browser stay in Obscura. */
export function noteObscuraTask(): void { taskBrowser = 'obscura'; }
/** The task's browser, if a page was opened in this run. */
export function currentTaskBrowser(): BrowserId | undefined { return taskBrowser; }
/** Tests: a fresh run. */
export function forgetTaskBrowser(): void { taskBrowser = undefined; obscuraWindowUsed = false; }

/** The browser of the current request, or undefined outside a request. */
export function requestBrowser(): BrowserId | undefined {
  const words = getRequestText();
  if (words === undefined) return undefined;
  return browserNamedIn(words) ?? taskBrowser ?? defaultBrowser();
}

/** What a tool that works only in JARVIS's Chrome says while the everyday Chrome is the browser of the request. */
export const EVERYDAY_CHROME_LIMIT =
  'Your everyday Chrome is the browser for this, sir, and I can\'t read or control it yet. Say "in JARVIS Chrome" to use mine instead.';

/** The same while Obscura is the browser of the request: JARVIS Chrome is not used instead. */
export const OBSCURA_BROWSER_LIMIT =
  'Obscura is the browser for this, sir, and that works only in JARVIS Chrome. Say "in JARVIS Chrome" to use mine, or ask me to read the page with Obscura.';

export function isEverydayChromeLimit(text: string): boolean {
  return text.startsWith('Your everyday Chrome is the browser for this') || text.startsWith('Obscura is the browser for this');
}

/** The refusal for a JARVIS-Chrome-only tool, or undefined when it may run. */
export function jarvisChromeLimit(): string | undefined {
  const browser = requestBrowser();
  return browser === 'everyday' ? EVERYDAY_CHROME_LIMIT : browser === 'obscura' ? OBSCURA_BROWSER_LIMIT : undefined;
}

/** The browser that shows a page on screen for this request: Obscura has no window. */
export function screenBrowser(): { browser: 'everyday' | 'jarvis'; obscuraHadNoWindow: boolean } | undefined {
  const browser = requestBrowser();
  if (browser === undefined) return undefined;
  return browser === 'obscura' ? { browser: 'everyday', obscuraHadNoWindow: true } : { browser, obscuraHadNoWindow: false };
}

/** Said when a page is shown in the everyday Chrome because Obscura was the browser. */
export const OBSCURA_NO_WINDOW = 'Obscura has no window, so I opened this in your everyday Chrome.';

/** The same, before open_app's own reply ("I started youtube, sir, …"). */
export const OBSCURA_NO_WINDOW_USED = 'Obscura has no window, so I used your everyday Chrome.';

/**
 * For open_app's reply (core/orchestrator.ts, after the launch's outcome is
 * known): the notice when this open_app sent its page to the everyday Chrome
 * because Obscura was the request's browser and the launch worked. Taken once:
 * every call clears it, whatever the outcome, so it never reaches a later
 * request.
 */
export function openAppWindowNotice(success: boolean, output: string): string | undefined {
  const used = obscuraWindowUsed;
  obscuraWindowUsed = false;
  if (!used || !success) return undefined;
  try {
    const r = JSON.parse(output) as { success?: unknown; method?: unknown; dryRun?: unknown };
    if (r.success === false || r.dryRun === true || r.method !== 'everyday-chrome') return undefined;
  } catch {
    return undefined;
  }
  return OBSCURA_NO_WINDOW_USED;
}
