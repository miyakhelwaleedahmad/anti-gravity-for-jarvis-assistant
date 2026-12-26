/**
 * memory/memoryManager.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Manages short-term (conversation) and long-term (fact) memory.
 *
 * Phase 1 UPGRADES (memory-driven planning):
 *   - LongTermFact: added `lastAccessed` timestamp + `accessCount`
 *   - searchFacts(): boosts importance of retrieved facts (reinforcement)
 *   - decayMemory(): scheduled decay — lowers importance of stale facts
 *   - retrieveForPlanning(): rich scoring combining importance + recency + query
 *     relevance; returns formatted string ready for LLM system prompt injection
 *
 * Original fixes preserved:
 *   - db.write() debounced at 500ms
 *   - Multi-token scoring in searchFacts()
 */

import { Low } from "lowdb";
import { JSONFile } from "lowdb/node";
import path from "path";
import { dataRoot } from "../core/workspaceRoot.js";
import { memoryConfig } from "../config/llmconfig.js";
import { pipelineRegistry } from "../self_healing/pipelineRegistry.js";
import { spawn, ChildProcess } from "child_process";
import * as readline from "readline";
import { graphMemory } from "./graphMemory.js";
import { redact } from "../security/redactor.js";
import { vectorHeaders } from "./vectorAuth.js";
import { negative, sameSubjectOpposite } from './factPolarity.js';
import { changesFact, rankFacts } from './factRules.js';
import {
  initRedis,
  cacheVectorResult,
  getCachedVectorResult,
  invalidateVectorCache,
  invalidateContextCache,
  cacheRecentMessages,
  getCachedRecentMessages,
  cacheEmbedding,
} from "./redisCache.js";

/**
 * Whether search may return the fact. "Failed task: …" notes (source
 * agent_failure) are a log, not knowledge: returned for planning they were
 * reinforced (+0.5 importance per use) until they filled memory (BUG-15).
 * They stay on disk; failures are recorded as episodes and on the goal.
 */
function recallable(f: { source?: string }): boolean {
  return f.source !== 'agent_failure';
}

/** JARVIS_VECTOR_SEARCH_BUDGET_MS (default 1500, 100–10000): how long a search waits for the vector service. */
export function vectorSearchBudgetMs(env: NodeJS.ProcessEnv = process.env): number {
  const n = Number(env['JARVIS_VECTOR_SEARCH_BUDGET_MS']);
  return Number.isFinite(n) && n >= 100 && n <= 10_000 ? n : 1500;
}

/** The result, or [] when it takes longer than `ms` (the request is left to finish). */
async function withinBudget<T>(p: Promise<T[]>, ms: number): Promise<T[]> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<T[]>((resolve) => {
    timer = setTimeout(() => {
      console.log(`[Memory] Vector search took over ${ms} ms; using keyword search.`);
      resolve([]);
    }, ms);
  });
  try {
    return await Promise.race([p, late]);
  } finally {
    clearTimeout(timer);
  }
}

// ─── Types ────────────────────────────────────────────────────────────────────

export interface MemoryEntry {
  id: string;
  role: "user" | "assistant" | "system";
  content: string;
  timestamp: number;
  tags?: string[] | undefined;
}

export interface LongTermFact {
  id: string;
  fact: string;
  source: string;
  timestamp: number;
  importance: number;     // 1–10 — dynamically adjusted by decay/reinforcement
  // ── PHASE 1: memory scoring fields ───────────────────────────────────────
  lastAccessed: number;  // epoch ms — updated each time fact is retrieved
  accessCount: number;   // total retrieval count — used in importance boost
  // ── PHASE 2: Conflict Resolution ───────────────────────────────────────
  confidence: number;    // 0.0 to 1.0 — confidence in this fact
  version: number;       // increments on updates/merges
  /** Decay has been applied up to this time (decayMemory runs on a schedule). */
  decayedThrough?: number;
  /**
   * Where the fact came from (SEC-05): the owner said it, JARVIS inferred it,
   * or it was gathered from outside (web pages, documents, research). Facts
   * stored before this field existed get it from `source` (factOrigin()).
   */
  origin?: FactOrigin;
  /** The owner was asked and said yes (save_relation). It never fades and is never trimmed. */
  confirmed?: true;
}

export type FactOrigin = 'user' | 'agent' | 'external';

/** Sources that are the owner's own words. */
const USER_SOURCES = new Set(['conversation', 'user', 'user_feedback', 'owner']);
/** Sources gathered from outside JARVIS (web, documents, agents' research). */
const EXTERNAL_SOURCES = new Set(['agents', 'research', 'web', 'document', 'documents', 'news']);

/** A fact's origin: its own field, or derived from its source (older facts). */
export function factOrigin(f: Pick<LongTermFact, 'origin' | 'source'>): FactOrigin {
  if (f.origin) return f.origin;
  const source = String(f.source ?? '').toLowerCase();
  if (USER_SOURCES.has(source)) return 'user';
  if (EXTERNAL_SOURCES.has(source)) return 'external';
  return 'agent';
}

/**
 * Whether only the owner may remove or replace a fact: they confirmed it. A
 * "relation" was always the owner's own statement (save_relation), also when it
 * was saved before `confirmed` existed.
 */
export function staysForGood(f: Pick<LongTermFact, 'confirmed' | 'source'>): boolean {
  return f.confirmed === true || f.source === 'relation';
}

/** Whether `newer` may take the place of an opposite fact: nothing but the owner replaces the owner. */
function mayReplace(newer: LongTermFact, older: LongTermFact): boolean {
  if (staysForGood(newer)) return true;
  return !staysForGood(older) && !(factOrigin(newer) === 'external' && factOrigin(older) === 'user');
}

/** What forgetting did, store by store (OPS-03): nothing is reported as gone that was not removed. */
export interface ForgetReport {
  removed: Array<{ id: string; fact: string }>;
  /** The semantic index: 'deleted', 'not running' or the error. */
  vectorIndex: string[];
}

/**
 * A fact that a newer one said the other way round replaced (owner, 2026-12-10):
 * kept as history, never deleted, and not used as a current fact.
 */
export interface SupersededFact extends LongTermFact {
  supersededAt: number;
  /** The id of the newer fact that replaced it. */
  supersededBy: string;
  reason: string;
}

interface MemoryDB {
  shortTerm: MemoryEntry[];
  longTerm: LongTermFact[];
  sessionId: string;
  sessionSummary: string | null;
  /** History of replaced facts, in the same file (no other database). */
  superseded?: SupersededFact[];
}

// ─── Memory Manager ───────────────────────────────────────────────────────────

export class MemoryManager {
  private db!: Low<MemoryDB>;
  private initialized = false;

  /** Debounce timer for db.write() */
  private writeTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly WRITE_DEBOUNCE_MS = Number(process.env.JARVIS_MEMORY_WRITE_DEBOUNCE_MS ?? 2000);

  // FIX-2: Write-through STM buffer.
  // addMessage() writes here synchronously so getShortTerm() is always current.
  // scheduledWrite() still debounces the disk I/O — no change to I/O cost.
  private shortTermBuffer: MemoryEntry[] = [];

  // Vector Memory Process
  private vectorProc: ChildProcess | null = null;
  private vectorApiFails = 0;
  private vectorApiCircuitOpen = false;
  private initPromise: Promise<void> | null = null;

  public get isVectorCircuitOpen(): boolean {
    return this.vectorApiCircuitOpen;
  }

  /**
   * STARTUP-RACE-FIX: Lazy-loaded reference to the VectorMemorySupervisor.
   * Uses dynamic import to avoid circular dependency (supervisor imports memoryManager).
   * Once resolved, the reference is cached for all subsequent calls.
   */
  private _supervisorRef: {
    isStartupReady: () => boolean;
    waitUntilReady: (ms?: number) => Promise<boolean>;
    isHealthy?: () => boolean;
    isRunning?: () => boolean;
  } | null = null;
  private _supervisorLoading: Promise<void> | null = null;

  private async getSupervisor(): Promise<typeof this._supervisorRef> {
    if (this._supervisorRef) return this._supervisorRef;
    if (!this._supervisorLoading) {
      this._supervisorLoading = import('./vectorMemorySupervisor.js').then(mod => {
        this._supervisorRef = mod.vectorMemorySupervisor;
      }).catch(() => {
        // If import fails, supervisor is unavailable — that's OK
        this._supervisorRef = null;
      });
    }
    await this._supervisorLoading;
    return this._supervisorRef;
  }

  async init(): Promise<void> {
    if (this.initPromise) {
      return this.initPromise;
    }
    this.initPromise = this._init();
    return this.initPromise;
  }

  private async _init(): Promise<void> {
    if (this.initialized) {
      console.log("[Memory] Already initialized. Skipping duplicate init().");
      return;
    }

    const dbPath = path.resolve(dataRoot(process.cwd()), memoryConfig.dbPath);
    this.cacheScope = dbPath;
    const adapter = new JSONFile<MemoryDB>(dbPath);

    this.db = new Low<MemoryDB>(adapter, {
      shortTerm: [],
      longTerm: [],
      sessionId: this.generateId(),
      sessionSummary: null,
    });

    await this.db.read();

    this.db.data.shortTerm ??= [];
    this.db.data.longTerm ??= [];
    this.db.data.sessionId ??= this.generateId();
    this.db.data.sessionSummary ??= null;
    this.db.data.superseded ??= [];
    // Opposite pairs stored before 2026-12-06 (or by an older JARVIS): the newest is kept.
    this.resolveStoredContradictions();

    this.shortTermBuffer = [...this.db.data.shortTerm];
    await this.db.write();
    this.initialized = true;

    initRedis();

    if (this.db.data.longTerm.length > 0) {
      this.rebuildVectorIndexInBackground();
    }

    console.log("[Memory] Initialized. Short-term:", this.db.data.shortTerm.length, "Long-term:", this.db.data.longTerm.length);
  }

  /** Timestamp of manager initialization — used for circuit breaker grace period. */
  private readonly _initTime = Date.now();
  /**
   * Grace period after startup during which vector API failures do NOT open
   * the circuit breaker. The Python FastAPI server needs ~15s to load the
   * sentence-transformer model; failures during this window are expected.
   * BUG-FIX (2026-07-17): Previously the circuit opened in the first 15s,
   * then stayed closed for 60s, silently blocking all vector operations.
   */
  private readonly VECTOR_STARTUP_GRACE_MS = 25_000; // 25s — model loads in ~15s

  private async vectorRequest(action: string, payload: any): Promise<any> {
    if (this.vectorApiCircuitOpen) {
      throw new Error("Vector API circuit breaker open");
    }

    // ── Tuned constants ──────────────────────────────────────────────────────
    // Embedding/search can take 1-3s on cold paths or large text.
    // Health/stats probes should respond in <1s.
    const isProbe = action === 'stats' || action === 'health' || action === 'liveness';
    const REQUEST_TIMEOUT_MS = isProbe ? 2_000 : 5_000;
    const MAX_RETRIES = 1;             // total attempts: 1 primary + 1 retry
    const RETRY_BACKOFF_MS  = 200;     // 200ms between attempts
    const CIRCUIT_FAIL_THRESHOLD = 3;  // open after 3 consecutive CONNECTION failures

    // Check if we are still within the startup grace period.
    const isStartupGrace = (Date.now() - this._initTime) < this.VECTOR_STARTUP_GRACE_MS;

    // STARTUP-RACE-FIX: During startup grace period, check if the supervisor
    // has confirmed the Vector API is ready. If not, DON'T attempt the HTTP
    // request — it will hit ECONNREFUSED and increment vectorApiFails, which
    // can trip the circuit breaker before the server finishes loading.
    if (isStartupGrace) {
      const supervisor = await this.getSupervisor();
      if (supervisor && !supervisor.isStartupReady()) {
        const err = new Error(
          'Vector API not ready yet (startup synchronisation gate). ' +
          'The supervisor will notify when the service is healthy.'
        );
        (err as any).notReady = true;
        throw err;
      }
    }

    // After the startup window the supervisor still knows best. While it runs
    // the service but has not yet seen /health succeed, the model is loading
    // (minutes on a slow PC) or the process is being restarted. Requests made
    // then failed with "fetch failed", tripped the circuit breaker every 30 s
    // and filled the log. Fail fast instead, without counting a failure.
    // Probes are exempt: they are how readiness is detected.
    if (!isStartupGrace && !isProbe) {
      const supervisor = await this.getSupervisor();
      if (supervisor?.isRunning?.() && supervisor.isHealthy && !supervisor.isHealthy()) {
        const err = new Error('Vector API not ready yet (the supervisor reports it is still starting).');
        (err as any).notReady = true;
        throw err;
      }
    }

    const isGet = action === 'stats' || action === 'health' || action === 'liveness' || action === 'entries';

    let attempt = 0;
    while (attempt <= MAX_RETRIES) {
      try {
        const controller = new AbortController();
        const timeout = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);
        
        const response = await fetch(`http://127.0.0.1:8000/${action}`, {
          method: isGet ? 'GET' : 'POST',
          headers: {
            'Content-Type': 'application/json',
            // The service refuses requests without it (SEC-18).
            ...vectorHeaders(),
            // Connection keep-alive — Node.js reuses the underlying TCP socket
            // instead of creating a new connection per request. Eliminates ~30ms
            // per-request overhead and prevents ephemeral port exhaustion on Windows.
            'Connection': 'keep-alive',
          },
          body: isGet ? undefined : JSON.stringify(payload),
          signal: controller.signal,
          // Enable Node.js built-in connection pooling via keepalive
          keepalive: true,
        });
        
        clearTimeout(timeout);
        
        if (!response.ok) {
          const text = await response.text();
          const err = new Error(`HTTP Error ${response.status}: ${text}`);
          if (response.status === 503) {
            // 503 means the server IS alive but the model is still loading.
            // This is NOT a connection failure — do NOT count toward circuit breaker.
            (err as any).noRetry = true;
            (err as any).isServiceUnavailable = true;
          } else if (response.status === 504) {
            // 504 = server-side timeout (our FastAPI middleware). Retryable.
            (err as any).isTimeout = true;
          }
          throw err;
        }
        
        // Success — reset consecutive failure counter
        this.vectorApiFails = 0;
        return await response.json();
      } catch (err) {
        attempt++;

        // ── Error Classification ──────────────────────────────────────────
        // Only CONNECTION-level failures (ECONNREFUSED, DNS, socket reset)
        // should count toward the circuit breaker threshold.
        // Timeouts, 503s, and 504s indicate the server IS alive but busy/loading.
        const errMsg = (err as Error).message ?? '';
        const isAbortTimeout = (err as Error).name === 'AbortError' || errMsg.includes('aborted');
        const is503 = (err as any).isServiceUnavailable === true;
        const is504 = (err as any).isTimeout === true;
        const isConnectionFailure = !isAbortTimeout && !is503 && !is504;

        if (isStartupGrace) {
          // During grace period: log at debug level, never trip circuit breaker.
          console.log(`[Memory] Vector request failed during startup grace (attempt ${attempt}): ${errMsg}`);
        } else {
          // Only increment failure counter for real connection failures
          if (isConnectionFailure) {
            this.vectorApiFails++;
            console.warn(`[Memory] Vector connection failure (attempt ${attempt}, fails=${this.vectorApiFails}):`, errMsg);
          } else if (isAbortTimeout) {
            console.warn(`[Memory] Vector request timeout after ${REQUEST_TIMEOUT_MS}ms (attempt ${attempt}): ${action}`);
          } else if (is503) {
            console.log(`[Memory] Vector model not ready (503) — will not retry: ${action}`);
          } else {
            console.warn(`[Memory] Vector request error (attempt ${attempt}):`, errMsg);
          }

          // Open circuit breaker only on consecutive CONNECTION failures
          if (isConnectionFailure && this.vectorApiFails >= CIRCUIT_FAIL_THRESHOLD) {
            this.vectorApiCircuitOpen = true;
            console.error("[Memory] CRITICAL: Vector API circuit breaker opened!");
            // Auto-reset after 30s. Supervisor will also reset on recovery.
            setTimeout(() => {
              this.vectorApiCircuitOpen = false;
              this.vectorApiFails = 0;
              console.log("[Memory] Vector API circuit breaker auto-reset — will retry.");
            }, 30_000);
          }
        }

        // ── Retry Decision ────────────────────────────────────────────────
        // Do NOT retry: 503 (model loading — pointless to retry immediately)
        // DO retry: timeouts (transient), connection errors (may recover)
        if (attempt > MAX_RETRIES || (err as any).noRetry) throw err;
        await new Promise(r => setTimeout(r, RETRY_BACKOFF_MS));
      }
    }
  }

  /**
   * @param factId Stable LowDB id for this text. Sent to the vector service so
   *   search hits can be joined back by id rather than by exact string equality,
   *   which silently dropped results after any normalisation drift (JARVIS-003).
   */
  async embed(text: string, factId?: string): Promise<number[]> {
    // Always sent to the service: the POST is what stores the vector. A Redis
    // cache hit used to return here, so after the first run a rebuild said
    // "embedded 45/45" while the store held 3 vectors (BUG-14).
    const res = await this.vectorRequest('embed', { text, ...(factId ? { fact_id: factId } : {}) });
    if (res?.embedding) {
      cacheEmbedding(text, res.embedding).catch(() => {});
    }
    return res.embedding;
  }

  async deleteVector(text: string): Promise<void> {
    await this.deleteVectorReported(text);
  }

  /** Removes `text` from the semantic index; says what happened instead of only logging it. */
  async deleteVectorReported(text: string): Promise<string> {
    try {
      const res = await this.vectorRequest('delete', { text });
      if (res?.error) {
        console.warn(`[Memory] Vector delete returned error: ${res.error}`);
        return `error: ${String(res.error).slice(0, 120)}`;
      }
      console.log(`[Memory] Vector deleted: "${text.slice(0, 60)}" (remaining: ${res?.remaining ?? '?'})`);
      return 'deleted';
    } catch (err) {
      // Still starting (owner's PC, 2026-12-03: the start-up tidy-up's
      // removals failed and were never retried, so removed facts stayed in the
      // index). Queued, and done when the supervisor reports the service up.
      if ((err as { notReady?: boolean })?.notReady) {
        if (this.pendingVectorDeletes.size === 0) {
          console.log('[Memory] Vector service still starting: removals from its index are queued until it is up.');
        }
        this.pendingVectorDeletes.add(text);
        return 'queued: the vector service is still starting; removed from the index when it is up';
      }
      console.error(`[Memory] deleteVector failed: ${err}`);
      return `not reachable: ${String(err instanceof Error ? err.message : err).slice(0, 120)}`;
    }
  }

  /** Index removals asked for while the vector service was starting. */
  private pendingVectorDeletes = new Set<string>();
  private flushingVectorDeletes = false;

  /**
   * Done when the service is up. A text that is a fact again by then (saved
   * again) keeps its vector. One that hits a still-starting service again
   * is queued again.
   */
  private async flushPendingVectorDeletes(): Promise<void> {
    if (this.flushingVectorDeletes || this.pendingVectorDeletes.size === 0) return;
    this.flushingVectorDeletes = true;
    try {
      const texts = [...this.pendingVectorDeletes];
      this.pendingVectorDeletes.clear();
      let removed = 0;
      let kept = 0;
      for (const text of texts) {
        if (this.db.data.longTerm.some((f) => f.fact === text)) { kept++; continue; }
        if ((await this.deleteVectorReported(text)) === 'deleted') removed++;
      }
      console.log(`[Memory] Vector service is up: removed ${removed} of ${texts.length} queued fact(s) from its index` +
        (kept ? ` (${kept} kept: saved again)` : '') + '.');
    } finally {
      this.flushingVectorDeletes = false;
    }
  }

  /**
   * @param opts.rethrow — throw instead of returning []. Memory search wants []
   *   (it falls back to keyword matching); document search must tell "nothing
   *   matched" apart from "search is down".
   */
  async searchVector(query: string, top_k: number = 3, opts: { rethrow?: boolean } = {}): Promise<any[]> {
    try {
      const res = await this.vectorRequest('search', { query, top_k });
      return res.results || [];
    } catch (err) {
      // A service that is still loading is expected, not an error worth a line per search.
      if (!(err as { notReady?: boolean })?.notReady) {
        console.error("[Memory] Vector DB failed, semantic search bypassed.");
      }
      if (opts.rethrow) {
        throw new Error(`the vector memory service is unavailable (${err instanceof Error ? err.message : String(err)})`);
      }
      return [];
    }
  }

  private async isVectorHealthy(): Promise<boolean> {
    if (this.vectorApiCircuitOpen) return false;
    try {
      // Use /health (not /stats) — /health returns 503 when the model isn't ready,
      // while /stats always returns 200 regardless of model state.
      const res = await this.vectorRequest('health', {});
      return res?.status === 'ready';
    } catch {
      return false;
    }
  }

  private rebuildVectorIndexInBackground(): void {
    // Previously hard-capped at 10. Combined with a vector store that had no
    // persistence, that capped semantic recall at 10 facts across every restart
    // no matter how many facts LowDB held. The store now persists, so this
    // rebuild is only a fallback for a missing/refused store — and it covers
    // every fact by default (JARVIS-002).
    const rawLimit = Number(process.env['JARVIS_VECTOR_REBUILD_LIMIT'] ?? '0');
    const limit = Number.isFinite(rawLimit) && rawLimit > 0 ? rawLimit : Infinity;

    const candidates = [...this.db.data.longTerm]
      .sort((a, b) => (b.importance - a.importance) || (b.timestamp - a.timestamp))
      .slice(0, limit === Infinity ? undefined : limit);

    console.log(`[Memory] Scheduling vector rebuild for ${candidates.length}/${this.db.data.longTerm.length} facts.`);

    setTimeout(async () => {
      if (!(await this.isVectorHealthy())) {
        // Not skipped for good: the supervisor calls onVectorServiceHealthy()
        // once the service is up. Before, the facts were simply never indexed.
        this.vectorRebuildPending = true;
        console.log('[Memory] Vector rebuild deferred: the vector service is not up yet; it will run when it is.');
        return;
      }

      let embedded = 0;
      let index = 0;
      const worker = async () => {
        while (index < candidates.length) {
          const fact = candidates[index++];
          try {
            await this.embed(fact.fact, fact.id);
            embedded++;
          } catch {
            // Non-fatal. Circuit breaker handles repeated failures.
          }
        }
      };

      // One at a time: the service encodes one text at a time anyway, and three
      // queued writes made a planning search wait behind them (BUG-16).
      await worker();
      // Entries that say the opposite of a current fact, or are archived facts, leave the index.
      const stale = await this.removeStaleOppositeVectors().catch((err) => ({ removed: 0, checked: 0, error: String(err) }));
      if (stale.error) console.warn(`[Memory] Stale opposite entries not checked: ${stale.error}`);
      // Written to disk now, not after the next 10 writes (BUG-14: the next
      // start found no_store_on_disk and rebuilt everything again).
      let stored = '?';
      try {
        if (embedded > 0 || stale.removed > 0) await this.vectorRequest('persist', {});
        stored = String((await this.vectorRequest('stats', {}))?.count ?? '?');
      } catch (err) {
        console.warn(`[Memory] Vector store not saved after the rebuild: ${err instanceof Error ? err.message : err}`);
      }
      console.log(`[Memory] Vector rebuild summary: embedded ${embedded}/${candidates.length} selected facts; the store holds ${stored} vectors (duplicates are kept once).`);
    }, 500).unref?.();
  }

  private ensureInit(): void {
    if (!this.initialized) throw new Error("[Memory] Not initialized. Call init() first.");
  }

  // ─── Opposite facts (owner-approved 2026-12-10) ───────────────────────────
  // A fact said the other way round about the same subject (factPolarity.ts
  // sameSubjectOpposite) replaces the older one. The older one is kept in the
  // superseded archive, in this same file: history is never deleted.

  private archiveSuperseded(old: LongTermFact, by: LongTermFact, reason: string): void {
    const archive = (this.db.data.superseded ??= []);
    if (archive.some((f) => f.id === old.id)) return;
    archive.push({ ...old, supersededAt: Date.now(), supersededBy: by.id, reason });
  }

  /**
   * An opposite pair already in the fact list (stored before 2026-12-06, when
   * a correction did not yet replace the old fact): the newest is kept, each
   * older opposite is archived. As when a fact is saved, an outside fact
   * (research, the web) never replaces one the owner said. Same-polarity
   * duplicates and unrelated facts are not touched. Returns how many moved.
   */
  private resolveStoredContradictions(): number {
    const newestFirst = [...this.db.data.longTerm].sort((a, b) => b.timestamp - a.timestamp);
    const kept: LongTermFact[] = [];
    const moved = new Set<string>();
    for (const f of newestFirst) {
      const newer = kept.find((k) => changesFact(k.fact, f.fact) && mayReplace(k, f));
      if (newer) {
        this.archiveSuperseded(f, newer, `${changesFact(newer.fact, f.fact)} (found at start)`);
        moved.add(f.id);
        console.log(`[Memory] "${newer.fact.slice(0, 80)}" is newer than "${f.fact.slice(0, 80)}"; the older one is archived.`);
      } else {
        kept.push(f);
      }
    }
    if (moved.size) this.db.data.longTerm = this.db.data.longTerm.filter((f) => !moved.has(f.id));
    return moved.size;
  }

  /**
   * Removes from the search index the entries that say the opposite of a
   * current fact, or that are archived facts: they made a search answer with a
   * fact that is no longer true, and blocked the current one (owner's PC,
   * 2026-12-10: a stale "User IS_NOT Vegetarian" refused "User IS_A
   * Vegetarian"). Only the index changes, never a fact. Document chunks
   * ("doc:" ids, rag/index.ts) and every other entry are kept.
   */
  async removeStaleOppositeVectors(): Promise<{ removed: number; checked: number; error?: string }> {
    this.ensureInit();
    let entries: { text: string; fact_id: string | null }[];
    try {
      const res = await this.vectorRequest('entries', {});
      entries = Array.isArray(res?.entries) ? res.entries : [];
    } catch (err) {
      return { removed: 0, checked: 0, error: err instanceof Error ? err.message : String(err) };
    }
    const current = this.db.data.longTerm;
    const currentText = new Set(current.map((f) => f.fact));
    const archivedText = new Set((this.db.data.superseded ?? []).map((f) => f.fact));
    let removed = 0;
    for (const e of entries) {
      if (typeof e?.text !== 'string' || currentText.has(e.text)) continue;
      if (typeof e.fact_id === 'string' && e.fact_id.startsWith('doc:')) continue;
      const stale = archivedText.has(e.text) || current.some((f) => sameSubjectOpposite(f.fact, e.text));
      if (!stale) continue;
      const outcome = await this.deleteVectorReported(e.text);
      if (outcome === 'deleted') removed++;
      console.log(`[Memory] Search index: "${e.text.slice(0, 80)}" removed (${outcome}): it is no longer a current fact.`);
    }
    return { removed, checked: entries.length };
  }

  /** A startup re-sync that had to wait for the vector service. */
  private vectorRebuildPending = false;

  /**
   * Called by the supervisor on every healthy check: closes the circuit
   * breaker, runs a re-sync that was deferred while the service loaded, and
   * does the index removals queued meanwhile.
   */
  public onVectorServiceHealthy(): void {
    this.resetVectorCircuit();
    if (this.initialized && this.pendingVectorDeletes.size > 0) {
      this.flushPendingVectorDeletes().catch((err) => console.warn(`[Memory] Queued index removals failed: ${err}`));
    }
    if (this.vectorRebuildPending && this.initialized) {
      this.vectorRebuildPending = false;
      console.log('[Memory] Vector service is up — running the deferred re-sync.');
      this.rebuildVectorIndexInBackground();
    }
  }

  /** OPT-VEC-2: Immediately reset the vector API circuit breaker.
   *  Called by VectorMemorySupervisor after confirming the server is healthy.
   *  Eliminates the 30s auto-reset lockout when the Python server recovers. */
  public resetVectorCircuit(): void {
    if (this.vectorApiCircuitOpen) {
      this.vectorApiCircuitOpen = false;
      this.vectorApiFails = 0;
      console.log('[Memory] OPT-VEC-2: Vector circuit breaker manually reset by supervisor.');
    }
  }


  private generateId(): string {
    return `${Date.now()}-${Math.random().toString(36).slice(2, 9)}`;
  }

  // ─── Debounced Write ─────────────────────────────────────────────────────

  /**
   * Schedule a debounced write. Multiple rapid calls collapse into one write
   * that fires WRITE_DEBOUNCE_MS after the last call.
   * Returns a promise that resolves when the write actually completes.
   */
  private scheduledWrite(): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      if (this.writeTimer) {
        clearTimeout(this.writeTimer);
      }
      this.writeTimer = setTimeout(async () => {
        this.writeTimer = null;
        try {
          await this.db.write();
          resolve();
        } catch (err) {
          pipelineRegistry.recordFailure("brain_to_memory", String(err));
          reject(err);
        }
      }, this.WRITE_DEBOUNCE_MS);
    });
  }

  // ─── Token Estimation ──────────────────────────────────────────────────
  private estimateTokens(text: string): number {
    return Math.ceil(text.length / 4);
  }

  // ─── Short-Term Memory ──────────────────────────────────────────────────────

  async addMessage(role: MemoryEntry["role"], content: string, tags?: string[]): Promise<void> {
    this.ensureInit();

    const entry: MemoryEntry = {
      id: this.generateId(),
      role,
      // Never stored with a credential in it, whoever said it.
      content: redact(content),
      timestamp: Date.now(),
      tags,
    };

    // FIX-2: Write-through — update the in-memory buffer immediately.
    // getShortTerm() reads from this buffer, so planPhase() always sees
    // the current message even before the 500ms debounce flushes to disk.
    this.shortTermBuffer.push(entry);
    this.db.data.shortTerm = this.shortTermBuffer;

    // REDIS: Cache the recent messages
    const sessionId = this.db.data.sessionId ?? "default";
    cacheRecentMessages(sessionId, this.shortTermBuffer).catch(() => {});
    invalidateContextCache(sessionId).catch(() => {});

    // Token-aware STM trimming & summarization compression
    const MAX_STM_TOKENS = 3000;
    
    let totalTokens = this.db.data.shortTerm.reduce((sum, msg) => sum + this.estimateTokens(msg.content), 0);
    
    if (totalTokens > MAX_STM_TOKENS) {
      // Find the oldest half to compress
      const cutoffIndex = Math.floor(this.db.data.shortTerm.length / 2);
      const toCompress = this.db.data.shortTerm.slice(0, cutoffIndex);
      
      // Keep the rest
      this.db.data.shortTerm = this.db.data.shortTerm.slice(cutoffIndex);
      
      // Basic summarization compression logic (in production, this can call an LLM)
      const textToCompress = toCompress.map(m => `[${m.role}] ${m.content}`).join("\n");
      const compressedSummary = `Summarized older context: ${textToCompress.slice(0, 500)}...`;
      
      this.db.data.sessionSummary = this.db.data.sessionSummary 
        ? this.db.data.sessionSummary + "\n" + compressedSummary
        : compressedSummary;
        
      console.log(`[Memory] Compressed ${toCompress.length} messages into sessionSummary due to token limits.`);
    }

    // FIX: Debounced write — does NOT block the caller for 500ms
    this.scheduledWrite().catch((err) => {
      console.error("[Memory] Debounced write failed:", err);
    });
  }

  getShortTerm(limit?: number): MemoryEntry[] {
    this.ensureInit();
    // FIX-2: Read from write-through buffer, not from db.data.shortTerm directly.
    // This ensures reads are never stale within the 500ms debounce window.
    return limit ? this.shortTermBuffer.slice(-limit) : [...this.shortTermBuffer];
  }

  getConversationHistory(limit = 10): { role: string; content: string; tags?: string[] }[] {
    return this.getShortTerm(limit).map((m) => ({
      role: m.role,
      content: m.content,
      ...(m.tags?.length ? { tags: m.tags } : {}),
    }));
  }

  async clearShortTerm(): Promise<void> {
    this.ensureInit();
    // FIX-2: Clear both the buffer and the db data together.
    this.shortTermBuffer = [];
    this.db.data.shortTerm = [];
    await this.db.write();
    const sessionId = this.db.data.sessionId ?? "default";
    invalidateContextCache(sessionId).catch(() => {});
    console.log("[Memory] Short-term memory cleared.");
  }

  // ─── Long-Term Memory ───────────────────────────────────────────────────────

  /** `confirmed`: the owner was asked about exactly this fact and said yes. */
  async rememberFact(fact: string, source = "conversation", importance = 5, confidence = 0.8, confirmed = false): Promise<void> {
    this.ensureInit();

    // A fact is kept for good: a credential in it is replaced, not stored.
    const cleanFact = redact(fact.trim());
    if (!cleanFact) {
      throw new Error("[Memory] rememberFact requires a non-empty fact.");
    }

    const fastEntry: LongTermFact = {
      id: this.generateId(),
      fact: cleanFact,
      source,
      origin: confirmed ? 'user' : factOrigin({ source }),
      ...(confirmed ? { confirmed: true as const } : {}),
      timestamp: Date.now(),
      importance,
      lastAccessed: Date.now(),
      accessCount: 0,
      confidence,
      version: 1,
    };

    // The same subject said the other way round replaces the older fact ("User IS_NOT vegetarian"
    // → "User IS vegetarian"). Before, the search index found the old one more than 95 % similar
    // and dropped the new one as a duplicate: the change was lost (owner's PC, 2026-12-06).
    // A fact from outside (research, the web) never replaces one the owner said, and nothing but
    // the owner replaces one the owner confirmed.
    const replaced = this.db.data.longTerm.filter((f) => changesFact(cleanFact, f.fact) && mayReplace(fastEntry, f));
    if (replaced.length) {
      const gone = new Set(replaced.map((f) => f.id));
      this.db.data.longTerm = this.db.data.longTerm.filter((f) => !gone.has(f.id));
      for (const old of replaced) {
        // Kept as history in the superseded archive, not deleted (owner, 2026-12-10).
        this.archiveSuperseded(old, fastEntry, changesFact(cleanFact, old.fact)!);
        console.log(`[Memory] "${cleanFact.slice(0, 80)}" replaces the earlier "${old.fact.slice(0, 80)}" (the fact changed; the earlier one is archived).`);
        this.deleteVector(old.fact).catch((err) => console.warn(`[Memory] Replaced fact: vector delete failed: ${err}`));
      }
    }

    this.db.data.longTerm.push(fastEntry);

    if (this.db.data.longTerm.length > memoryConfig.maxLongTermItems) {
      // The least important go, but never what the owner confirmed.
      const sorted = this.db.data.longTerm.sort((a, b) => Number(staysForGood(b)) - Number(staysForGood(a)) || b.importance - a.importance);
      const room = Math.max(memoryConfig.maxLongTermItems, sorted.filter(staysForGood).length);
      const trimmed = sorted.slice(room);
      this.db.data.longTerm = sorted.slice(0, room);
      for (const removed of trimmed) {
        this.deleteVector(removed.fact).catch(err =>
          console.warn(`[Memory] Trim: vector delete failed for "${removed.fact.slice(0, 40)}": ${err}`)
        );
      }
    }

    this.scheduledWrite().catch((err) => {
      console.error("[Memory] Remember fact write failed:", err);
    });
    console.log(`[Memory] Remembered immediately: "${cleanFact}"`);
    this.factsChanged();
    // Filed in the second brain too (Obsidian vault), when one is configured.
    import('./secondBrain.js').then(({ ingestFact }) => ingestFact(cleanFact, source, importance)).catch(() => { /* optional */ });
    invalidateContextCache(this.db.data.sessionId ?? "default").catch(() => {});
    this.dedupAndIndexFactInBackground(fastEntry);
    return;
    /*

    // ── PHASE 2: Semantic Deduplication & Conflict Resolution ──────────────
    try {
      const similar = await this.searchVector(fact, 1);
      if (similar.length > 0 && similar[0].score > 0.85) {
        const existingFact = this.db.data.longTerm.find(f => f.fact === similar[0].text);
        if (existingFact) {
          console.log(`[Memory] Semantic overlap found (score: ${similar[0].score.toFixed(2)}). Checking for conflict/merge.`);
          
          if (similar[0].score > 0.95) {
            // Almost exact match -> Deduplicate (boost existing)
            console.log(`[Memory] Exact duplicate found. Boosting importance.`);
            existingFact.importance = Math.min(10, existingFact.importance + 1.0);
            existingFact.lastAccessed = Date.now();
            existingFact.accessCount += 1;
            existingFact.confidence = Math.min(1.0, (existingFact.confidence || 0.8) + 0.05);
            await this.db.write();
            return; 
          } else {
            // Nuance or contradiction (score between 0.85 and 0.95)
            const oldConfidence = existingFact.confidence || 0.5;
            if (confidence >= oldConfidence) {
               console.log(`[Memory] Overwriting/merging older fact due to higher confidence.`);
               
               const oldText = existingFact.fact;
               existingFact.fact = `${existingFact.fact} (Update: ${fact})`;
               existingFact.confidence = confidence;
               existingFact.version = (existingFact.version || 1) + 1;
               existingFact.lastAccessed = Date.now();
               existingFact.importance = Math.max(existingFact.importance, importance);
               
               // FIX-4 + FIX-5: LowDB is SSOT. No Neo4j fact write.
               // Delete old vector embedding (Python now implements this correctly),
               // then embed the updated text.
               await this.deleteVector(oldText);
               await this.embed(existingFact.fact, existingFact.id).catch(console.error);
               
               await this.db.write(); // Persist SSOT
               return;
            } else {
               console.log(`[Memory] Ignoring new fact; older fact has higher confidence (${oldConfidence} vs ${confidence}).`);
               return;
            }
          }
        }
      }
    } catch (err) {
      console.error("[Memory] Vector search failed during deduplication, proceeding with insert.", err);
    }

    // ── PHASE 1: initialise scoring fields ────────────────────────────────
    const entry: LongTermFact = {
      id: this.generateId(),
      fact,
      source,
      timestamp: Date.now(),
      importance,
      lastAccessed: Date.now(),
      accessCount: 0,
      confidence,
      version: 1,
    };

    // FIX-4: LowDB is the SSOT. Write here first — it is the only store
    // consulted by all runtime read paths (retrieveForPlanning, searchFacts,
    // buildContextSummary, getShortTerm). Neo4j is kept for relationship
    // edges only; fact content is no longer mirrored there.
    this.db.data.longTerm.push(entry);

    // Trim: keep highest-importance items within budget.
    // PROBLEM-5 FIX: delete trimmed facts from VectorPy so their embeddings
    // don't persist as ghost entries that corrupt semantic search rank.
    if (this.db.data.longTerm.length > memoryConfig.maxLongTermItems) {
      const sorted = this.db.data.longTerm
        .sort((a, b) => b.importance - a.importance);
      const trimmed = sorted.slice(memoryConfig.maxLongTermItems); // facts being removed
      this.db.data.longTerm = sorted.slice(0, memoryConfig.maxLongTermItems);

      // Fire-and-forget vector deletions for trimmed facts (non-blocking)
      for (const removed of trimmed) {
        this.deleteVector(removed.fact).catch(err =>
          console.warn(`[Memory] Trim: vector delete failed for "${removed.fact.slice(0, 40)}": ${err}`)
        );
      }
    }

    // Vector index: embed the fact text (derived index, not SSOT)
    try {
      await this.embed(fact, entry.id);
      console.log(`[Memory] Vector index updated: "${fact}"`);
    } catch (err) {
      console.error(`[Memory] Failed to embed fact (lexical fallback will be used): ${err}`);
    }

    // Persist SSOT to disk
    await this.db.write();
    console.log(`[Memory] Remembered: "${fact}"`);

    // REDIS: Invalidate cached search results — new fact may change rankings.
    // Fire-and-forget: cache miss is always safe (falls back to VectorPy).
    this.factsChanged();
    invalidateContextCache(this.db.data.sessionId ?? "default").catch(() => {});
  }

    */
  }
  private dedupAndIndexFactInBackground(entry: LongTermFact): void {
    setTimeout(async () => {
      if (this.vectorApiCircuitOpen) {
        console.log('[Memory] Background vector indexing skipped: circuit breaker open.');
        return;
      }

      try {
        const similar = await this.searchVector(entry.fact, 1);
        const match = similar[0];
        // Only a fact said the same way round is a duplicate: "IS" and "IS_NOT" are very similar
        // to the search index, and merging them kept the old fact and dropped the new one.
        if (match && match.score > 0.95 && match.text !== entry.fact && negative(match.text) === negative(entry.fact)) {
          const existingFact = this.db.data.longTerm.find(f => f.fact === match.text);
          const newFact = this.db.data.longTerm.find(f => f.id === entry.id);
          if (existingFact && newFact) {
            existingFact.importance = Math.min(10, existingFact.importance + 1.0);
            existingFact.lastAccessed = Date.now();
            existingFact.accessCount += 1;
            existingFact.confidence = Math.min(1.0, (existingFact.confidence || 0.8) + 0.05);
            if (newFact.confirmed) { existingFact.confirmed = true; existingFact.origin = 'user'; }
            this.db.data.longTerm = this.db.data.longTerm.filter(f => f.id !== entry.id);
            this.scheduledWrite().catch(err => console.error("[Memory] Background dedup write failed:", err));
            this.factsChanged();
            invalidateContextCache(this.db.data.sessionId ?? "default").catch(() => {});
            console.log('[Memory] Background dedup merged a duplicate fact.');
            return;
          }
        }

        await this.embed(entry.fact, entry.id);
        console.log(`[Memory] Background vector index updated: "${entry.fact.slice(0, 80)}"`);
      } catch (err) {
        console.warn(`[Memory] Background vector dedup/index skipped: ${(err as Error).message}`);
      }
    }, 0).unref?.();
  }

  getLongTermFacts(limit = 20): LongTermFact[] {
    this.ensureInit();
    return this.db.data.longTerm
      .sort((a, b) => b.importance - a.importance)
      .slice(0, limit);
  }

  /**
   * Semantic search returning the matched facts along with their vector similarity score.
   * REDIS: Results are cached by (query + topK) hash — TTL 24h.
   * Cache is invalidated on every fact write/update/delete.
   */
  private queryCache = new Map<string, { expiresAt: number; data: { fact: LongTermFact; score: number }[] }>();
  /** The memory store's file: Redis results are cached per store. */
  private cacheScope = 'default';
  /** The latest cache bump (factsChanged); a search waits for it. */
  private cacheBump: Promise<void> = Promise.resolve();

  /**
   * The stored facts changed (added, merged, trimmed, forgotten): no cached
   * search answer from before may be served. Clears this process's 30 s
   * cache and bumps the Redis generation (awaited by the next search).
   */
  private factsChanged(): void {
    this.queryCache.clear();
    this.cacheBump = invalidateVectorCache(this.cacheScope).catch(() => {});
  }

  async searchFactsWithScores(query: string, topK = 5): Promise<{ fact: LongTermFact; score: number }[]> {
    this.ensureInit();

    // Fast Short-Circuit: If no long-term facts exist in LowDB, return [] in 0ms
    if (!this.db.data.longTerm || this.db.data.longTerm.length === 0) {
      return [];
    }

    const cacheKey = `${query.toLowerCase().trim()}::${topK}`;
    const memCached = this.queryCache.get(cacheKey);
    if (memCached && Date.now() < memCached.expiresAt) {
      return memCached.data.filter(r => this.db.data.longTerm.some(f => f.id === r.fact.id));
    }

    let results: { fact: LongTermFact; score: number }[] = [];

    // A fact remembered a moment ago: its cache bump must land before the
    // cache is read, or the answer cached before it would be served.
    await this.cacheBump;

    // ── REDIS fast path: return cached result if available ────────────────
    const cached = (await getCachedVectorResult<{ fact: LongTermFact; score: number }[]>(query, topK, this.cacheScope))
      ?.filter((r) => r?.fact && recallable(r.fact)) ?? null;
    // Served only if every fact in it still exists here; otherwise it is out
    // of date (or from another store) and the search runs again.
    const cacheCurrent = !!cached && cached.length > 0
      && cached.every((r) => r && r.fact && this.db.data.longTerm.some((f) => f.id === r.fact.id));
    if (cached && cacheCurrent) {
      console.log(`[Memory] Redis cache hit for query: "${query.slice(0, 40)}"`);
      // Still apply reinforcement on cache hits — data is live LowDB refs
      const now = Date.now();
      let mutated = false;
      for (const r of cached) {
        // Re-resolve against live LowDB to ensure we have current object
        const live = this.db.data.longTerm.find(f => f.id === r.fact.id);
        if (live) {
          live.lastAccessed = now;
          live.accessCount = (live.accessCount ?? 0) + 1;
          live.importance = Math.min(10, (live.importance ?? 5) + 0.5);
          r.fact = live; // point to live object
          mutated = true;
        }
      }
      if (mutated) {
        this.scheduledWrite().catch(err => console.error("[Memory] Reinforcement write failed:", err));
      }
      const validResults = cached.filter(r => this.db.data.longTerm.some(f => f.id === r.fact.id));
      this.queryCache.set(cacheKey, { expiresAt: Date.now() + 30_000, data: validResults });
      return validResults;
    }

    // ── Cache miss: run full vector + lexical search ──────────────────────

    // 1. Vector Search, within a time budget: a busy or slow service (a
    // rebuild, a slow CPU) falls back to keywords instead of holding up
    // planning (BUG-16).
    try {
      const vectorResults = await withinBudget(this.searchVector(query, topK), vectorSearchBudgetMs());
      if (vectorResults && vectorResults.length > 0) {
        for (const vr of vectorResults) {
          // Prefer the stable id; fall back to exact text for vectors embedded
          // before ids were sent, so nothing already in the store is dropped.
          const matched =
            (vr.fact_id ? this.db.data.longTerm.find(f => f.id === vr.fact_id) : undefined)
            ?? this.db.data.longTerm.find(f => f.fact === vr.text);
          if (matched && recallable(matched)) {
            results.push({ fact: matched, score: vr.score });
          }
        }
      }
    } catch (err) {
      console.error("[Memory] Vector search failed, falling back to lexical:", err);
    }

    // 2. What fits the question, best first (factRules.ts): the facts found by meaning, and those that
    // have its words. What fits too little is left out, so an empty answer means "not known".
    const byMeaning = new Map(results.map((r) => [r.fact.id, r.score]));
    results = rankFacts(query, this.db.data.longTerm.filter(recallable).map((f) => ({ fact: f, score: byMeaning.get(f.id) ?? 0 })),
      (f) => factOrigin(f) === 'user').slice(0, topK);

    // ── PHASE 1: Reinforcement — boost importance of reused facts ─────────
    const now = Date.now();
    let mutated = false;
    for (const r of results) {
      r.fact.lastAccessed = now;
      r.fact.accessCount = (r.fact.accessCount ?? 0) + 1;
      r.fact.importance = Math.min(10, (r.fact.importance ?? 5) + 0.5);
      mutated = true;
    }
    if (mutated) {
      this.scheduledWrite().catch(err => console.error("[Memory] Reinforcement write failed:", err));
    }

    // ── REDIS: store result for next hit (fire-and-forget) ────────────────
    if (results.length > 0) {
      cacheVectorResult(query, topK, results, this.cacheScope).catch(() => {});
    }

    this.queryCache.set(cacheKey, { expiresAt: Date.now() + 30_000, data: results });
    return results;
  }

  /**
   * Multi-token + vector search with PHASE 1 reinforcement.
   */
  async searchFacts(query: string, topK = 5): Promise<LongTermFact[]> {
    const scoredResults = await this.searchFactsWithScores(query, topK);
    return scoredResults.map(r => r.fact);
  }

  /** What was true before and fits the question: archived facts, the latest first. Only reads. */
  pastFacts(query: string, topK = 3): { id: string; fact: string; from: number; until: number }[] {
    this.ensureInit();
    const past = (this.db.data.superseded ?? []).filter(recallable).map((f) => ({ fact: f, score: 0 }));
    return rankFacts(query, past, (f) => factOrigin(f) === 'user').slice(0, topK)
      .map(({ fact: f }) => ({ id: f.id, fact: f.fact, from: f.timestamp, until: f.supersededAt }))
      .sort((a, b) => b.until - a.until);
  }

  // ─── PHASE 1: Memory-Driven Planning ────────────────────────────────────────

  /**
   * Retrieve the most relevant facts for a given query and format them
   * as a structured string ready for injection into the LLM system prompt.
   *
   * The order is the search's (factRules.ts rankFacts): what fits the question
   * first; importance and use decide only between equals.
   *
   * Called by orchestrator BEFORE building the planning messages array.
   */
  async retrieveForPlanning(query: string, topK = 8): Promise<string> {
    this.ensureInit();

    const startMs = performance.now();
    const facts = await this.searchFacts(query, topK);
    const ms = Math.round(performance.now() - startMs);
    console.log(`[Timing] retrieveForPlanning: ${ms}ms`);

    if (facts.length === 0) return '';

    // Gathered or inferred facts say so (SEC-05): a web page's claim stored by
    // a research agent is not the owner's word, and the plan should know.
    const ORIGIN_LABEL: Record<FactOrigin, string> = { user: 'from you', agent: 'inferred by JARVIS', external: 'from research, unverified' };
    const lines = facts.map((f) => {
      const accessed = f.accessCount ?? 0;
      return `• [imp:${f.importance.toFixed(1)}, used:${accessed}x, ${ORIGIN_LABEL[factOrigin(f)]}] ${f.fact}`;
    });

    return [
      `[MEMORY CONTEXT — ${facts.length} relevant fact(s) retrieved]`,
      ...lines,
    ].join('\n');
  }

  /**
   * PHASE 1: Memory decay — call periodically (the Goal Runtime's hourly
   * housekeeping, and once at startup).
   * Reduces importance of facts that haven't been accessed recently.
   *
   * Decay formula: importance -= decayPerDay for each day a fact goes unseen,
   * counted once: each run decays only the time since the last run (or since
   * the fact was last seen), so running it often does not decay faster.
   * Facts that drop below minImportance (1.0) are removed entirely.
   * What the owner confirmed does not fade (staysForGood): "I love red" was
   * deleted after about 50 days without being used (owner, 2026-12-26).
   */
  async decayMemory(
    decayPerDay = 0.1,
    minImportance = 1.0,
    now = Date.now(),
  ): Promise<{ decayed: number; removed: number }> {
    this.ensureInit();

    const ONE_DAY_MS = 86_400_000;
    let decayed = 0;
    let removed = 0;

    const before = this.db.data.longTerm.length;

    // PROBLEM-5 FIX: capture the facts being removed BEFORE the filter
    // so we can delete their embeddings from VectorPy.
    const removedFacts: LongTermFact[] = [];

    this.db.data.longTerm = this.db.data.longTerm.filter(fact => {
      if (staysForGood(fact)) return true;
      const lastSeen = fact.lastAccessed ?? fact.timestamp;
      const daysSinceSeen = (now - lastSeen) / ONE_DAY_MS;

      if (daysSinceSeen < 1) return true; // Less than a day old — no decay

      // Only the days not yet decayed: seen again since the last run → from then.
      const from = Math.max(lastSeen, fact.decayedThrough ?? lastSeen);
      const decay = decayPerDay * Math.max(0, (now - from) / ONE_DAY_MS);
      fact.importance = Math.max(0, fact.importance - decay);
      fact.decayedThrough = now;
      decayed++;

      if (fact.importance < minImportance) {
        removedFacts.push(fact); // track for vector cleanup
        removed++;
        return false; // Prune from LowDB
      }
      return true;
    });

    if (decayed > 0) {
      this.scheduledWrite().catch(err => console.error("[Memory] Decay write failed:", err));
      console.log(`[Memory] 🌙 Decay applied: ${decayed} facts decayed, ${removed} removed (below ${minImportance} importance).`);

      // Delete removed facts from VectorPy (fire-and-forget, non-blocking)
      for (const fact of removedFacts) {
        this.deleteVector(fact.fact).catch(err =>
          console.warn(`[Memory] Decay: vector delete failed for "${fact.fact.slice(0, 40)}": ${err}`)
        );
      }

      // REDIS: invalidate after decay — stale cached results must not surface
      if (removedFacts.length > 0) {
        this.factsChanged();
        invalidateContextCache(this.db.data.sessionId ?? "default").catch(() => {});
      }
    }

    return { decayed, removed };
  }

  /**
   * Forgets facts by id, or those containing `text` (OPS-03). Removed from the
   * fact store (written before this returns) and from the semantic index; the
   * report says per fact whether the index removal worked, so a fact still in
   * the index is never reported as fully gone.
   */
  async forgetFacts(match: { id?: string; text?: string }, limit = 5): Promise<ForgetReport | { tooMany: number }> {
    this.ensureInit();
    const needle = (match.text ?? '').trim().toLowerCase();
    const found = this.db.data.longTerm.filter((f) => (match.id && f.id === match.id) || (needle.length >= 3 && f.fact.toLowerCase().includes(needle)));
    // What was true before too: it can be recalled (pastFacts), so forgetting must reach it.
    const past = (this.db.data.superseded ?? []).filter((f) => (match.id && f.id === match.id) || (needle.length >= 3 && f.fact.toLowerCase().includes(needle)));
    if (found.length + past.length > limit) return { tooMany: found.length + past.length };
    const ids = new Set([...found, ...past].map((f) => f.id));
    this.db.data.longTerm = this.db.data.longTerm.filter((f) => !ids.has(f.id));
    if (past.length) this.db.data.superseded = this.db.data.superseded!.filter((f) => !ids.has(f.id));
    found.push(...past);
    await this.db.write();
    const vectorIndex: string[] = [];
    for (const f of found) {
      vectorIndex.push(await this.deleteVectorReported(f.fact));
      this.factsChanged();
    }
    invalidateContextCache(this.db.data.sessionId ?? "default").catch(() => {});
    return { removed: found.map((f) => ({ id: f.id, fact: f.fact })), vectorIndex };
  }

  async forgetFact(id: string): Promise<void> {
    this.ensureInit();
    // PROBLEM-5 FIX: capture the fact text before removing it from LowDB
    // so we can also remove its embedding from VectorPy.
    const target = this.db.data.longTerm.find(f => f.id === id);
    this.db.data.longTerm = this.db.data.longTerm.filter(f => f.id !== id);
    this.scheduledWrite().catch(err => console.error("[Memory] forgetFact write failed:", err));
    if (target) {
      this.deleteVector(target.fact).catch(err =>
        console.warn(`[Memory] forgetFact: vector delete failed for "${target.fact.slice(0, 40)}": ${err}`)
      );
      // REDIS: invalidate so forgotten fact can't be served from cache
      this.factsChanged();
      invalidateContextCache(this.db.data.sessionId ?? "default").catch(() => {});
    }
  }

  // ─── Feedback Loop ──────────────────────────────────────────────────────────

  /**
   * Apply feedback from AI responses to adjust importance scores.
   * @param factIds List of LTM fact IDs used in the current context.
   * @param impact Score between -1.0 (bad/incorrect context) to 1.0 (highly useful context).
   */
  async applyFeedback(factIds: string[], impact: number): Promise<void> {
    this.ensureInit();
    let updated = false;

    for (const id of factIds) {
      const fact = this.db.data.longTerm.find(f => f.id === id);
      if (fact) {
        // Bounded Normalization: Soft cap asymptote at 10.0
        const impactScaled = impact * (1 - (fact.importance / 10.0));
        fact.importance = Math.max(0, Math.min(10, fact.importance + impactScaled));
        updated = true;
        // FIX-4: LowDB is SSOT. No Neo4j sync needed here.
      }
    }

    if (updated) {
      this.scheduledWrite().catch(err => console.error("[Memory] Feedback write failed:", err));
      console.log(`[Memory] Feedback applied (impact: ${impact}) to ${factIds.length} facts.`);
    }
  }

  // ─── Context Summary ─────────────────────────────────────────────────────────

  buildContextSummary(): string {
    const facts = this.getLongTermFacts(10)
      .map((f) => `- ${f.fact}`)
      .join("\n");

    const summary = facts.length > 0
      ? `What I remember about you:\n${facts}`
      : "No long-term facts stored yet.";

    pipelineRegistry.recordSuccess("memory_to_context");
    return summary;
  }

  getStats() {
    this.ensureInit();
    return {
      shortTermCount: this.db.data.shortTerm.length,
      longTermCount: this.db.data.longTerm.length,
      sessionId: this.db.data.sessionId,
    };
  }

  /**
   * Force-flush any pending debounced write immediately.
   * Call this on graceful shutdown.
   */
  async flush(): Promise<void> {
    if (this.writeTimer) {
      clearTimeout(this.writeTimer);
      this.writeTimer = null;
    }
    await this.db.write();
  }
}

export const memoryManager = new MemoryManager();
