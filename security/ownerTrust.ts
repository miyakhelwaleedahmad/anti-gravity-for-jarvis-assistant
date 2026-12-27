/**
 * security/ownerTrust.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS does without asking when JARVIS_LEVEL2_POLICY=trust.
 *
 * Owner, 2026-12-27: opening and closing an app is not a deletion, so it is
 * not asked about; JARVIS asks only where something can be lost, sent or
 * changed in Windows.
 *
 * A list of what is let through, never of what is held back: an action that
 * is not here asks, also a new one nobody thought of. The risk engine has
 * judged the call before: a refusal stays a refusal, and an argument that
 * made the call riskier (a "Send" button, a key file) makes it ask.
 *
 * Only what the owner asked for in this request. The request must name such
 * an action itself (`words`), so that text on a page JARVIS reads cannot get a
 * key pressed or a program ended. Agents, goals and repairs, which work on
 * their own, may only open, close and arrange windows.
 */

import * as fs from 'fs';
import * as path from 'path';
import type { RiskAssessment } from './riskEngine.js';

export interface Asked {
  tool: string;
  args: Record<string, unknown>;
  /** The owner's words. */
  request?: string;
  /** Asked for by the owner in this request: no agent, goal or repair. */
  direct: boolean;
}

interface Rule { actions: readonly string[]; words?: RegExp; also?: (a: Asked, r: RiskAssessment) => boolean; onItsOwn?: true }

const FILE_WORDS = /\b(?:create|make|new|write|save|edit|change|update|add|copy|move|rename|put|restore|folder|file|note)\b/i;
const HAND_WORDS = /\b(?:click|press|type|write|enter|hit|scroll|drag|select|choose|tick|check|copy|paste|save|undo|redo|key|shortcut|mouse|keyboard|fill)\b/i;

const str = (args: Record<string, unknown>, key: string) => (typeof args[key] === 'string' ? (args[key] as string).trim() : '');

/** Every word of the program's name was said: "stop notepad", never a program JARVIS picked itself. */
function named(a: Asked): boolean {
  const said = ` ${(a.request ?? '').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ')} `;
  const name = str(a.args, 'target').toLowerCase().replace(/\.exe$/, '').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  return name.length > 1 && said.includes(` ${name} `);
}

/** Nothing is overwritten: the place the file goes to is empty. */
function nothingLost(a: Asked): boolean {
  const to = str(a.args, 'destination') || str(a.args, 'to') || (str(a.args, 'action') === 'write' ? str(a.args, 'path') : '');
  return !to || !fs.existsSync(path.resolve(to));
}

/** Keys that close, delete or run something in whatever is in front. */
const HARD_KEYS = /(?:f4|\bw\b|\br\b|\bx\b|delete|\bdel\b|\besc\b)/i;
function softKeys(a: Asked): boolean {
  if (str(a.args, 'action') !== 'press_hotkey') return true;
  const keys = JSON.stringify(a.args['keys'] ?? a.args['key'] ?? a.args['hotkey'] ?? '');
  return keys.length > 2 && !HARD_KEYS.test(keys);
}

/** No argument made it riskier than the action itself is. */
const notRaised = (_: Asked, r: RiskAssessment) => r.reasons.length === 1 || r.level <= 1;

const RULES: Record<string, readonly Rule[]> = {
  open_app: [{ actions: [''], also: notRaised, onItsOwn: true }],
  control_app: [
    { actions: ['open', 'close', 'focus', 'restart'], also: (_, r) => r.level <= 2 && !r.askOwner, onItsOwn: true },
    // An app that is not on the list; one that can run commands only by its name.
    { actions: ['open', 'restart'], also: (a, r) => r.level <= 2 || named(a) },
  ],
  control_window: [{ actions: ['close', 'close_current', 'focus', 'minimize', 'maximize', 'move', 'resize'], also: notRaised, onItsOwn: true }],
  control_browser: [{ actions: ['open_url', 'focus', 'refresh', 'close', 'close_current'], also: (_, r) => r.level <= 2 && !/network address/.test(r.reasons.at(-1)!) }],
  browser_navigate: [{ actions: ['', 'go', 'back', 'forward', 'reload'], also: notRaised }],
  browser_tab: [{ actions: ['new', 'switch', 'close'], also: notRaised }],
  control_keyboard: [{ actions: ['type', 'press_key', 'press_hotkey'], words: HAND_WORDS, also: softKeys }],
  control_mouse: [{ actions: ['move', 'click', 'right_click', 'double_click', 'scroll', 'drag'], words: HAND_WORDS }],
  ui_action: [{ actions: ['set_value', 'invoke', 'focus'], words: HAND_WORDS, also: notRaised }],
  clipboard: [{ actions: ['write'], words: HAND_WORDS }],
  control_file: [{ actions: ['create_folder', 'write', 'copy', 'move', 'rename'], words: FILE_WORDS, also: (a, r) => notRaised(a, r) && nothingLost(a) }],
  write_file: [{ actions: [''], words: FILE_WORDS, also: (a, r) => notRaised(a, r) && !!str(a.args, 'filePath') && !fs.existsSync(path.resolve(str(a.args, 'filePath'))) }],
  // An earlier version is kept in the JARVIS trash.
  files: [{ actions: ['create', 'modify', 'rename', 'move', 'restore'], words: FILE_WORDS, also: notRaised }],
  control_process: [{ actions: ['kill', 'restart'], also: named }],
  control_system: [
    { actions: ['settings'], also: notRaised },
    { actions: ['powershell'], also: (a) => onlyReads(str(a.args, 'target')) },
  ],
  git: [{ actions: ['commit', 'switch'], words: /\b(?:commit|save|switch|branch|change)\b/i, also: notRaised }],
  dev: [{ actions: ['stop_server'], words: /\b(?:stop|end|close|shut)\b/i }],
};

/** Whether this call runs without a question. `r` is the risk engine's judgement of it. */
export function runsWithoutAsking(a: Asked, r: RiskAssessment): boolean {
  if (r.refused || r.level >= 4) return false;
  const action = str(a.args, 'action').toLowerCase();
  return (RULES[a.tool] ?? []).some((rule) => rule.actions.includes(action)
    && (a.direct || rule.onItsOwn === true)
    && (!rule.words || rule.words.test(a.request ?? ''))
    && (!rule.also || rule.also(a, r)));
}

// ── "Remember that …" ────────────────────────────────────────────────────────
/** Said to JARVIS, with the fact in the same sentence: not "do you remember", not "… Remember it". */
const REMEMBER = /^(?:(?:hey|hi|ok|okay) )?(?:jarvis )?(?:please )?remember (?:that )?/;
/** Words a fact may have or leave out: "I live in Lahore" is kept as "User LIVES_IN Lahore". "to", "from", "was" and "not" are not among them. */
const SMALL = new Set(['a', 'an', 'the', 'that', 'is', 'are', 'am', 'has', 'have', 'in', 'on', 'at', 'of']);
const ME = new Set(['i', 'me', 'my', 'mine', 'myself', 'user']);

/** The words that carry the meaning, in their order. Signs stay part of a word: "C++" is not "C". */
function meaning(text: string): string[] {
  const words = text.split(' ').filter(Boolean);
  return words.filter((w, i) => i === words.length - 1 || !SMALL.has(w)).map((w) => {
    if (ME.has(w)) return 'user';
    const one = w.length > 3 && !w.endsWith('ss') ? w.replace(/ies$/, 'y').replace(/(ch|sh|x|o)es$/, '$1').replace(/s$/, '') : w; // lives, live
    return one.replace(/^(fav|col)our/, '$1or');
  });
}

function plain(text: string): string {
  return text.normalize('NFC').toLowerCase().replace(/[’‘]/g, "'")
    .replace(/\bcan't\b|\bcannot\b/g, 'can not').replace(/\bwon't\b/g, 'will not').replace(/n't\b/g, ' not').replace(/\bi'm\b/g, 'i am')
    .replace(/'s(?=[\s_]|$)/g, '').replace(/[\s_.,;:!?"“”()[\]]+/g, ' ').trim();
}

/**
 * Whether a fact is what the owner just said to remember: the same words in
 * the same order, none added and none left out, but for the small ones. So
 * "not", "if", another name or another number makes it ask. "Blue is my
 * favourite colour" is also read as "my favourite colour is blue".
 */
export function ownerSaidFact(fact: string, request: string): boolean {
  const asked = plain(request);
  const said = asked.replace(REMEMBER, '').replace(/ please$/, '');
  if (!REMEMBER.test(asked)) return false;
  const want = meaning(plain(fact)).join(' ');
  if (!want.includes(' ')) return false;
  return [said, said.replace(/^(.+?) (?:is|are) (my .+)$/, '$2 is $1')].some((s) => meaning(s).join(' ') === want);
}

// ── PowerShell that only looks ───────────────────────────────────────────────
const LOOKS = /^(?:get-(?:process|service|date|computerinfo|netadapter|netipaddress|netipconfiguration|volume|disk|physicaldisk|psdrive|hotfix|uptime|timezone|culture)|get-(?:ciminstance|wmiobject)(?: -classname)? win32_(?:operatingsystem|computersystem|processor|physicalmemory|logicaldisk|videocontroller|battery|bios|desktopmonitor))\b/i;
const SHAPES = /^(?:where-object|select-object|sort-object|measure-object|group-object|format-table|format-list|format-wide|out-string)\b/i;
/** In a filter: `$_.Name`, compared with a word, a number or an empty text. */
const FILTER = /\{ ?\$_\.[a-z]+(?: -(?:eq|ne|gt|lt|ge|le|like|notlike|match) (?:"[^"$`]*"|'[^']*'|\d+))?(?: -(?:and|or) \$_\.[a-z]+(?: -(?:eq|ne|gt|lt|ge|le|like|notlike|match) (?:"[^"$`]*"|'[^']*'|\d+))?)* ?\}/gi;

/** A line of known commands that read the PC's state. Files, the clipboard and the registry are not on the list. */
export function onlyReads(command: string): boolean {
  const line = command.replace(/[ \t]+/g, ' ').trim();
  if (!line || line.length > 400) return false;
  const bare = line.replace(FILTER, ' ');
  if (/ -(?:computername|cimsession|session|credential|asjob)/i.test(bare)) return false; // another PC, or in the background
  // What is left has no way to start another command, write a file or read a variable.
  if (!/^[a-z0-9 _,.|*:'"-]+$/i.test(bare)) return false;
  const [first, ...rest] = bare.split('|').map((part) => part.trim());
  return LOOKS.test(first!) && rest.every((part) => SHAPES.test(part));
}
