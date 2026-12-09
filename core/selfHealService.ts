/**
 * core/selfHealService.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * One place for self-healing control (Phase 4 step 3, owner-approved
 * 2026-12-08). The CMD and voice commands (core/selfHealCommands.ts) and
 * "heal yourself" (core/tools/selfRepairTool.ts) call it; a future UI can
 * call the same methods: each returns plain data plus the text to show.
 *
 *   status()     detection and recording (always on), the idle and
 *                conversation modes, open issues, the repair in progress and
 *                the last one, Obsidian
 *   setMode()    idle / conversation healing on or off, saved in
 *                data/repairs/self-heal-settings.json. Both are OFF by default
 *                and anything unreadable means off. They act through
 *                core/selfHealScheduler.ts (step 4), which attaches itself here.
 *   issues()     the open issues with related issues and possible causes
 *   issue(id)    one issue in detail
 *   history()    earlier repair runs and recently resolved issues
 *   healNow()    manual healing, always available whatever the modes:
 *                  1 read the pending errors (the issue store)
 *                  2 search the owner's Obsidian notes (read only, through the
 *                    second brain's search; notes are never changed)
 *                  3 relate the errors and state possible causes, with
 *                    evidence and confidence (core/issueRelations.ts)
 *                  4 review earlier repair attempts (the repair runs)
 *                  5–7 plan, repair and check with the existing runner
 *                    (core/repairRun.ts: restarts of JARVIS's own voice
 *                    services only; code is never changed here)
 *                  8 report what was fixed and what remains
 *                The investigation is saved on each issue
 *                (IssueStore.setAnalysis) and so reaches its Obsidian note.
 *
 * No new store: issues are the issue store's, runs the repair runner's, notes
 * the vault's. The settings file holds two switches.
 */

import * as fs from 'fs';
import * as path from 'path';
import { issueStore as defaultStore, type IssueStore, type Issue, type NoteHit, type AttemptSummary, type CommonCause, type RelatedIssue } from './issueStore.js';
import { repairRunner as defaultRunner, spokenResult, type RepairRunner, type RepairRunRecord } from './repairRun.js';
import { relatedIssues, commonCauses } from './issueRelations.js';
import { checkVault } from '../memory/vault.js';
import { secondBrain } from '../memory/secondBrain.js';
import { redact } from '../security/redactor.js';

export const SETTINGS_SCHEMA = 1;
export type HealMode = 'idle' | 'conversation';

export interface NotesSearch {
  searched: boolean;
  /** Why the notes were not searched. */
  reason?: string;
  hits: NoteHit[];
}

export interface SelfHealDeps {
  store?: IssueStore;
  runner?: RepairRunner;
  /** Where self-heal-settings.json lives (data/repairs by default, next to the issues). */
  dir?: string;
  /** Search the owner's notes (the second brain's search by default). */
  notes?: (query: string) => NotesSearch;
  now?: () => number;
}

interface SettingsFile {
  schemaVersion: number;
  idle: boolean;
  conversation: boolean;
  changes: { at: string; mode: HealMode; on: boolean; source: string }[];
}

export interface IssueView {
  issueId: string;
  status: string;
  component: string;
  category: string;
  severity: string;
  summary: string;
  lastError: string;
  occurrences: number;
  recurrences: number;
  firstSeen: string;
  lastSeen: string;
  nextAction?: string;
  blockedReason?: string;
  related: RelatedIssue[];
  causes: CommonCause[];
}

function envMinutes(name: string, fallback: number, min: number, max: number): number {
  const n = Number(process.env[name]);
  return (Number.isFinite(n) && n >= min && n <= max ? n : fallback) * 60_000;
}
/** Idle healing starts after this much quiet (JARVIS_SELFHEAL_IDLE_MIN, 1–240, default 3). */
export function idleAfterMs(): number { return envMinutes('JARVIS_SELFHEAL_IDLE_MIN', 3, 1, 240); }
/** …and runs at most this often (JARVIS_SELFHEAL_IDLE_GAP_MIN, 5–1440, default 30). */
export function idleGapMs(): number { return envMinutes('JARVIS_SELFHEAL_IDLE_GAP_MIN', 30, 5, 1440); }
const minutesText = (ms: number) => `${Math.round(ms / 60_000)} minute${Math.round(ms / 60_000) === 1 ? '' : 's'}`;

/** What the scheduler (core/selfHealScheduler.ts) shares with this service. */
export interface SchedulerHooks {
  queued: () => { issueId: string; component: string; queuedAt: string }[];
  /** Manual or scheduled healing started: the queue is being handled. */
  onHeal: () => void;
  onModeChange: (mode: HealMode, on: boolean) => void;
}

export interface RunView { runId: string; status: string; startedAt: string; finishedAt?: string; summary: string; issueIds: string[] }

export interface Investigation {
  issues: { issueId: string; related: RelatedIssue[]; notes: NoteHit[]; attempts: AttemptSummary[] }[];
  causes: CommonCause[];
  notes: { searched: boolean; reason?: string };
}

/** JARVIS's own error notes: a search would only find the issue itself. */
const OWN_ERROR_NOTES = /^JARVIS\/(?:01 Active Errors|02 Resolved Errors|Repairs)\//;
const MAX_INVESTIGATED = 20;
const NAMES: [RegExp, string][] = [
  [/(?:^|:|_)stt\b|stt_to_brain/, 'speech recognition'],
  [/(?:^|:)tts\b|brain_to_tts/, 'speech output voice'],
  [/wakeword|wake_to_stt/, 'wake word'],
  [/brain_to_llm/, 'language model'],
];

function plainName(issue: Issue): string {
  const key = `${issue.component} ${issue.pipeline ?? ''}`;
  return NAMES.find(([re]) => re.test(key))?.[1] ?? issue.component.replace(/^tool:/, '').replace(/[:_]/g, ' ');
}

function lastError(issue: Issue): string {
  return redact(String(issue.recent[issue.recent.length - 1]?.message ?? issue.summary).split('\n')[0] ?? '').slice(0, 200);
}

/** The second brain's search over the vault, without JARVIS's own error notes. Read only. */
function defaultNotes(query: string): NotesSearch {
  const st = checkVault();
  if (!st.ok) return { searched: false, reason: st.detail, hits: [] };
  const hits = secondBrain.search(query, 8)
    .filter((h) => h.score >= 2 && !OWN_ERROR_NOTES.test(h.path))
    .slice(0, 3)
    .map((h) => ({ path: h.path, title: h.title }));
  return { searched: true, hits };
}

export class SelfHealService {
  private scheduler: SchedulerHooks | null = null;

  constructor(private readonly deps: SelfHealDeps = {}) {}

  /** The scheduler attaches itself when it starts and detaches (null) when it stops. */
  attachScheduler(hooks: SchedulerHooks | null): void { this.scheduler = hooks; }

  private get store(): IssueStore { return this.deps.store ?? defaultStore; }
  private get runner(): RepairRunner { return this.deps.runner ?? defaultRunner; }
  private now(): number { return this.deps.now?.() ?? Date.now(); }
  private dir(): string { return this.deps.dir ?? this.store.dir(); }
  settingsPath(): string { return path.join(this.dir(), 'self-heal-settings.json'); }

  // ─── settings ───────────────────────────────────────────────────────────────

  private readSettings(): SettingsFile {
    const off: SettingsFile = { schemaVersion: SETTINGS_SCHEMA, idle: false, conversation: false, changes: [] };
    let text: string;
    try { text = fs.readFileSync(this.settingsPath(), 'utf8'); } catch { return off; }
    try {
      const f = JSON.parse(text) as Partial<SettingsFile>;
      if (f?.schemaVersion !== SETTINGS_SCHEMA) return off;
      // Only a real true switches a mode on.
      return { schemaVersion: SETTINGS_SCHEMA, idle: f.idle === true, conversation: f.conversation === true, changes: Array.isArray(f.changes) ? f.changes.slice(-20) : [] };
    } catch {
      console.warn(`[SelfHeal] ⚠️ ${this.settingsPath()} could not be read; idle and conversation healing are off.`);
      return off;
    }
  }

  settings(): { idle: boolean; conversation: boolean } {
    const s = this.readSettings();
    return { idle: s.idle, conversation: s.conversation };
  }

  setMode(mode: HealMode, on: boolean, source = 'cli'): { changed: boolean; idle: boolean; conversation: boolean; text: string } {
    const s = this.readSettings();
    const name = mode === 'idle' ? 'Idle healing' : 'Conversation healing';
    if (s[mode] === on) return { changed: false, idle: s.idle, conversation: s.conversation, text: `${name} is already ${on ? 'on' : 'off'}, sir.` };
    s[mode] = on;
    s.changes = [...s.changes, { at: new Date(this.now()).toISOString(), mode, on, source }].slice(-20);
    const file = this.settingsPath();
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      const tmp = `${file}.${process.pid}.tmp`;
      fs.writeFileSync(tmp, JSON.stringify(s, null, 2));
      fs.renameSync(tmp, file);
    } catch (err) {
      const now = this.readSettings();
      return { changed: false, idle: now.idle, conversation: now.conversation, text: `${name} could not be saved (${(err as Error).message}); it stays ${now[mode] ? 'on' : 'off'}, sir.` };
    }
    try { this.scheduler?.onModeChange(mode, on); } catch { /* the scheduler logs its own problems */ }
    const what = mode === 'idle'
      ? `after ${minutesText(idleAfterMs())} without conversation, at most once every ${minutesText(idleGapMs())}, I look at new errors and make the permitted repairs (restarts of my own voice services only). I stop the moment you speak`
      : 'while we talk I record errors and look up related ones at once; repairs that would interrupt you are queued until you finish (a minute of quiet)';
    const notRunning = this.scheduler ? '' : ' The scheduler is not running in this JARVIS, so nothing acts until it starts.';
    const text = on
      ? `${name} is now on, sir. Saved: ${what}. Code is never changed without your typed approval.${notRunning}`
      : `${name} is now off, sir. Saved.${mode === 'conversation' ? ' Queued repairs are dropped.' : ''}`;
    return { changed: true, idle: s.idle, conversation: s.conversation, text };
  }

  // ─── status, issues, history ────────────────────────────────────────────────

  status(): {
    detection: 'always on'; recording: 'always on'; idle: boolean; conversation: boolean; manual: 'always available';
    openIssues: number; queued: { issueId: string; component: string; queuedAt: string }[]; scheduler: 'running' | 'not running';
    running?: RunView; lastRun?: RunView; obsidian: string; text: string;
  } {
    const s = this.settings();
    const open = this.store.active().length;
    const running = this.runner.active();
    const last = this.runner.latest();
    const vault = checkVault();
    const obsidian = vault.ok
      ? `issue notes in ${path.join(vault.vault, 'JARVIS', '01 Active Errors')}; your own notes are searched, never changed`
      : `off (${vault.detail})`;
    const sched = this.scheduler;
    const mode = (m: HealMode, on: boolean) => on
      ? (sched ? (m === 'idle' ? `on (after ${minutesText(idleAfterMs())} of quiet, at most every ${minutesText(idleGapMs())})` : 'on (disruptive repairs wait until you finish)') : 'on, but the scheduler is not running, so it does not act')
      : `off (turn on: self-heal ${m} on)`;
    const queued = sched?.queued() ?? [];
    const text = [
      'Self-healing status:',
      '  Error detection: on (always)',
      '  Error recording: on (always)',
      `  Idle healing: ${mode('idle', s.idle)}`,
      `  Conversation healing: ${mode('conversation', s.conversation)}`,
      '  Manual healing: always available (self-heal now, or say "Jarvis, heal yourself now")',
      `  Queued until you finish: ${queued.length}${queued.length ? ` (${queued.map((q) => q.issueId).join(', ')})` : ''}`,
      `  Open issues: ${open}${open ? ' (self-heal issues)' : ''}`,
      `  Repair now: ${running ? `${running.runId} ${running.status}` : 'none running'}`,
      `  Last repair: ${last ? `${last.runId} ${last.status}${last.finishedAt ? ` (${last.finishedAt})` : ''}: ${last.summary}` : 'none yet'}`,
      `  Obsidian: ${obsidian}`,
    ].join('\n');
    return {
      detection: 'always on', recording: 'always on', idle: s.idle, conversation: s.conversation, manual: 'always available',
      openIssues: open, queued, scheduler: sched ? 'running' : 'not running', ...(running ? { running: runView(running) } : {}), ...(last ? { lastRun: runView(last) } : {}), obsidian, text,
    };
  }

  private view(issue: Issue, all: Issue[], causes: CommonCause[]): IssueView {
    return {
      issueId: issue.issueId, status: issue.status, component: issue.component, category: issue.category, severity: issue.severity,
      summary: issue.summary, lastError: lastError(issue), occurrences: issue.occurrenceCount, recurrences: issue.recurrenceCount,
      firstSeen: issue.firstSeen, lastSeen: issue.lastSeen,
      ...(issue.nextAction ? { nextAction: issue.nextAction } : {}), ...(issue.blockedReason ? { blockedReason: issue.blockedReason } : {}),
      related: relatedIssues(issue, all), causes: causes.filter((c) => c.issueIds.includes(issue.issueId)),
    };
  }

  private runLookup = (id: string) => this.runner.get(id);

  issues(): { issues: IssueView[]; causes: CommonCause[]; text: string } {
    const active = this.store.active();
    const all = this.store.all();
    const causes = commonCauses(active, { runs: this.runLookup });
    const issues = active.map((i) => this.view(i, all, causes));
    if (!issues.length) return { issues, causes, text: 'No open issue is recorded, sir.' };
    const lines = [`Open issues (${issues.length}):`];
    for (const v of issues) {
      lines.push(`  ${v.issueId}  ${v.status}  ${v.component}  (${v.occurrences} failure${v.occurrences === 1 ? '' : 's'}, came back ${v.recurrences} time${v.recurrences === 1 ? '' : 's'}): ${v.lastError}`);
      if (v.related.length) lines.push(`    related: ${v.related.slice(0, 3).map((r) => `${r.issueId} (${r.reasons[0]})`).join(', ')}${v.related.length > 3 ? ` and ${v.related.length - 3} more` : ''}`);
      for (const c of v.causes.slice(0, 2)) lines.push(`    possible cause (confidence ${c.confidence}): ${c.cause}`);
    }
    lines.push('Details: self-heal issues <id>. Repair: self-heal now.');
    return { issues, causes, text: lines.join('\n') };
  }

  issue(issueId: string): { issue?: IssueView & { notes: NoteHit[]; attempts: AttemptSummary[]; analyzedAt?: string; where: string }; text: string } {
    const issue = this.store.get(issueId);
    if (!issue) return { text: `No issue ${issueId} is recorded, sir.` };
    const all = this.store.all();
    const v = this.view(issue, all, commonCauses(this.store.active(), { runs: this.runLookup }));
    const loc = issue.sourceLocation;
    const where = loc.status === 'KNOWN' ? `${loc.file}:${loc.line}${loc.symbol ? ` in ${loc.symbol}` : ''}` : `${loc.status}${loc.reason ? ` (${loc.reason})` : ''}`;
    const d = issue.diagnosis;
    const notes = d.notes ?? [];
    const attempts = d.attempts ?? this.attemptsFor(issue);
    const lines = [
      `${v.issueId} — ${v.status} — ${v.component} (${v.category}, ${v.severity})`,
      `  First seen ${v.firstSeen}; last seen ${v.lastSeen}; ${v.occurrences} failures; came back ${v.recurrences} times after being fixed.`,
      `  Last error: ${v.lastError}`,
      `  Where: ${where}`,
      ...(v.blockedReason ? [`  Blocked: ${v.blockedReason}`] : []),
      ...(v.nextAction ? [`  Next action: ${v.nextAction}`] : []),
      `  Related: ${v.related.length ? '' : 'none found'}`,
      ...v.related.map((r) => `    ${r.issueId}${r.resolved ? ' (fixed before)' : ''}: ${r.reasons.join('; ')}`),
      `  Possible causes: ${v.causes.length ? '' : 'none found (no evidence links it to other errors)'}`,
      ...v.causes.flatMap((c) => [`    confidence ${c.confidence}: ${c.cause}`, `      evidence: ${c.evidence.join('; ')}`]),
      `  Notes that may help: ${d.analyzedAt ? (notes.length ? notes.map((n) => `${n.title} (${n.path})`).join(', ') : 'none found') : 'not searched yet (self-heal now searches them)'}`,
      `  Earlier repair attempts: ${attempts.length ? attempts.map((t) => `${t.runId} ${t.result}`).join(', ') : 'none'}`,
    ];
    return { issue: { ...v, notes, attempts, ...(d.analyzedAt ? { analyzedAt: d.analyzedAt } : {}), where }, text: lines.join('\n') };
  }

  /** Every repair run the store knows of (through its issues) and the latest, newest first. */
  private allRuns(): RepairRunRecord[] {
    const ids = new Set<string>();
    for (const i of this.store.all()) for (const id of i.runIds) ids.add(id);
    for (const r of [this.runner.latest(), this.runner.active()]) if (r) ids.add(r.runId);
    return [...ids].map((id) => this.runner.get(id)).filter((r): r is RepairRunRecord => !!r).sort((a, b) => b.startedAt.localeCompare(a.startedAt));
  }

  history(k = 10): { runs: RunView[]; resolved: { issueId: string; component: string; resolvedAt: string; evidence: string }[]; text: string } {
    const runs = this.allRuns().slice(0, k).map(runView);
    const resolved = this.store.all()
      .filter((i) => i.status === 'RESOLVED' && i.resolvedAt)
      .sort((a, b) => b.resolvedAt!.localeCompare(a.resolvedAt!))
      .slice(0, 5)
      .map((i) => ({ issueId: i.issueId, component: i.component, resolvedAt: i.resolvedAt!, evidence: i.verification?.evidence ?? '' }));
    const lines = runs.length
      ? [`Repair history (latest ${runs.length}):`, ...runs.map((r) => `  ${r.runId}  ${r.status}  ${r.startedAt}: ${r.summary}${r.issueIds.length ? ` [${r.issueIds.join(', ')}]` : ''}`)]
      : ['No repair has run yet, sir.'];
    if (resolved.length) lines.push('Recently resolved (verified):', ...resolved.map((r) => `  ${r.issueId}  ${r.component}  ${r.resolvedAt}: ${r.evidence}`));
    return { runs, resolved, text: lines.join('\n') };
  }

  /**
   * Close issues by hand (fix B, owner-approved 2026-12-09): CANCELLED with
   * the reason "closed by you". Nothing is deleted; a closed issue that fails
   * again is reopened by the issue store. An issue a running repair is working
   * on is left alone.
   */
  close(ids: string[], source = 'cli'): { closed: string[]; text: string } {
    const run = this.runner.active();
    const closed: string[] = [];
    const lines: string[] = [];
    for (const id of ids) {
      const issue = this.store.get(id);
      if (!issue) { lines.push(`  ${id}: no issue with this id is recorded.`); continue; }
      if (issue.status === 'RESOLVED' || issue.status === 'CANCELLED' || issue.status === 'DUPLICATE') { lines.push(`  ${id}: already closed (${issue.status}).`); continue; }
      if (run?.issueIds.includes(id)) { lines.push(`  ${id}: a repair is working on it now (${run.runId}); wait for it, or say "stop healing" first.`); continue; }
      try {
        this.store.transition(id, 'CANCELLED', `closed by you (${source})`);
        closed.push(id);
        lines.push(`  ${id}: closed (${issue.component}). It reopens if it fails again.`);
      } catch (err) {
        lines.push(`  ${id}: could not be closed: ${(err as Error).message}`);
      }
    }
    return { closed, text: [`Closed ${closed.length} of ${ids.length}, sir:`, ...lines].join('\n') };
  }

  // ─── investigation and manual healing ───────────────────────────────────────

  private attemptsFor(issue: Issue): AttemptSummary[] {
    return issue.runIds
      .map((id) => this.runner.get(id))
      .filter((r): r is RepairRunRecord => !!r)
      .map((r) => ({ runId: r.runId, at: r.startedAt, result: r.status, detail: r.summary }));
  }

  /**
   * Steps 1–4: the pending errors, the owner's notes, related errors and
   * possible causes, earlier attempts. Saved on each issue.
   */
  investigate(issues: Issue[] = this.store.active()): Investigation {
    const all = this.store.all();
    const list = issues.slice(0, MAX_INVESTIGATED);
    const causes = commonCauses(this.store.active(), { runs: this.runLookup });
    const search = this.deps.notes ?? defaultNotes;
    let notesState: { searched: boolean; reason?: string } = { searched: false, reason: 'there was nothing to search for' };
    const out: Investigation['issues'] = [];
    for (const issue of list) {
      let found: NotesSearch;
      try { found = search(`${plainName(issue)} ${issue.component.replace(/[:_]/g, ' ')} ${lastError(issue)}`); }
      catch (err) { found = { searched: false, reason: `the search failed: ${(err as Error).message}`, hits: [] }; }
      notesState = found.searched ? { searched: true } : { searched: false, ...(found.reason ? { reason: found.reason } : {}) };
      const related = relatedIssues(issue, all);
      const attempts = this.attemptsFor(issue);
      const mine = causes.filter((c) => c.issueIds.includes(issue.issueId));
      try { this.store.setAnalysis(issue.issueId, { related, causes: mine, notes: found.hits, attempts }, this.now()); }
      catch (err) { console.warn(`[SelfHeal] ⚠️ could not save the investigation of ${issue.issueId}: ${(err as Error).message}`); }
      out.push({ issueId: issue.issueId, related, notes: found.hits, attempts });
    }
    return { issues: out, causes, notes: notesState };
  }

  /** Manual healing ("self-heal now", "heal yourself"). Works whatever the modes are. */
  healNow(scope: 'all' | 'last' = 'all', source?: 'voice' | 'cli'): {
    investigation: Investigation; run: RepairRunRecord; reply: string; text: string; spoken: string; settled: Promise<string>;
  } {
    const pending = this.store.active();
    try { this.scheduler?.onHeal(); } catch { /* the scheduler logs its own problems */ }
    const investigation = this.investigate(scope === 'last' ? pending.slice(0, 1) : pending);
    const { run, reply, settled } = this.runner.start(scope, source);
    const report = settled.then((r) => this.finalReport(r));
    if (run.status === 'NOTHING_TO_REPAIR') {
      const text = 'No open issue is recorded, so there is nothing to repair, sir.';
      return { investigation, run, reply, text, spoken: text, settled: report };
    }
    const notes = investigation.issues.flatMap((f) => f.notes);
    const uniqueNotes = [...new Map(notes.map((n) => [n.path, n])).values()];
    const related = investigation.issues.filter((f) => f.related.some((r) => !r.resolved));
    const before = investigation.issues.flatMap((f) => f.related.filter((r) => r.resolved).map((r) => ({ of: f.issueId, r })));
    const attempts = investigation.issues.filter((f) => f.attempts.length);
    const lines = [
      'Manual self-healing, sir.',
      `1. Pending errors: ${pending.length} open — ${pending.slice(0, 5).map((i) => `${i.issueId} (${plainName(i)}, ${i.status}): ${lastError(i).slice(0, 80)}`).join('; ')}${pending.length > 5 ? '; …' : ''}`,
      `2. Your Obsidian notes: ${!investigation.notes.searched ? `not searched: ${investigation.notes.reason ?? 'unavailable'}` : uniqueNotes.length ? `may help: ${uniqueNotes.map((n) => `"${n.title}" (${n.path})`).join(', ')} (read only)` : 'searched; none matched'}`,
      `3. Related errors: ${related.length ? related.map((f) => `${f.issueId} ↔ ${f.related.filter((r) => !r.resolved).map((r) => `${r.issueId} (${r.reasons[0]})`).join(', ')}`).join('; ') : 'none found'}${before.length ? `. Happened before: ${before.slice(0, 3).map((b) => `${b.r.issueId} (${b.r.reasons[b.r.reasons.length - 1]})`).join('; ')}` : ''}`,
      `   Possible causes: ${investigation.causes.length ? investigation.causes.slice(0, 3).map((c) => `(confidence ${c.confidence}) ${c.cause}. Evidence: ${c.evidence.slice(0, 3).join('; ')}`).join(' | ') : 'none found; each error looks separate'}`,
      `4. Earlier repair attempts: ${attempts.length ? attempts.map((f) => `${f.issueId}: ${f.attempts.slice(-3).map((t) => `${t.runId} ${t.result}`).join(', ')}`).join('; ') : 'none'}`,
      `5. Plan: ${reply || 'see the report below'}`,
      '6–7. The permitted repairs (restarts of JARVIS\'s own voice services) and their checks run now; code is never changed without your typed approval.',
      '8. The report follows when the checks finish.',
    ];
    const top = investigation.causes.find((c) => c.confidence !== 'low');
    const spoken = `${reply || 'Healing, sir.'}${top ? ` Possible cause, ${top.confidence} confidence: ${top.cause.split(' (')[0]}.` : ''}`;
    return { investigation, run, reply, text: lines.join('\n'), spoken, settled: report };
  }

  /** Step 8: what was fixed and what remains. */
  finalReport(run: RepairRunRecord): string {
    if (run.status === 'NOTHING_TO_REPAIR') return 'Nothing to repair, sir.';
    const left = this.store.active();
    const remain = left.length
      ? `Still open: ${left.length} issue${left.length === 1 ? '' : 's'} — ${left.slice(0, 5).map((i) => `${i.issueId} (${plainName(i)}, ${i.status}${i.blockedReason ? `: ${i.blockedReason.slice(0, 100)}` : i.nextAction ? `: ${i.nextAction.slice(0, 100)}` : ''})`).join('; ')}.`
      : 'No open issue remains, sir.';
    return `${spokenResult(run)}\n${remain}`;
  }
}

function runView(r: RepairRunRecord): RunView {
  return { runId: r.runId, status: r.status, startedAt: r.startedAt, ...(r.finishedAt ? { finishedAt: r.finishedAt } : {}), summary: r.summary, issueIds: r.issueIds };
}

export const selfHealService = new SelfHealService();
