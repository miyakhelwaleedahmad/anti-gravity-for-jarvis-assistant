/**
 * system/mindFeed.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The connector between JARVIS and its self-aware layer (the Rust program
 * jarvis-mind, docs/implementation/JARVIS_SELF_AWARE_PLAN.md, phase 2).
 * Served by the Control Center (system/controlCenter.ts) behind a key of its
 * own that opens nothing else.
 *
 *   out  GET  /api/mind/facts    what was observed about JARVIS's own parts and tools
 *   in   POST /api/mind/picture  what the layer concludes from it
 *   in   POST /api/mind/scene    what is going on at the PC (core/scene.ts)
 *   in   POST /api/mind/suggest  a subject JARVIS could speak of now; JARVIS
 *                                decides, with its own limits (core/firstWords.ts)
 *   in   POST /api/mind/improve  which recorded problem is worth a repair, and
 *                                whether a repair helped (core/improvements.ts)
 *
 * Only names of JARVIS's own tools, fixed words, numbers and times go either
 * way, and the plain name of the program in front comes in: no request, no
 * argument, no reply, no window title, no error text. So
 * nothing private leaves JARVIS here, and nothing the layer sends can be read
 * as an instruction. What it concludes is said and shown (core/selfPicture.ts);
 * nothing is allowed or refused because of it.
 *
 * It decides nothing and runs nothing. JARVIS works the same without the
 * layer: a picture that is not renewed is forgotten.
 */

import { randomUUID } from 'crypto';
import { FIRST_WORD_KINDS, type Answer, type FirstWordKind } from '../core/firstWords.js';
import type { ChangeFacts, IssueFacts } from '../core/improvements.js';
import type { Scene } from '../core/scene.js';
import { isToolFault, type LedgerOutcome, type LedgerPipeline, type LedgerStatus } from '../monitoring/healthLedger.js';

/** Raised when the meaning of a field changes; the layer checks it. */
export const MIND_VERSION = 1;
export const MIND_MAX_WAIT_MS = 10_000;
/** Changes that come together are sent together. */
const GATHER_MS = 300;
/** Nothing announces a voice program that went away, so it is looked at while the layer waits. */
const LOOK_MS = 1_000;
/** A picture the layer did not renew is not shown any more. */
export const PICTURE_KEPT_MS = 90_000;
const MAX_TOOLS = 400;
/** The name of a program: letters, digits and a few signs. */
const PROGRAM_NAME = /^[\p{L}\p{N} ._+-]{1,40}$/u;

export const MIND_PARTS = {
  wake_to_stt: 'wake_word',
  stt_to_brain: 'hearing',
  brain_to_tts: 'voice',
  brain_to_llm: 'language_model',
} as const satisfies Partial<Record<LedgerPipeline, string>>;
export type MindPart = typeof MIND_PARTS[keyof typeof MIND_PARTS];

/** What the layer may say of a part or a tool. */
export const STANDINGS = ['works', 'worked_before', 'fails', 'blocked', 'off', 'never_tried'] as const;
export type Standing = typeof STANDINGS[number];
/** How much the counted results say about a tool. */
export const PROOFS = ['enough', 'little', 'none'] as const;
export type Proof = typeof PROOFS[number];

export interface PartFacts {
  id: MindPart;
  state: LedgerStatus['state'];
  failuresInRow: number;
  /** Its program is not connected, or a part it needs fails. */
  blocked: boolean;
  /** The main one fails, and the backup answered since. */
  backupAnswers: boolean;
  /** No key is set for it. */
  keyMissing: boolean;
  lastAt: number | null;
  lastOk: boolean | null;
}

export interface ToolFacts {
  name: string;
  /** It cannot run on this computer. */
  off: boolean;
  /** Counted since `since`: calls that worked, and faults (a refusal or bad input is not one). */
  ok: number;
  failed: number;
  /** Of those, the calls whose effect was looked at afterwards. */
  checkedOk: number;
  checkedFailed: number;
  failuresInRow: number;
  lastOkAt: number | null;
  lastFailedAt: number | null;
}

export interface MindFacts {
  v: number;
  /** Changes when JARVIS was restarted: the counts start again. */
  boot: string;
  rev: number;
  now: number;
  since: number;
  parts: PartFacts[];
  tools: ToolFacts[];
  /** Background goals that are open or ended within a day: ids and times, no words. */
  goals: GoalFacts[];
  /** Recorded problems of the last 14 days, and repairs that are watched: ids, counts and times. */
  issues: IssueFacts[];
  changes: ChangeFacts[];
}

export interface GoalFacts {
  id: string;
  dueAt: number | null;
  /** It waits for the owner: an approval, a check, or it is stuck. */
  needsYou: boolean;
  /** When it last changed. */
  at: number;
  ended: boolean;
}

export interface MindPicture {
  parts: { id: MindPart; standing: Standing }[];
  /** The last two from the layer's 0.5.0 on; null before. */
  tools: { name: string; standing: Standing; ok: number; failed: number; failuresInRow: number | null; proof: Proof | null }[];
}

export interface MindSources {
  /** The state of a part now, from the health ledger. */
  part(pipeline: LedgerPipeline): LedgerStatus;
  hasModelKey(): boolean;
  tools(): { name: string; off: boolean }[];
  goals?(): GoalFacts[];
  /** Offers a subject to the gate for speaking first. */
  suggest?(kind: FirstWordKind, about: string, since: number | null): Promise<Answer>;
  improvements?: { facts(): { issues: IssueFacts[]; changes: ChangeFacts[] }; accept(propose: unknown, judged: unknown): Promise<string | undefined> };
  /** Calls back on every change; returns the function that stops it. */
  subscribe(on: {
    changed(): void;
    call(c: { tool: string; success: boolean; error?: string; timestamp: number }): void;
    check(c: { tool: string; status: 'verified' | 'failed' }): void;
  }): () => void;
}

type Counts = Omit<ToolFacts, 'name' | 'off'>;

export class MindFeed {
  private readonly boot = randomUUID();
  private readonly since = Date.now();
  private readonly counts = new Map<string, Counts>();
  private rev = 1;
  private seen = '';
  private waiting: (() => void) | undefined;
  private gather: NodeJS.Timeout | undefined;
  private received: { picture: MindPicture; at: number } | undefined;
  private seenAtPc: Scene | undefined;
  private readonly unsubscribe: () => void;
  private closed = false;

  constructor(private readonly sources: MindSources) {
    this.seen = this.outline();
    this.unsubscribe = sources.subscribe({
      changed: () => this.changed(),
      call: (c) => {
        const n = this.of(c.tool);
        if (c.success) {
          n.ok++;
          n.failuresInRow = 0;
          n.lastOkAt = c.timestamp;
        } else if (isToolFault(c.error)) {
          n.failed++;
          n.failuresInRow++;
          n.lastFailedAt = c.timestamp;
        } else return;
        this.changed();
      },
      check: (c) => {
        const n = this.of(c.tool);
        if (c.status === 'verified') n.checkedOk++; else n.checkedFailed++;
        this.changed();
      },
    });
  }

  /** The facts now, or after the next change. A newer question takes the place of one that waits. */
  async facts(after: number, waitMs: number, signal?: AbortSignal): Promise<MindFacts> {
    this.waiting?.();
    this.look();
    if (after === this.rev && waitMs > 0 && !this.closed && !signal?.aborted) {
      await this.nextChange(Math.min(waitMs, MIND_MAX_WAIT_MS), signal);
    }
    return this.read();
  }

  /** Takes the layer's picture, or says why not. */
  accept(body: unknown): string | undefined {
    const b = body as { v?: unknown; boot?: unknown; parts?: unknown; tools?: unknown } | null;
    if (b?.v !== MIND_VERSION) return 'another version';
    if (b.boot !== this.boot) return 'about another run of JARVIS';
    if (!Array.isArray(b.parts) || !Array.isArray(b.tools) || b.tools.length > MAX_TOOLS) return 'not a picture';
    const ids = new Set<unknown>(Object.values(MIND_PARTS));
    const names = new Set<unknown>(this.sources.tools().map((t) => t.name));
    const standing = (s: unknown): s is Standing => STANDINGS.includes(s as Standing);
    const count = (n: unknown): n is number => Number.isSafeInteger(n) && (n as number) >= 0;
    const picture: MindPicture = { parts: [], tools: [] };
    for (const p of b.parts as Record<string, unknown>[]) {
      if (!p || !ids.delete(p['id']) || !standing(p['standing'])) return 'an unknown part';
      picture.parts.push({ id: p['id'] as MindPart, standing: p['standing'] });
    }
    for (const t of b.tools as Record<string, unknown>[]) {
      if (!t || !names.delete(t['name']) || !standing(t['standing']) || !count(t['ok']) || !count(t['failed'])) return 'an unknown tool';
      const row = t['failuresInRow'] ?? null;
      const proof = t['proof'] ?? null;
      if ((row !== null && !count(row)) || (proof !== null && !PROOFS.includes(proof as Proof))) return 'an unknown tool';
      picture.tools.push({ name: t['name'] as string, standing: t['standing'], ok: t['ok'], failed: t['failed'], failuresInRow: row, proof: proof as Proof | null });
    }
    this.received = { picture, at: Date.now() };
    return undefined;
  }

  /** The layer's picture while it is fresh. */
  picture(now = Date.now()): (MindPicture & { at: number }) | undefined {
    const r = this.received;
    return r && now - r.at <= PICTURE_KEPT_MS ? { ...r.picture, at: r.at } : undefined;
  }

  /** Takes what the layer sees at the PC, or says why not. */
  acceptScene(body: unknown): string | undefined {
    const b = body as Record<string, unknown> | null;
    if (b?.['v'] !== MIND_VERSION) return 'another version';
    const { app, private: hidden, owner, fullScreen } = b;
    if (app !== null && !(typeof app === 'string' && PROGRAM_NAME.test(app))) return 'not a program name';
    if (owner !== 'here' && owner !== 'away' && owner !== 'locked') return 'not a scene';
    if (typeof hidden !== 'boolean' || typeof fullScreen !== 'boolean') return 'not a scene';
    const at = Date.now();
    // From the layer's 0.4.0 on.
    const since = (seconds: unknown) => (Number.isSafeInteger(seconds) && (seconds as number) >= 0 && (seconds as number) < 1e8 ? at - (seconds as number) * 1000 : null);
    this.seenAtPc = { app, private: hidden, owner, fullScreen, appSince: since(b['appSeconds']), ownerSince: since(b['ownerSeconds']), at };
    return undefined;
  }

  /** What the layer sees at the PC, while it is fresh. */
  scene(now = Date.now()): Scene | undefined {
    const s = this.seenAtPc;
    return s && now - s.at <= PICTURE_KEPT_MS ? s : undefined;
  }

  /** Takes a subject the layer proposes, and answers what became of it. */
  async suggest(body: unknown): Promise<Answer | undefined> {
    const b = body as Record<string, unknown> | null;
    if (b?.['v'] !== MIND_VERSION || b['boot'] !== this.boot || !this.sources.suggest) return undefined;
    const kind = b['kind'] as FirstWordKind;
    const about = b['about'];
    const since = b['since'] ?? null;
    if (!FIRST_WORD_KINDS.includes(kind) || typeof about !== 'string' || (since !== null && !Number.isSafeInteger(since))) return undefined;
    // Only about something JARVIS itself told the layer of.
    const known = kind === 'while_away' ? about === '' : kind === 'tool_stopped' ? this.sources.tools().some((t) => t.name === about) : !!this.sources.goals?.().some((g) => g.id === about);
    return known ? this.sources.suggest(kind, about, since as number | null) : undefined;
  }

  /** Takes what the layer says about repairs, or says why not. */
  async improve(body: unknown): Promise<string | undefined> {
    const b = body as Record<string, unknown> | null;
    if (b?.['v'] !== MIND_VERSION || b['boot'] !== this.boot || !this.sources.improvements) return 'about another run of JARVIS';
    return this.sources.improvements.accept(b['propose'], b['judged']);
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.unsubscribe();
    clearTimeout(this.gather);
    this.received = undefined;
    this.seenAtPc = undefined;
    this.waiting?.();
  }

  private of(tool: string): Counts {
    let n = this.counts.get(tool);
    if (!n) {
      n = { ok: 0, failed: 0, checkedOk: 0, checkedFailed: 0, failuresInRow: 0, lastOkAt: null, lastFailedAt: null };
      this.counts.set(tool, n);
    }
    return n;
  }

  private parts(): PartFacts[] {
    return (Object.entries(MIND_PARTS) as [LedgerPipeline, MindPart][]).map(([pipeline, id]) => {
      const s = this.sources.part(pipeline);
      return {
        id,
        state: s.state,
        failuresInRow: s.failuresInRow,
        blocked: !!s.blockedBy,
        backupAnswers: !!s.backupAnswers,
        keyMissing: id === 'language_model' && !this.sources.hasModelKey(),
        lastAt: s.last?.at ?? null,
        lastOk: s.last?.ok ?? null,
      };
    });
  }

  private read(): MindFacts {
    return {
      v: MIND_VERSION, boot: this.boot, rev: this.rev, now: Date.now(), since: this.since,
      parts: this.parts(),
      tools: this.sources.tools().map(({ name, off }) => ({ name, off, ...this.of(name) })),
      goals: this.sources.goals?.().slice(0, 100) ?? [],
      ...(this.sources.improvements?.facts() ?? { issues: [], changes: [] }),
    };
  }

  private nextChange(ms: number, signal?: AbortSignal): Promise<void> {
    return new Promise((resolve) => {
      const done = () => {
        clearTimeout(timer);
        clearInterval(look);
        signal?.removeEventListener('abort', done);
        if (this.waiting === done) this.waiting = undefined;
        resolve();
      };
      const timer = setTimeout(done, ms);
      const look = setInterval(() => this.look(), LOOK_MS);
      signal?.addEventListener('abort', done, { once: true });
      this.waiting = done;
    });
  }

  /** What can change without being announced: a program that left, an age, a key. */
  private outline(): string {
    return JSON.stringify(this.parts().map((p) => [p.state, p.blocked, p.keyMissing]));
  }

  private look(): void {
    const outline = this.outline();
    if (outline !== this.seen) { this.seen = outline; this.changed(); }
  }

  private changed(): void {
    if (this.closed) return;
    this.rev++;
    this.gather ??= setTimeout(() => { this.gather = undefined; this.waiting?.(); }, GATHER_MS);
  }
}

/** JARVIS's own objects. Loaded only when the layer asks, so nothing changes without it. */
export async function jarvisMindSources(): Promise<MindSources> {
  const [{ healthLedger }, { toolRegistryV2 }, { nodeBridge }, { llmStatus }, { goalManager }, { firstWords }, { improvements }] = await Promise.all([
    import('../monitoring/healthLedger.js'),
    import('../core/toolRegistryV2.js'),
    import('../bridge/nodeBridge.js'),
    import('../bridge/llmStatus.js'),
    import('../core/goalManager.js'),
    import('../core/firstWords.js'),
    import('../core/improvements.js'),
  ]);
  return {
    part: (pipeline) => healthLedger.status(pipeline, nodeBridge.getReadyClients()),
    hasModelKey: () => llmStatus.snapshot().hasKey,
    tools: () => toolRegistryV2.names().map((name) => ({ name, off: !!toolRegistryV2.unavailableBecause(name) })),
    goals: () => {
      let all: ReturnType<typeof goalManager.listGoals>;
      try { all = goalManager.listGoals(); } catch { return []; } // still loading
      const dayAgo = Date.now() - 24 * 3600_000;
      return all.filter((g) => g.kind && g.kind !== 'request').map((g) => ({
        id: g.id, dueAt: g.policy?.deadline ?? null, at: g.completedAt ?? g.updatedAt,
        needsYou: g.status === 'blocked' || (g.status === 'waiting' && (g.waitingFor === 'approval' || g.waitingFor === 'review')),
        ended: ['completed', 'failed', 'cancelled', 'expired'].includes(g.status),
      })).filter((g) => !g.ended || g.at >= dayAgo);
    },
    suggest: (kind, about, since) => firstWords.offer(kind, about, since),
    improvements,
    subscribe: (on) => {
      // The registry has no way to stop listening: a closed feed is not called again.
      let open = true;
      const outcome = (_: LedgerOutcome) => on.changed();
      healthLedger.on('outcome', outcome);
      toolRegistryV2.onCall((c) => { if (!open) return; on.call(c); if (c.success) improvements.worked(c.tool); });
      toolRegistryV2.onVerification((c) => { if (open) on.check(c); });
      return () => { open = false; healthLedger.off('outcome', outcome); };
    },
  };
}
