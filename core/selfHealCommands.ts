/**
 * core/selfHealCommands.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The self-healing commands, typed in CMD or spoken (Phase 4 step 3,
 * owner-approved 2026-12-08). One parser for both; jarvis.ts calls it before
 * the orchestrator. The work is done by core/selfHealService.ts.
 *
 *   self-heal status            self-heal now
 *   self-heal issues [<id>]     self-heal history
 *   self-heal idle on|off       self-heal conversation on|off
 *   self-heal close <id> [<id> …]   (fix B, 2026-12-09)
 *
 * Also "self heal …" and "selfheal …" (the voice input drops the hyphen),
 * and plain phrasings: "turn on/off idle healing", "enable/disable
 * conversation healing", "show your pending issues", "show your repair
 * history", "show your self heal status". Detection and recording cannot be
 * switched off; asking to says so.
 *
 * Left to the existing spoken routes (core/deterministicRoutes.ts, not
 * changed): "heal yourself (now)", "self healing", "repair report", "self
 * healing status", "what are your open issues", "continue/stop the repair".
 *
 * By voice, a mode switch counts only when said with "Jarvis": from the
 * follow-up window (anyone in the room) nothing changes.
 */

import { selfHealService as defaultService, type SelfHealService, type HealMode } from './selfHealService.js';

export type SelfHealCommand =
  | { kind: 'status' }
  | { kind: 'now' }
  | { kind: 'issues'; id?: string }
  | { kind: 'history' }
  | { kind: 'mode'; mode: HealMode; on: boolean }
  | { kind: 'always-on' }
  | { kind: 'close'; ids: string[] }
  | { kind: 'help'; unknown?: string };

export interface SelfHealReply {
  /** For the console. */
  text: string;
  /** Short, to be said. */
  spoken: string;
  /** "self-heal now": the report once the repair's checks finish. */
  settled?: Promise<string>;
}

const SELF_HEAL = /^self[\s-]*heal(?:\s+(.*))?$/;
const MODE = '(?:during[\\s-]*)?(idle|conversation)\\s+(?:self[\\s-]*)?healing';
const MODE_ON_FIRST = new RegExp(`^(?:turn|switch|set)\\s+(on|off)\\s+(?:the\\s+)?${MODE}$`);
const MODE_ON_LAST = new RegExp(`^(?:turn|switch|set)\\s+(?:the\\s+)?${MODE}\\s+(on|off)$`);
const MODE_VERB = new RegExp(`^(enable|disable|activate|deactivate)\\s+(?:the\\s+)?${MODE}$`);
const ALWAYS_ON = /^(?:(?:turn|switch)\s+off|disable|stop)\s+(?:the\s+)?(?:error\s+)?(?:detection|recording)$/;
const ISSUES = /^(?:show|list|give|tell)(?:\s+me)?\s+(?:your|jarvis)\s+(?:pending|open|current|active)\s+(?:issues|errors|problems)$/;
const HISTORY = /^(?:show|list|give|tell)(?:\s+me)?\s+(?:your\s+|the\s+)?(?:repair|healing|self[\s-]*healing)\s+history$/;
const STATUS = /^(?:show|give|tell)(?:\s+me)?\s+(?:your\s+|the\s+)?self[\s-]*heal(?:ing)?\s+status$/;
const ISSUE_ID = /^iss-[0-9a-f]{12}$/;

function clean(text: string): string {
  return String(text ?? '')
    .toLowerCase()
    .replace(/[,;:!?]+/g, ' ')
    .replace(/\.+\s*$/, '')
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/^(?:(?:hey|ok|okay)\s+)?jarvis\s+/, '')
    .replace(/^please\s+/, '')
    .replace(/\s+please$/, '')
    .trim();
}

/** The self-healing command in this text, or undefined (then it is not one). */
export function parseSelfHealCommand(text: string): SelfHealCommand | undefined {
  const t = clean(text);
  const explicit = SELF_HEAL.exec(t);
  if (explicit) {
    const rest = (explicit[1] ?? '').trim();
    if (!rest) return { kind: 'help' };
    if (rest === 'status') return { kind: 'status' };
    if (rest === 'now') return { kind: 'now' };
    if (rest === 'history') return { kind: 'history' };
    if (rest === 'issues') return { kind: 'issues' };
    const issue = /^issues?\s+(\S+)$/.exec(rest);
    if (issue && ISSUE_ID.test(issue[1]!)) return { kind: 'issues', id: issue[1]! };
    const mode = /^(idle|conversation)\s+(on|off)$/.exec(rest);
    if (mode) return { kind: 'mode', mode: mode[1] as HealMode, on: mode[2] === 'on' };
    if (/^(?:error\s+)?(?:detection|recording)\s+(?:on|off)$/.test(rest)) return { kind: 'always-on' };
    const close = /^close(?:\s+(.+))?$/.exec(rest);
    if (close) {
      const ids = (close[1] ?? '').split(/\s+/).filter(Boolean);
      if (ids.length && ids.every((id) => ISSUE_ID.test(id))) return { kind: 'close', ids: [...new Set(ids)] };
      return { kind: 'help', unknown: rest.slice(0, 40) };
    }
    return { kind: 'help', unknown: rest.slice(0, 40) };
  }
  let m = MODE_ON_FIRST.exec(t);
  if (m) return { kind: 'mode', mode: m[2] as HealMode, on: m[1] === 'on' };
  m = MODE_ON_LAST.exec(t);
  if (m) return { kind: 'mode', mode: m[1] as HealMode, on: m[2] === 'on' };
  m = MODE_VERB.exec(t);
  if (m) return { kind: 'mode', mode: m[2] as HealMode, on: m[1] === 'enable' || m[1] === 'activate' };
  if (ALWAYS_ON.test(t)) return { kind: 'always-on' };
  if (ISSUES.test(t)) return { kind: 'issues' };
  if (HISTORY.test(t)) return { kind: 'history' };
  if (STATUS.test(t)) return { kind: 'status' };
  return undefined;
}

const HELP = [
  'Self-healing commands:',
  '  self-heal status                 what is on, open issues, the last repair',
  '  self-heal now                    investigate and repair now (also: "Jarvis, heal yourself now")',
  '  self-heal issues [<id>]          the open issues, or one in detail',
  '  self-heal history                earlier repairs and their results',
  '  self-heal close <id> [<id> …]    close issues you know are over (kept, not deleted; they reopen if they fail again)',
  '  self-heal idle on|off            healing while you are away (off by default)',
  '  self-heal conversation on|off    healing during a conversation (off by default)',
  'Error detection and recording are always on.',
].join('\n');

function count(n: number, one: string): string {
  return `${n} ${one}${n === 1 ? '' : 's'}`;
}

/**
 * Run a self-healing command, or return undefined when the text is not one.
 * `viaWake` is false for speech from the follow-up window (no "Jarvis").
 */
export function handleSelfHealCommand(
  text: string,
  ctx: { source: 'cli' | 'voice'; viaWake: boolean },
  service: SelfHealService = defaultService,
): SelfHealReply | undefined {
  const cmd = parseSelfHealCommand(text);
  if (!cmd) return undefined;
  switch (cmd.kind) {
    case 'help': {
      const head = cmd.unknown ? `"${cmd.unknown}" is not a self-heal command.\n` : '';
      return { text: `${head}${HELP}`, spoken: 'The self-heal commands are status, now, issues, history, idle on or off, and conversation on or off, sir.' };
    }
    case 'always-on': {
      const t = 'Error detection and recording are always on, sir; they cannot be switched off.';
      return { text: t, spoken: t };
    }
    case 'close': {
      if (ctx.source === 'voice' && !ctx.viaWake) {
        const t = 'To close issues, say "Jarvis" first, sir. Nothing was changed.';
        return { text: t, spoken: t };
      }
      const r = service.close(cmd.ids, ctx.source);
      return { text: r.text, spoken: r.closed.length ? `${count(r.closed.length, 'issue')} closed, sir.` : 'Nothing was closed, sir; the reasons are in the console.' };
    }
    case 'mode': {
      if (ctx.source === 'voice' && !ctx.viaWake) {
        const t = 'To change the self-healing settings, say "Jarvis" first, sir. Nothing was changed.';
        return { text: t, spoken: t };
      }
      const r = service.setMode(cmd.mode, cmd.on, ctx.source);
      return { text: r.text, spoken: r.text };
    }
    case 'status': {
      const s = service.status();
      return {
        text: s.text,
        spoken: `Idle healing is ${s.idle ? 'on' : 'off'} and conversation healing is ${s.conversation ? 'on' : 'off'}; error detection and recording are always on. ${count(s.openIssues, 'open issue')}, sir.`,
      };
    }
    case 'issues': {
      if (cmd.id) {
        const r = service.issue(cmd.id);
        return { text: r.text, spoken: r.issue ? `${r.issue.component}: ${r.issue.status}. The details are in the console, sir.` : `No issue ${cmd.id} is recorded, sir.` };
      }
      const r = service.issues();
      return { text: r.text, spoken: r.issues.length ? `${count(r.issues.length, 'open issue')}; the list is in the console, sir.` : 'No open issue is recorded, sir.' };
    }
    case 'history': {
      const r = service.history();
      return { text: r.text, spoken: r.runs.length ? `${count(r.runs.length, 'earlier repair')}; the latest ${r.runs[0]!.status.toLowerCase().replace(/_/g, ' ')}. The details are in the console, sir.` : 'No repair has run yet, sir.' };
    }
    case 'now': {
      const r = service.healNow('all', ctx.source);
      return { text: r.text, spoken: r.spoken, settled: r.settled };
    }
  }
}
