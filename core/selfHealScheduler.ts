/**
 * core/selfHealScheduler.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Idle healing and during-conversation healing (Phase 4 step 4,
 * owner-approved 2026-12-08). Both are OFF by default; the owner switches
 * them with `self-heal idle on|off` and `self-heal conversation on|off`
 * (core/selfHealService.ts keeps the switches). Detection and recording are
 * always on and are not part of this.
 *
 * Every 15 s (and on demand, for tests) one decision is made:
 *
 *   a repair already running      nothing (manual healing included)
 *   idle healing on               after IDLE minutes without conversation or
 *                                 speech (JARVIS_SELFHEAL_IDLE_MIN, default 3),
 *                                 at most once every GAP minutes
 *                                 (JARVIS_SELFHEAL_IDLE_GAP_MIN, default 30),
 *                                 and only for errors that are new or changed
 *                                 since their last investigation: investigate
 *                                 them; if one can be repaired at runtime, run
 *                                 the repair (healNow). The moment the owner
 *                                 speaks, that repair is stopped: the restart
 *                                 under way finishes, nothing new starts.
 *   conversation healing on       while the owner talks (or within a minute
 *                                 of the last activity): a new error is
 *                                 investigated at once (no interruption) and,
 *                                 if its repair is a restart, queued. Once the
 *                                 owner has been quiet for QUIET (1 minute),
 *                                 the queue runs. Errors fixed meanwhile are
 *                                 dropped; switching the mode off drops the
 *                                 queue; "self-heal now" runs at once and
 *                                 empties it.
 *
 * The only repairs are the existing runner's (core/repairRun.ts): restarts of
 * JARVIS's own voice services. Code is never changed here: a code defect is
 * investigated only, and code repair still needs the owner's typed approval.
 */

import { issueStore as defaultStore, isActive, type IssueStore, type Issue } from './issueStore.js';
import { repairRunner as defaultRunner, planFor, type RepairRunner } from './repairRun.js';
import { selfHealService as defaultService, idleAfterMs, idleGapMs, type SelfHealService } from './selfHealService.js';

/** The parts of core/conversationBus.ts used here. */
export interface BusLike {
  readonly isIdle: boolean;
  on(event: string, fn: () => void): unknown;
  off(event: string, fn: () => void): unknown;
}

export interface SchedulerDeps {
  service?: SelfHealService;
  store?: IssueStore;
  runner?: RepairRunner;
  bus?: BusLike;
  now?: () => number;
  log?: (line: string) => void;
  tickMs?: number;
}

export type TickResult = 'nothing' | 'investigated' | 'queued' | 'ran-queue' | 'ran-idle';

export interface QueuedRepair { issueId: string; component: string; queuedAt: string }

/** How long the owner must have been quiet before queued repairs run. */
export const QUIET_MS = 60_000;
const TICK_MS = 15_000;
const ACTIVITY = ['conversation:start', 'conversation:end', 'speaking:start', 'speaking:end', 'idle'];


/** New or changed since it was last investigated. */
function needsLook(issue: Issue): boolean {
  const at = issue.diagnosis.analyzedAt;
  return !at || Date.parse(issue.lastSeen) > Date.parse(at);
}

/** A runtime restart is its repair (the only automatic action that exists). */
function restartable(issue: Issue): boolean {
  return planFor(issue).kind === 'restart';
}

export class SelfHealScheduler {
  private queue = new Map<string, QueuedRepair>();
  private lastActivityAt: number;
  private lastIdleRunAt = Number.NEGATIVE_INFINITY;
  /** The run this scheduler started while idle: stopped when the owner speaks. */
  private idleRunId: string | null = null;
  private timer: NodeJS.Timeout | null = null;
  private ticking = false;
  private readonly onActivity = () => this.activity();

  constructor(private readonly deps: SchedulerDeps = {}) {
    this.lastActivityAt = this.now();
  }

  private get service(): SelfHealService { return this.deps.service ?? defaultService; }
  private get store(): IssueStore { return this.deps.store ?? defaultStore; }
  private get runner(): RepairRunner { return this.deps.runner ?? defaultRunner; }
  private now(): number { return this.deps.now?.() ?? Date.now(); }
  private log(line: string): void { (this.deps.log ?? ((l) => console.log(l)))(`[SelfHeal] ${line}`); }

  private attached = false;
  get running(): boolean { return this.attached; }

  /** Follow the conversation and decide every 15 s. Idempotent. */
  start(): void {
    if (this.attached) return;
    this.attached = true;
    this.lastActivityAt = this.now();
    for (const e of ACTIVITY) this.deps.bus?.on(e, this.onActivity);
    this.service.attachScheduler({
      queued: () => this.queued(),
      onHeal: () => { this.queue.clear(); },
      onModeChange: (mode, on) => { if (mode === 'conversation' && !on) this.queue.clear(); },
    });
    if (this.deps.tickMs !== 0) {
      this.timer = setInterval(() => { void this.tick(); }, this.deps.tickMs ?? TICK_MS);
      this.timer.unref?.();
    }
  }

  stop(): void {
    if (this.timer) { clearInterval(this.timer); this.timer = null; }
    for (const e of ACTIVITY) this.deps.bus?.off(e, this.onActivity);
    if (this.attached) this.service.attachScheduler(null);
    this.attached = false;
  }

  queued(): QueuedRepair[] {
    return [...this.queue.values()];
  }

  /** The owner is talking or JARVIS is speaking: an idle repair stops starting new actions. */
  private activity(): void {
    this.lastActivityAt = this.now();
    if (!this.idleRunId) return;
    const run = this.runner.active();
    if (run?.runId === this.idleRunId) {
      this.log(`you are talking: the idle repair ${run.runId} stops (a restart under way finishes; nothing new starts).`);
      this.runner.stop();
    }
    this.idleRunId = null;
  }

  /** One decision. Never throws. */
  async tick(): Promise<TickResult> {
    if (this.ticking) return 'nothing';
    this.ticking = true;
    try { return this.decide(); }
    catch (err) { this.log(`⚠️ ${(err as Error).message}`); return 'nothing'; }
    finally { this.ticking = false; }
  }

  private decide(): TickResult {
    const { idle, conversation } = this.service.settings();
    if (!conversation) this.queue.clear();
    if (!idle && !conversation) return 'nothing';
    if (this.runner.active()) return 'nothing';
    const t = this.now();
    const bus = this.deps.bus;
    const quietFor = bus && !bus.isIdle ? 0 : t - this.lastActivityAt;
    const active = this.store.active();

    // During a conversation: investigate at once, queue restarts.
    if (quietFor < QUIET_MS) {
      if (!conversation) return 'nothing';
      const fresh = active.filter(needsLook);
      if (!fresh.length) return 'nothing';
      this.service.investigate(fresh);
      let queued = 0;
      for (const i of fresh.filter(restartable)) {
        if (this.queue.has(i.issueId)) continue;
        this.queue.set(i.issueId, { issueId: i.issueId, component: i.component, queuedAt: new Date(t).toISOString() });
        queued++;
      }
      if (queued) this.log(`${queued} repair(s) queued until you finish talking: ${this.queued().map((q) => q.issueId).join(', ')}.`);
      return queued ? 'queued' : 'investigated';
    }

    // Quiet for a minute: the queued repairs run.
    if (conversation && this.queue.size) {
      const still = [...this.queue.keys()].map((id) => this.store.get(id)).filter((i): i is Issue => !!i && isActive(i) && restartable(i));
      this.queue.clear();
      if (still.length) {
        this.log(`you have finished: running ${still.length} queued repair(s).`);
        this.service.healNow('all');
        return 'ran-queue';
      }
    }

    // Idle healing.
    if (!idle || quietFor < idleAfterMs() || t - this.lastIdleRunAt < idleGapMs()) return 'nothing';
    const fresh = active.filter(needsLook);
    if (!fresh.length) return 'nothing';
    this.lastIdleRunAt = t;
    if (!fresh.some(restartable)) {
      this.service.investigate(fresh);
      this.log(`idle: investigated ${fresh.length} error(s); none can be repaired at runtime.`);
      return 'investigated';
    }
    const { run } = this.service.healNow('all');
    this.idleRunId = run.runId;
    this.log(`idle: repairing (${run.runId}); it stops if you speak.`);
    return 'ran-idle';
  }
}

let shared: SelfHealScheduler | null = null;

/** Start idle and conversation healing for this JARVIS (both act only when switched on). Idempotent. */
export async function startSelfHealScheduler(): Promise<SelfHealScheduler> {
  if (shared) return shared;
  const { conversationBus } = await import('./conversationBus.js');
  shared = new SelfHealScheduler({ bus: conversationBus });
  shared.start();
  return shared;
}
