/**
 * core/issueRelations.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Related errors and their possible common causes (Phase 4 step 3,
 * owner-approved 2026-12-08). Fixed rules over the issue store's records and
 * the repair runs: no model call, no new store.
 *
 *   related   two issues are related when they share evidence: the same
 *             request (correlation id), the same source file in their stacks,
 *             failures within RELATION_WINDOW of each other, the same
 *             component or pipeline. A closed issue of the same component is
 *             related too, with how it was fixed: "this happened before".
 *   causes    a possible common cause is stated only with its evidence and a
 *             confidence:
 *               network / outside-service outage  failures naming a network
 *                 error or time-out in different parts, within the window:
 *                 2 parts medium; 3 or more with a connection error high
 *               one defect in a file   2 issues medium, 3 or more high; for
 *                 a programming error (TypeError …) the file where it happened
 *               a faulty call          an error raised by a check and called
 *                 from another file is blamed on the caller (fix D,
 *                 2026-12-09): one calling file, 2 issues medium, 3 high;
 *                 several calling files: "either those calls or the check's
 *                 rules are wrong", medium (never high: two explanations)
 *               restarts not holding   came back JARVIS_REPAIR_RECURRENCE_LIMIT
 *                 times: medium when earlier runs restarted it, low otherwise
 *               a missing program or package   2 or more: medium
 *               the voice processes together   2 voice services within the
 *                 window: low, 3: medium
 *             A refusal or a denied approval is the safety system working and
 *             never part of a cause. Nothing in common: no cause.
 *
 * A cause is a hypothesis ("possible"), never a fact; the confidence says how
 * much evidence supports it. Messages are already redacted by the issue store
 * and are redacted again here.
 */

import { redact } from '../security/redactor.js';
import type { Issue, Occurrence, RelatedIssue, CommonCause } from './issueStore.js';

/** Failures this close together may share a cause. */
export const RELATION_WINDOW_MS = 5 * 60_000;
const MAX_RELATED = 10;

/** A network or outside-service failure (a time-out counts: a dropped connection often shows as one). */
const NETWORK = /\b(enotfound|eai_again|econnreset|econnrefused|etimedout|getaddrinfo|fetch failed|socket hang up|network|dns|timed? ?out|timeout|service unavailable)\b/i;
/** A connection that could not be made at all: stronger evidence of an outage than a slow answer. */
const CONNECTION = /\b(enotfound|eai_again|econnreset|econnrefused|getaddrinfo|socket hang up|dns)\b/i;
const MISSING = /\b(no module named|module not found|cannot find module|not installed|command not found|is not recognized)\b/i;
const VOICE = new Set(['service:tts', 'service:stt', 'service:wakeword', 'brain_to_tts', 'stt_to_brain', 'wake_to_stt']);

/** An issue's runs, for "restarts not holding" (core/repairRun.ts records; only the fields read here). */
export type RunLookup = (runId: string) => { runId: string; status: string; startedAt: string; attempts?: { action: string; result: string }[] } | undefined;

function times(issue: Issue): number[] {
  const t = issue.recent.map((o) => Date.parse(o.at)).filter(Number.isFinite);
  return t.length ? t : [Date.parse(issue.lastSeen)];
}

/** The closest two failures of two issues come, in minutes (Infinity when unknown). */
function gapMs(a: Issue, b: Issue): number {
  let best = Infinity;
  for (const x of times(a)) for (const y of times(b)) best = Math.min(best, Math.abs(x - y));
  return best;
}

function files(issue: Issue): Set<string> {
  const out = new Set<string>();
  const add = (s: Occurrence['source'] | Issue['sourceLocation']) => { if (s.status === 'KNOWN' && s.file) out.add(s.file); };
  add(issue.sourceLocation);
  for (const o of issue.recent) add(o.source);
  return out;
}

/**
 * Where an error was raised and which other files called that code: the
 * first frame in JARVIS's source, and the first later one in a different file
 * (the stack frames kept with each occurrence). Undefined without a caller.
 */
function raisedByCheck(issue: Issue): { raiser: string; callers: Set<string> } | undefined {
  let raiser: string | undefined;
  const callers = new Set<string>();
  for (const src of [...issue.recent.map((o) => o.source), issue.sourceLocation]) {
    if (src.status !== 'KNOWN' || !src.file) continue;
    const frames = (src.frames ?? []).filter((f) => f.inRepo);
    const caller = frames.find((f) => f.file !== src.file);
    if (!caller) continue;
    if (raiser && raiser !== src.file) continue;
    raiser = src.file;
    callers.add(caller.file);
  }
  return raiser && callers.size ? { raiser, callers } : undefined;
}

function lastMessage(issue: Issue): string {
  return issue.recent[issue.recent.length - 1]?.message ?? issue.summary;
}

function short(text: string, n = 120): string {
  return redact(String(text).split('\n')[0] ?? '').slice(0, n);
}

function minutes(ms: number): string {
  const m = Math.max(1, Math.round(ms / 60_000));
  return `${m} minute${m === 1 ? '' : 's'}`;
}

/** Issues that may be connected to `issue`, strongest evidence first. */
export function relatedIssues(issue: Issue, all: Issue[], opts: { windowMs?: number; max?: number } = {}): RelatedIssue[] {
  const window = opts.windowMs ?? RELATION_WINDOW_MS;
  const mine = files(issue);
  const out: (RelatedIssue & { score: number })[] = [];
  for (const other of all) {
    if (other.issueId === issue.issueId || other.status === 'DUPLICATE') continue;
    const closed = other.status === 'RESOLVED' || other.status === 'CANCELLED';
    const reasons: string[] = [];
    let score = 0;
    const sameRequest = issue.correlationIds.find((c) => c !== 'UNKNOWN' && other.correlationIds.includes(c));
    if (sameRequest) { reasons.push(`same request (${sameRequest})`); score += 3; }
    const sameFile = [...files(other)].find((f) => mine.has(f));
    if (sameFile) { reasons.push(`same source file ${sameFile}`); score += 3; }
    const gap = gapMs(issue, other);
    if (!closed && gap <= window) { reasons.push(`failed within ${minutes(gap)} of each other`); score += 2; }
    const sameComponent = other.component === issue.component;
    if (sameComponent) { reasons.push(`same part (${issue.component})`); score += 1; }
    if (!sameComponent && issue.pipeline && issue.pipeline === other.pipeline && issue.pipeline !== 'tool_execution') { reasons.push(`same pipeline (${issue.pipeline})`); score += 1; }
    if (!reasons.length) continue;
    // A closed issue counts as "this happened before" only for the same part or file.
    if (closed && !sameComponent && !sameFile) continue;
    if (closed) {
      const how = other.verification?.passed ? `: ${short(other.verification.evidence)}` : '';
      reasons.push(`${other.status === 'RESOLVED' ? 'resolved' : 'cancelled'} before (${other.resolvedAt ?? other.lastSeen})${how}`);
    }
    out.push({ issueId: other.issueId, reasons, ...(closed ? { resolved: true } : {}), score });
  }
  return out
    .sort((a, b) => b.score - a.score)
    .slice(0, opts.max ?? MAX_RELATED)
    .map(({ score: _s, ...r }) => r);
}

/** Groups of issues whose failures fall within the window of one another (single linkage). */
function clusters(issues: Issue[], window: number): Issue[][] {
  const groups: Issue[][] = [];
  const seen = new Set<string>();
  for (const start of issues) {
    if (seen.has(start.issueId)) continue;
    const group = [start];
    seen.add(start.issueId);
    for (let i = 0; i < group.length; i++) {
      for (const other of issues) {
        if (seen.has(other.issueId) || gapMs(group[i]!, other) > window) continue;
        seen.add(other.issueId);
        group.push(other);
      }
    }
    groups.push(group);
  }
  return groups;
}

function evidenceLine(i: Issue): string {
  return `${i.component} failed at ${i.lastSeen}: ${short(lastMessage(i))}`;
}

/**
 * Possible common causes among these issues (normally the active ones).
 * `runs` looks up earlier repair runs; `recurrenceLimit` defaults to
 * JARVIS_REPAIR_RECURRENCE_LIMIT (3), as in core/repairRun.ts.
 */
export function commonCauses(issues: Issue[], opts: { windowMs?: number; runs?: RunLookup; recurrenceLimit?: number } = {}): CommonCause[] {
  const window = opts.windowMs ?? RELATION_WINDOW_MS;
  const faults = issues.filter((i) => i.category !== 'permission' && i.status !== 'DUPLICATE');
  const causes: CommonCause[] = [];

  // A network or outside-service outage: network errors in different parts at about the same time.
  const net = faults.filter((i) => NETWORK.test(lastMessage(i)) || NETWORK.test(i.summary));
  for (const group of clusters(net, window)) {
    const parts = new Set(group.map((i) => i.component));
    if (parts.size < 2) continue;
    const connection = group.some((i) => CONNECTION.test(lastMessage(i)) || CONNECTION.test(i.summary));
    causes.push({
      cause: 'a network or outside-service outage (the internet connection or a provider dropped)',
      confidence: parts.size >= 3 && connection ? 'high' : 'medium',
      evidence: [...group.map(evidenceLine), `${parts.size} different parts failed within ${minutes(window)} of each other`],
      issueIds: group.map((i) => i.issueId),
    });
  }

  // An error raised by a check (not a programming error) and called from elsewhere: the call is the likelier
  // fault (fix D, owner-approved 2026-12-09: three refused state changes were blamed on the state machine itself).
  const byRaiser = new Map<string, { issue: Issue; callers: Set<string> }[]>();
  const blamedHere = new Set<string>();
  for (const i of faults) {
    if (i.category === 'code_defect') continue;
    const r = raisedByCheck(i);
    if (!r) continue;
    byRaiser.set(r.raiser, [...(byRaiser.get(r.raiser) ?? []), { issue: i, callers: r.callers }]);
  }
  for (const [raiser, group] of byRaiser) {
    if (group.length < 2) continue;
    const callers = [...new Set(group.flatMap((g) => [...g.callers]))].sort();
    for (const g of group) blamedHere.add(g.issue.issueId);
    const one = callers.length === 1;
    causes.push({
      cause: one
        ? `a faulty call in ${callers[0]}: it asks ${raiser} for something refused there (${group.length} errors raised in ${raiser}, all called from ${callers[0]})`
        : `${raiser} refuses what several parts ask for (${callers.join(', ')}): either those calls or its rules are wrong`,
      // Two explanations remain when several parts call it: never high.
      confidence: one && group.length >= 3 ? 'high' : 'medium',
      evidence: group.map((g) => `${g.issue.component}: raised in ${raiser}, called from ${[...g.callers].join(', ')}: ${short(lastMessage(g.issue))}`),
      issueIds: group.map((g) => g.issue.issueId),
    });
  }

  // One defect in one file (a programming error, or an error with no caller to blame).
  const byFile = new Map<string, Issue[]>();
  for (const i of faults) {
    if (blamedHere.has(i.issueId)) continue;
    for (const f of files(i)) byFile.set(f, [...(byFile.get(f) ?? []), i]);
  }
  for (const [file, group] of byFile) {
    if (group.length < 2) continue;
    causes.push({
      cause: `a defect in ${file} (${group.length} different errors point at it)`,
      confidence: group.length >= 3 ? 'high' : 'medium',
      evidence: group.map((i) => {
        const loc = i.sourceLocation.status === 'KNOWN' && i.sourceLocation.file === file ? `${file}:${i.sourceLocation.line}` : file;
        return `${i.component} at ${loc}: ${short(lastMessage(i))}`;
      }),
      issueIds: group.map((i) => i.issueId),
    });
  }

  // Restarts that do not hold.
  const limit = opts.recurrenceLimit ?? recurrenceLimit();
  for (const i of faults) {
    if (i.recurrenceCount < limit) continue;
    const restarted = i.runIds
      .map((id) => opts.runs?.(id))
      .filter((r): r is NonNullable<ReturnType<RunLookup>> => !!r && (r.attempts ?? []).some((a) => /restart/i.test(a.action)));
    causes.push({
      cause: `restarts fix ${i.component} only for a while; a deeper cause is likely (a fault in its code, its settings or this PC)`,
      confidence: restarted.length ? 'medium' : 'low',
      evidence: [
        `came back ${i.recurrenceCount} times after being fixed (${i.occurrenceCount} failures since ${i.firstSeen})`,
        ...restarted.slice(-5).map((r) => `restarted in ${r.runId} (${r.startedAt}): ${r.status}`),
        `last error: ${short(lastMessage(i))}`,
      ],
      issueIds: [i.issueId],
    });
  }

  // A missing program or package.
  const missing = faults.filter((i) => i.category === 'environment' && MISSING.test(lastMessage(i)));
  if (missing.length >= 2) {
    causes.push({
      cause: 'a program or Python package is missing on this PC (or the wrong Python environment is used)',
      confidence: 'medium',
      evidence: missing.map(evidenceLine),
      issueIds: missing.map((i) => i.issueId),
    });
  }

  // The voice processes failing together (not already explained by an outage).
  const explained = new Set(causes.flatMap((c) => c.issueIds));
  const voice = faults.filter((i) => (VOICE.has(i.component) || VOICE.has(i.pipeline ?? '')) && !explained.has(i.issueId));
  for (const group of clusters(voice, window)) {
    const parts = new Set(group.map((i) => i.pipeline ?? i.component));
    if (parts.size < 2) continue;
    causes.push({
      cause: 'the voice processes failed together (the Python side, the audio device or the bridge between them)',
      confidence: parts.size >= 3 ? 'medium' : 'low',
      evidence: group.map(evidenceLine),
      issueIds: group.map((i) => i.issueId),
    });
  }

  const rank = { high: 3, medium: 2, low: 1 } as const;
  return causes.sort((a, b) => rank[b.confidence] - rank[a.confidence]);
}

function recurrenceLimit(): number {
  const n = Number(process.env['JARVIS_REPAIR_RECURRENCE_LIMIT']);
  return Number.isFinite(n) && n >= 1 && n <= 100 ? Math.floor(n) : 3;
}
