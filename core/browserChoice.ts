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
 */

import * as fs from 'fs';
import * as path from 'path';
import { dataRoot, getWorkspaceRoot } from './workspaceRoot.js';
import { getRequestText } from './traceContext.js';

export type BrowserId = 'everyday' | 'jarvis';
export const BROWSER_NAMES: Readonly<Record<BrowserId, string>> = { everyday: 'your everyday Chrome', jarvis: 'JARVIS Chrome' };
const FIRST_DEFAULT: BrowserId = 'everyday';

/** The existing settings file (core/modelSelection.ts owns its other fields). */
export function settingsFile(): string {
  return path.join(dataRoot(getWorkspaceRoot()), 'data', 'models', 'model-selection.json');
}

/** The browser the words name, or undefined when they name none (or both). */
export function browserNamedIn(text: string | undefined): BrowserId | undefined {
  const t = String(text ?? '').toLowerCase().replace(/[’`]/g, "'");
  const jarvis = /\b(?:jarvis(?:'s)?|your)\s+(?:own\s+)?chrome\b/.test(t);
  const everyday = /\b(?:my|everyday|normal|regular|personal)\s+(?:own\s+|everyday\s+|normal\s+|regular\s+)?chrome\b/.test(t);
  return jarvis === everyday ? undefined : jarvis ? 'jarvis' : 'everyday';
}

/** "everyday" / "jarvis", or a word for one of them; undefined for anything else. */
export function browserFromWord(word: unknown): BrowserId | undefined {
  const w = String(word ?? '').toLowerCase().replace(/[’`]/g, "'").trim();
  if (/^(everyday|my|mine|my chrome|my everyday chrome|everyday chrome|normal|regular|personal|user)$/.test(w)) return 'everyday';
  if (/^(jarvis|jarvis chrome|jarvis's chrome|jarvis's|your|your chrome)$/.test(w)) return 'jarvis';
  return undefined;
}

interface SavedChoice { default: BrowserId; by: string; at: string }

function readFile(): Record<string, unknown> | undefined {
  try { return JSON.parse(fs.readFileSync(settingsFile(), 'utf8')) as Record<string, unknown>; } catch { return undefined; }
}

/** The saved default, or the everyday Chrome when none (or an unreadable one) is saved. */
export function defaultBrowser(): BrowserId {
  const saved = (readFile()?.['browser'] as Partial<SavedChoice> | undefined)?.default;
  return saved === 'everyday' || saved === 'jarvis' ? saved : FIRST_DEFAULT;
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
    return undefined;
  } catch (err) {
    return (err as Error).message;
  }
}

/** The browser of the task under way: where JARVIS last opened a page (this run only). */
let taskBrowser: BrowserId | undefined;
export function noteTaskBrowser(browser: BrowserId): void { taskBrowser = browser; }
/** Tests: a fresh run. */
export function forgetTaskBrowser(): void { taskBrowser = undefined; }

/** The browser of the current request, or undefined outside a request. */
export function requestBrowser(): BrowserId | undefined {
  const words = getRequestText();
  if (words === undefined) return undefined;
  return browserNamedIn(words) ?? taskBrowser ?? defaultBrowser();
}

/** What a tool that works only in JARVIS's Chrome says while the everyday Chrome is the browser of the request. */
export const EVERYDAY_CHROME_LIMIT =
  'Your everyday Chrome is the browser for this, sir, and I can\'t read or control it yet. Say "in JARVIS Chrome" to use mine instead.';

export function isEverydayChromeLimit(text: string): boolean {
  return text.startsWith('Your everyday Chrome is the browser for this');
}

/** The refusal for a JARVIS-Chrome-only tool, or undefined when it may run. */
export function jarvisChromeLimit(): string | undefined {
  return requestBrowser() === 'everyday' ? EVERYDAY_CHROME_LIMIT : undefined;
}
