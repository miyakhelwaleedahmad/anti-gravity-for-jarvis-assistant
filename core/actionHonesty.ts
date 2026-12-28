/**
 * core/actionHonesty.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A request to do something, answered after only read-only tools ran. On the
 * owner's PC (2026-10-28) "close youtube tab" ran browser_state alone (it
 * reads the tab list) and the reply model said "I have closed the YouTube tab
 * for you, sir." The tab was still open.
 *
 *   requestedAction  the verb, when the request starts with one that asks for
 *                    an action ("close …", "can you open …", "jarvis, delete
 *                    …"); questions ("is youtube open", "type of cpu?") give
 *                    undefined
 *   onlyLooks        a tool step that changes nothing: risk 0, or a network
 *                    lookup (web search, weather, GitHub reads)
 *   claimsAction     a reply that says the action was done
 *   NO_ACTION_NOTE   what the reply model is told when nothing acted
 *   noActionReply    what JARVIS says instead of a claim
 *
 * Owner's PC, 2026-12-13: a terminal command typed at JARVIS's prompt was
 * planned as list_capabilities alone, and the reply model said "I have
 * executed the measurement script … as requested, sir." The request started
 * with no verb known here, so nothing was checked, and the reply was streamed.
 *
 *   isTerminalCommand  a pasted command line (`node x.mjs`, `git status`, a
 *                      script path, %TEMP%): a request to run something
 *   claimsCompletion   a reply that says something was done, whatever the
 *                      request's verb ("I have executed", "has been started")
 *   gatherEvidence     what the steps show: verified, unconfirmed, read-only,
 *                      not run, failed
 *   streamable         only a reply about fully verified actions is spoken
 *                      as it arrives; every other reply is checked first
 *   checkReply         no completion claim without evidence
 *   honestSummary      what was checked, what could not be, what did not run
 */

import type { ToolMeta } from './toolRegistryV2.js';

/** Wake word and polite openings before the verb. */
const OPENING = /^(?:(?:hey|ok|okay)\s+)?(?:jarvis[\s,.:!-]+)?(?:(?:please|kindly)\s+|(?:can|could|would|will) you(?: please)?\s+|i (?:want|need) you to\s+)*/;

/** Verbs that ask for an action, with their past forms where not regular. */
const ACTION_VERBS: Record<string, string> = {
  close: '', open: '', launch: '', start: '', kill: '', quit: 'quit', exit: '', end: '', delete: '', remove: '',
  rename: '', move: '', copy: 'copied', create: '', type: '', click: '', press: '', play: '', pause: '', resume: '',
  minimize: '', minimise: '', maximize: '', maximise: '', restore: '', restart: '', install: '', uninstall: '',
  send: 'sent', save: '', download: '', upload: '', refresh: '', reload: '', mute: '', unmute: '', submit: 'submitted',
  run: 'ran', execute: '',
};

/** Programs a pasted command line starts with. */
const TERMINAL_PROGRAMS = new Set(['node', 'npm', 'pnpm', 'npx', 'yarn', 'tsx', 'python', 'python3', 'py', 'pip', 'git', 'powershell', 'pwsh', 'cmd', 'deno', 'bun']);
/** A script or program path, or a cmd.exe variable such as %TEMP%. */
const SCRIPT_PATH = /\.(?:mjs|cjs|js|ts|ps1|bat|cmd|exe|py|sh)\b|%[A-Za-z_][\w()]*%/i;

/**
 * A command line pasted at JARVIS's prompt: it starts with a known program
 * and has more after it (`git status`, `node x.mjs`), or names a script or
 * program path or a %VARIABLE%. Questions are not commands.
 */
export function isTerminalCommand(input: string): boolean {
  const text = input.trim();
  if (!text || text.endsWith('?')) return false;
  const words = text.split(/\s+/);
  const first = (words[0] ?? '').replace(/^["']|["']$/g, '').toLowerCase().replace(/\.exe$/, '');
  if (TERMINAL_PROGRAMS.has(first) && words.length > 1) return true;
  return SCRIPT_PATH.test(text);
}

export function requestedAction(input: string): string | undefined {
  const text = input.trim().toLowerCase();
  if (text.endsWith('?')) return undefined;
  const words = text.replace(OPENING, '').split(/\s+/);
  const word = /^[a-z]+/.exec(words[0] ?? '')?.[0];
  const verb = word === 'exec' ? 'execute' : word;
  if (verb && verb in ACTION_VERBS) {
    // "type of cpu …", "end of the month …": a noun, not a request.
    return words[1] === 'of' ? undefined : verb;
  }
  // A pasted command line asks for it to run (owner's PC, 2026-12-13).
  return isTerminalCommand(input) ? 'run' : undefined;
}

/** A step that changes nothing: it only reads, here or from a web service. */
export function onlyLooks(meta: ToolMeta | undefined, risk: number): boolean {
  if (risk === 0) return true;
  return meta?.category === 'NETWORK' && meta.external === 'query' && !meta.actions;
}

/** -ing forms that double the last letter. */
const DOUBLED: Record<string, string> = { quit: 'quitting', submit: 'submitting', run: 'running' };

function ingForm(verb: string): string {
  if (DOUBLED[verb]) return DOUBLED[verb]!;
  return /[^e]e$/.test(verb) ? `${verb.slice(0, -1)}ing` : `${verb}ing`;
}

function pastForm(verb: string): string {
  const irregular = ACTION_VERBS[verb];
  if (irregular) return irregular;
  if (verb.endsWith('e')) return `${verb}d`;
  if (/[^aeiou]y$/.test(verb)) return `${verb.slice(0, -1)}ied`;
  return `${verb}ed`;
}

const NEGATION = /\b(?:not|no|nothing|never|none|cannot|unable)\b|n't\b/;
/** Politeness that contains a negation word but negates nothing. */
const POLITE_NEGATION = /\b(?:no worries|no problem|not to worry)\b/g;

/**
 * The reply, lowercase, without promises that wait for the owner: "tell me the
 * name and I'll save it", "I'll save it once you tell me". Nothing was done
 * yet, and the reply says so (owner's PC, 2026-12-24). Only when something is
 * asked for ("give me a second" is not), only within one sentence, only the
 * promise itself, and not one for "now".
 */
function withoutPromises(reply: string): string {
  const promise = "(?:i|we)(?:'ll| will)\\b(?![^.!?\\n]*\\bnow\\b)[^.!?\\n,;:]*?";
  const waits = "(?:once|when|if|after|as soon as|the moment) you(?:'ve| have)? (?:tell|told|give|given|say|said|fill|filled|name|choose|chosen|pick|picked|send|sent|share|shared|answer|confirm|approve|let me know)\\b";
  const asks = `(?:(?:tell me|give me|say|fill in|let me know) (?:the|your|its|his|her|what|which|who|where|when|how)\\b|${waits})`;
  return reply.toLowerCase().replace(/[‘’]/g, "'")
    .replace(new RegExp(`\\b(${asks}[^.!?\\n]*?(?:[,;—–-]|\\b(?:and|then|so)\\b)\\s*(?:then )?)${promise}(?=[.!?\\n,;:]|\\b(?:and|but|so)\\b|$)`, 'g'), '$1')
    .replace(new RegExp(`\\b${promise}\\b(?=${waits})`, 'g'), '');
}

/**
 * Whether the reply says the action was done or is being done: a part of a
 * sentence with the verb's past form ("closed"), its -ing form ("closing
 * the tab now", "opening YouTube for you" — JARVIS's own wording for a
 * launch), "will / 'll / going to <verb>", "now open" for open, or "done",
 * "completed", "successfully", "all set", and no negation in that part ("no
 * worries" is not one). A reply that says what was found ("no YouTube tab is
 * open, so nothing was closed") is not a claim.
 */
export function claimsAction(reply: string, verb: string): boolean {
  const forms = [pastForm(verb), ingForm(verb), `(?:will|'ll|going to|about to) ${verb}`, 'done', 'completed', 'successfully', 'all set'];
  if (verb === 'open') forms.push('now open');
  const claim = new RegExp(`\\b(?:${forms.join('|')})\\b`);
  return withoutPromises(reply)
    .split(/[.;,:!?\n]|\b(?:but|and|so)\b/)
    .some((part) => claim.test(part) && !NEGATION.test(part.replace(POLITE_NEGATION, '')));
}

export const NO_ACTION_NOTE = 'Only read-only tools ran, so nothing was changed. Do not say that anything was done; say what the results show.';

/** `checked`: read-only tools ran (otherwise no tool ran at all). */
export function noActionReply(verb: string, checked = true): string {
  return checked ? `I didn't ${verb} anything, sir. I only checked what is there.` : `I didn't ${verb} anything, sir.`;
}

// ── Completion claims, whatever the request's verb ──────────────────────────

/** Past forms and participles of every action verb ("ran" and "run" for run). */
const PAST_FORMS = [...new Set([...Object.keys(ACTION_VERBS).map(pastForm), 'run', 'finished', 'done', 'completed'])];
const ING_FORMS = Object.keys(ACTION_VERBS).map(ingForm);
const PAST = `(?:${PAST_FORMS.join('|')})`;
/** "I have executed", "I ran", "I'm running", "I'll start", "we've launched". */
const FIRST_PERSON_CLAIM = new RegExp(`\\b(?:i|we)\\b(?:'ve|'m|'ll| have| had| am| will| just| now| already| successfully|\\s)*\\b(?:${PAST}|${ING_FORMS.join('|')}|${Object.keys(ACTION_VERBS).join('|')})\\b`);
/** "has been started", "have been run". */
const PERFECT_PASSIVE = new RegExp(`\\b(?:has|have) been (?:${PAST})\\b`);
/** "successfully executed". */
const SUCCESSFULLY = new RegExp(`\\bsuccessfully (?:${PAST})\\b`);
/** A clause that starts with "done", "all set" or "task completed". */
const DONE_OPENING = /^\s*(?:sir\s+)?(?:done|all set|task completed|completed)\b/;

/**
 * Whether the reply says something was done or is being done, by JARVIS
 * ("I have executed …", "I ran …", "I'm running it", "I'll start it"), as a
 * finished action ("the server has been started", "successfully executed"), or
 * "Done" / "All set". Clauses with a negation do not count ("I cannot execute
 * …", "I didn't run anything"), nor offers and questions ("would you like me to
 * run it?"), nor facts that are not about JARVIS ("the bridge was completed in
 * 1998").
 */
export function claimsCompletion(reply: string): boolean {
  if (/\?["')\]]*\s*$/.test(reply.trim())) return false;
  return withoutPromises(reply)
    .split(/[.;,:!\n]|\b(?:but|and|so)\b/)
    .some((part) => {
      if (NEGATION.test(part.replace(POLITE_NEGATION, ''))) return false;
      if (/\b(?:can|could|would|should|may|might)\b/.test(part)) return false;
      return FIRST_PERSON_CLAIM.test(part) || PERFECT_PASSIVE.test(part) || SUCCESSFULLY.test(part) || DONE_OPENING.test(part);
    });
}

// ── Evidence from the steps ─────────────────────────────────────────────────

/** One step of a plan, as the orchestrator saw it. */
export interface StepFacts {
  tool: string;
  args?: Record<string, unknown>;
  status: string;
  result?: string;
  error?: string;
  verification?: { status: string; evidence?: string };
  /** It changed something (not a read), or it ran a command. */
  acted: boolean;
}

/** What the steps show. */
export interface Evidence {
  /** Acted, and checked (or run_command with exit code 0). */
  verified: StepFacts[];
  /** Acted, but its effect could not be checked. */
  unconfirmed: StepFacts[];
  /** Only read. */
  read: StepFacts[];
  /** Did not run (skipped, pending). */
  notRun: StepFacts[];
  failed: StepFacts[];
}

/** A step that runs a command or a project script: running it is the action, whatever its risk level. */
export function executesCommand(tool: string, args: Record<string, unknown> = {}): boolean {
  if (tool === 'run_command') return true;
  return tool === 'dev' && ['run', 'start_server', 'stop_server'].includes(String(args['action'] ?? '').toLowerCase());
}

/** Whether a step acted: it changed something, or ran a command. */
export function stepActed(tool: string, args: Record<string, unknown> | undefined, meta: ToolMeta | undefined, risk: number): boolean {
  return executesCommand(tool, args ?? {}) || !onlyLooks(meta, risk);
}

export function gatherEvidence(steps: readonly StepFacts[]): Evidence {
  const e: Evidence = { verified: [], unconfirmed: [], read: [], notRun: [], failed: [] };
  for (const s of steps) {
    if (s.status === 'failed') e.failed.push(s);
    else if (s.status !== 'done') e.notRun.push(s);
    else if (!s.acted) e.read.push(s);
    else if (s.verification?.status === 'verified' || (s.tool === 'run_command' && /^Exit code: 0\b/.test(s.result ?? ''))) e.verified.push(s);
    else e.unconfirmed.push(s);
  }
  return e;
}

/** Only a reply about actions that were all checked, with nothing left out, is spoken as it arrives. */
export function streamable(e: Evidence): boolean {
  return e.verified.length > 0 && !e.unconfirmed.length && !e.notRun.length && !e.failed.length;
}

const stepName = (s: StepFacts): string => s.tool.replace(/_/g, ' ');

/** What the reply model is told the steps show (JARVIS's own record, not page text). */
export function evidenceNote(e: Evidence): string {
  const parts: string[] = [];
  if (e.verified.length) parts.push(`checked and done: ${e.verified.map(stepName).join(', ')}`);
  if (e.unconfirmed.length) parts.push(`ran, but whether it worked could not be checked: ${e.unconfirmed.map(stepName).join(', ')}`);
  if (e.notRun.length) parts.push(`did not run: ${e.notRun.map(stepName).join(', ')}`);
  if (e.failed.length) parts.push(`failed: ${e.failed.map(stepName).join(', ')}`);
  if (e.read.length) parts.push(`only read, changed nothing: ${e.read.map(stepName).join(', ')}`);
  return parts.length ? `What the steps show (${parts.join('; ')}). Say nothing was done except what was checked and done.` : '';
}

/** What happened, from the steps alone: never "I completed the task". */
export function honestSummary(e: Evidence): string {
  const parts: string[] = [];
  for (const s of e.verified) {
    const checked = s.verification?.status === 'verified' && s.verification.evidence ? s.verification.evidence : 'it finished with exit code 0';
    parts.push(`The ${stepName(s)} step was done and checked: ${checked.replace(/\.$/, '')}.`);
  }
  for (const s of e.unconfirmed) parts.push(`The ${stepName(s)} step ran, but I couldn't confirm that it worked.`);
  for (const s of e.notRun) parts.push(`The ${stepName(s)} step did not run.`);
  for (const s of e.failed) parts.push(`The ${stepName(s)} step failed.`);
  if (!parts.length && !e.read.length) return 'I did nothing new just now, sir.'; // "yet" was wrong when an earlier request had done it (owner's PC, 2026-12-28)
  if (!parts.length) return "I didn't change anything, sir. I only checked what is there.";
  return `Sir, ${parts[0]!.charAt(0).toLowerCase()}${parts[0]!.slice(1)}${parts.length > 1 ? ` ${parts.slice(1).join(' ')}` : ''}`;
}

/** A pasted command line that did not run. */
export const TERMINAL_COMMAND_REPLY = "I didn't run that command, sir. To run it, type it in a separate Command Prompt window.";

/**
 * The reply JARVIS may say, given what the steps show.
 *  - Nothing acted: a completion claim is replaced ("I didn't …").
 *  - Something acted but was not checked, or a step did not run or failed: a
 *    claim is replaced by what the steps show; a reply without a claim is kept
 *    and what could not be confirmed is added.
 *  - Everything that acted was checked: kept.
 */
export function checkReply(reply: string, e: Evidence, input: string): { reply: string; changed: boolean } {
  const verb = requestedAction(input);
  const claims = claimsCompletion(reply) || (!!verb && claimsAction(reply, verb));
  const acted = e.verified.length + e.unconfirmed.length;
  if (!acted) {
    if (!claims) return { reply, changed: false };
    if (isTerminalCommand(input)) return { reply: TERMINAL_COMMAND_REPLY, changed: true };
    return { reply: verb ? noActionReply(verb, e.read.length > 0) : honestSummary(e), changed: true };
  }
  if (!e.unconfirmed.length && !e.notRun.length && !e.failed.length) return { reply, changed: false };
  if (claims) return { reply: honestSummary(e), changed: true };
  const missing = honestSummary({ verified: [], unconfirmed: e.unconfirmed, read: [], notRun: e.notRun, failed: e.failed });
  return { reply: `${reply} ${missing.replace(/^Sir, (\w)/, (_m, c: string) => c.toUpperCase())}`, changed: true };
}
