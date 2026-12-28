/**
 * system/interfaceFeed.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS is doing right now, for the native window (interface/). Served
 * by the Control Center (system/controlCenter.ts) behind its login.
 *
 * It only reads: it listens to events JARVIS already emits and copies status
 * that already exists. It decides nothing, starts nothing and approves
 * nothing, and it keeps no history of its own.
 *
 * A caller asks with the number of the last answer it saw. It is answered at
 * once when something changed since, otherwise as soon as something does (or
 * after `waitMs`, unchanged). So the window needs one quiet request at a time
 * instead of asking again and again.
 */

import { randomUUID } from 'crypto';
import type { ApprovalRequest } from '../security/approvalRequest.js';
import { switchedOn } from './ownProgram.js';

/** Raised when the meaning of a field changes; the window checks it. */
export const FEED_VERSION = 1;
export const FEED_MAX_WAIT_MS = 10_000;
const MAX_WAITING = 8;
/** The approval gate announces nothing, so it is looked at while someone waits. */
const APPROVAL_LOOK_MS = 250;

export type FeedChange =
  | { kind: 'state' }
  | { kind: 'outcome'; status: string }
  | { kind: 'alert'; severity: string; message: string };

export interface FeedSources {
  agentState(): string;
  speaking(): boolean;
  approval(): ApprovalRequest | undefined;
  /** Calls back on every change; returns the function that stops it. */
  subscribe(onChange: (change: FeedChange) => void): () => void;
}

export interface LiveStatus {
  v: number;
  /** Changes when JARVIS was restarted. */
  boot: string;
  rev: number;
  state: string;
  speaking: boolean;
  approval: null | {
    id: string; action: string; target: string; why: string; effect: string;
    risk: number; reversible: string; source: string; agent?: string; needsCode: boolean; ageMs: number;
  };
  outcome: null | { status: string; agoMs: number };
  alert: null | { severity: string; message: string; agoMs: number };
  /** Whether the window may show the camera: JARVIS_CAMERA=off in .env keeps it off everywhere. */
  camera: boolean;
}

export class InterfaceFeed {
  private readonly boot = randomUUID();
  private rev = 1;
  private approvalId: string | undefined;
  private outcome: { status: string; at: number } | null = null;
  private alert: { severity: string; message: string; at: number } | null = null;
  private waiting = new Set<() => void>();
  private lookTimer: NodeJS.Timeout | undefined;
  private readonly unsubscribe: () => void;
  private closed = false;

  constructor(private readonly sources: FeedSources) {
    this.approvalId = sources.approval()?.id;
    this.unsubscribe = sources.subscribe((change) => {
      if (change.kind === 'outcome') this.outcome = { status: change.status, at: Date.now() };
      if (change.kind === 'alert') this.alert = { severity: change.severity, message: change.message.slice(0, 300), at: Date.now() };
      this.changed();
    });
  }

  /** The status now, or after the next change; undefined when too many callers wait. */
  async live(after: number, waitMs: number, signal?: AbortSignal): Promise<LiveStatus | undefined> {
    this.lookAtApproval();
    if (after === this.rev && waitMs > 0 && !this.closed && !signal?.aborted) {
      if (this.waiting.size >= MAX_WAITING) return undefined;
      await this.nextChange(Math.min(waitMs, FEED_MAX_WAIT_MS), signal);
    }
    return this.status();
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.unsubscribe();
    this.release();
  }

  private nextChange(ms: number, signal?: AbortSignal): Promise<void> {
    return new Promise((resolve) => {
      const done = () => {
        clearTimeout(timer);
        signal?.removeEventListener('abort', done);
        this.waiting.delete(done);
        if (this.waiting.size === 0) { clearInterval(this.lookTimer); this.lookTimer = undefined; }
        resolve();
      };
      const timer = setTimeout(done, ms);
      signal?.addEventListener('abort', done, { once: true });
      this.waiting.add(done);
      this.lookTimer ??= setInterval(() => this.lookAtApproval(), APPROVAL_LOOK_MS);
    });
  }

  private lookAtApproval(): void {
    const id = this.sources.approval()?.id;
    if (id !== this.approvalId) { this.approvalId = id; this.changed(); }
  }

  private changed(): void {
    this.rev++;
    this.release();
  }

  private release(): void {
    for (const done of [...this.waiting]) done();
  }

  private status(): LiveStatus {
    const now = Date.now();
    const a = this.sources.approval();
    return {
      v: FEED_VERSION,
      boot: this.boot,
      rev: this.rev,
      state: this.sources.agentState(),
      speaking: this.sources.speaking(),
      // Field by field: the code that approves a level 4 action must never leave the console.
      approval: a ? {
        id: a.id, action: a.action, target: a.target, why: a.why, effect: a.expectedEffect,
        risk: a.risk, reversible: a.reversibility, source: a.source, ...(a.agent ? { agent: a.agent } : {}),
        needsCode: a.strong, ageMs: Math.max(0, now - a.createdAt),
      } : null,
      outcome: this.outcome ? { status: this.outcome.status, agoMs: now - this.outcome.at } : null,
      alert: this.alert ? { severity: this.alert.severity, message: this.alert.message, agoMs: now - this.alert.at } : null,
      camera: switchedOn('JARVIS_CAMERA'),
    };
  }
}

/** JARVIS's own objects. Loaded only when a window asks, so nothing changes without one. */
export async function jarvisSources(): Promise<FeedSources> {
  const [{ agentStateMachine }, { conversationBus }, { approvalGate }, { taskGraphEngine }, { alertManager }] = await Promise.all([
    import('../core/agentStateMachine.js'),
    import('../core/conversationBus.js'),
    import('../security/approvalGate.js'),
    import('../core/taskGraphEngine.js'),
    import('../self_healing/alertManager.js'),
  ]);
  return {
    agentState: () => String(agentStateMachine.currentState),
    speaking: () => conversationBus.isSpeaking,
    approval: () => approvalGate.pendingRequest(),
    subscribe: (onChange) => {
      const state = () => onChange({ kind: 'state' });
      const finished = (r: { status?: string }) => onChange({ kind: 'outcome', status: String(r.status ?? 'unknown') });
      const interrupted = () => onChange({ kind: 'outcome', status: 'interrupted' });
      const alert = (a: { severity: string; message: string }) => onChange({ kind: 'alert', severity: a.severity, message: a.message });
      agentStateMachine.on('state_changed', state);
      const stopStart = conversationBus.subscribe('speaking:start', state);
      const stopEnd = conversationBus.subscribe('speaking:end', state);
      taskGraphEngine.on('graph_completed', finished);
      taskGraphEngine.on('graph_interrupted', interrupted);
      alertManager.on('alert', alert);
      return () => {
        agentStateMachine.off('state_changed', state);
        stopStart();
        stopEnd();
        taskGraphEngine.off('graph_completed', finished);
        taskGraphEngine.off('graph_interrupted', interrupted);
        alertManager.off('alert', alert);
      };
    },
  };
}
