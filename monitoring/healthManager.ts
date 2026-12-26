/**
 * monitoring/healthManager.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PHASE 2 — Runtime Health Manager
 *
 * Centralized probe system that polls each JARVIS subsystem and maintains
 * a live health snapshot. Designed to be polled by runtimeDashboard.ts.
 *
 * Probes:
 *   - Redis (memory/redisCache.ts probeRedis, shared with self-healing)
 *   - Vector Memory (the supervisor's state; HTTP GET /stats on port 8000 once ready)
 *   - LLM (bridge/llmStatus.ts: the last request or probe to the configured
 *     provider; a background model-list check when nothing recent is known)
 *   - Tool Registry (count check)
 *   - STT / TTS / WakeWord (process existence via pipelineRegistry)
 *   - Memory (process.memoryUsage)
 *   - CPU (simple load estimate via hrtime delta)
 */

import * as os from 'os';
import * as fs from 'fs';
import * as path from 'path';
import { dataRoot } from '../core/workspaceRoot.js';
import { vectorHeaders } from '../memory/vectorAuth.js';
import { healthLedger, knowConnectedRoles, LEDGER_PIPELINES, type LedgerPipeline } from './healthLedger.js';

// ─── Types ────────────────────────────────────────────────────────────────────

/** `loading`: starting up and expected to come online (e.g. a model loading); not a failure. */
export type ServiceStatus = 'online' | 'offline' | 'degraded' | 'loading' | 'unknown';

export interface ServiceHealth {
  name: string;
  status: ServiceStatus;
  latencyMs?: number;
  detail?: string;
  /** Redis only: not connected, so the in-memory cache is in use (phase A5b). */
  fallback?: boolean;
  checkedAt: number;
}

/** Redis's own check, so tests can stand in for it (phase A5b). Nothing else changes it. */
export const redisProbeDeps = {
  load: () => import('../memory/redisCache.js'),
};

export interface SystemMetrics {
  heapUsedMB: number;
  heapTotalMB: number;
  rssMB: number;
  externalMB: number;
  cpuUserMs: number;
  cpuSystemMs: number;
  uptimeSeconds: number;
  loadAvg1m: number;
  freeRamMB: number;
  totalRamMB: number;
}

export interface HealthSnapshot {
  timestamp: number;
  services: Record<string, ServiceHealth>;
  metrics: SystemMetrics;
  activeAgents: string[];
  overallStatus: ServiceStatus;
}

/** How old the last LLM result may be before the dashboard starts a fresh check. */
const LLM_RECHECK_MS = 3 * 60_000;
/** How long the first probe waits for the first LLM check (the check itself gives up at 5 s). */
const LLM_FIRST_CHECK_WAIT_MS = 6_000;

// ─── HealthManager ────────────────────────────────────────────────────────────

class HealthManager {
  private snapshot: HealthSnapshot = this.emptySnapshot();
  private activeAgents: Set<string> = new Set();
  private startTime = Date.now();

  // ── Agent tracking ─────────────────────────────────────────────────────────

  registerAgent(name: string): void {
    this.activeAgents.add(name);
  }

  unregisterAgent(name: string): void {
    this.activeAgents.delete(name);
  }

  // ── Probe: Redis ───────────────────────────────────────────────────────────

  private async probeRedis(): Promise<ServiceHealth> {
    const start = Date.now();
    try {
      // The same check self-healing uses (ARCH-02), with a time limit: this
      // waited for ever on a Redis that stopped answering, and read back an
      // earlier probe's value as "round-trip OK" when writes were refused.
      const { initRedis, probeRedis } = await redisProbeDeps.load();
      initRedis();
      const p = await probeRedis();
      return {
        name: 'redis',
        status: p.state === 'failed' ? 'degraded' : 'online',
        ...(p.state === 'fallback' ? { fallback: true } : { latencyMs: p.latencyMs }),
        detail: p.state === 'failed' ? `cache not working: ${p.detail}` : p.detail,
        checkedAt: Date.now(),
      };
    } catch (err) {
      // The check itself failed: that is not a working cache (phase A5b).
      return {
        name: 'redis',
        status: 'degraded',
        latencyMs: Date.now() - start,
        detail: `the cache check failed: ${err instanceof Error ? err.message : String(err)}`,
        checkedAt: Date.now(),
      };
    }
  }

  // ── Probe: Vector Memory (FastAPI) ─────────────────────────────────────────

  private async probeVectorMemory(): Promise<ServiceHealth> {
    const start = Date.now();
    try {
      const { memoryManager } = await import('../memory/memoryManager.js');
      const { vectorMemorySupervisor } = await import('../memory/vectorMemorySupervisor.js');

      // If supervisor confirms vector service is healthy, ensure circuit breaker is cleared
      if (vectorMemorySupervisor.isHealthy() && memoryManager.isVectorCircuitOpen) {
        memoryManager.resetVectorCircuit();
      }

      // While the embedding model loads the server answers /stats with "0
      // vectors", which used to show as online before search worked.
      if (vectorMemorySupervisor.state() === 'loading') {
        return {
          name: 'vector_memory',
          status: 'loading',
          detail: `embedding model loading (${vectorMemorySupervisor.loadingSeconds()} s); lexical search meanwhile`,
          checkedAt: Date.now(),
        };
      }

      if (vectorMemorySupervisor.state() === 'failed') {
        return {
          name: 'vector_memory',
          status: 'degraded',
          detail: `embedding model failed to load (${vectorMemorySupervisor.getModelError()}); lexical search fallback`,
          checkedAt: Date.now(),
        };
      }

      if (memoryManager.isVectorCircuitOpen && !vectorMemorySupervisor.isHealthy()) {
        return {
          name: 'vector_memory',
          status: 'degraded',
          detail: 'circuit breaker active (lexical fallback)',
          checkedAt: Date.now(),
        };
      }

      const controller = new AbortController();
      // Probe timeout of 2000ms prevents false timeouts on Windows/CPU-constrained environments
      const t = setTimeout(() => controller.abort(), 2000);
      const res = await fetch('http://127.0.0.1:8000/stats', {
        headers: vectorHeaders(),
        signal: controller.signal,
      });
      clearTimeout(t);
      const latencyMs = Date.now() - start;

      if (res.ok) {
        const data = await res.json() as any;
        const vectorCount = data.count ?? data.total_vectors ?? '?';
        return {
          name: 'vector_memory',
          status: 'online',
          latencyMs,
          detail: `${vectorCount} vectors stored`,
          checkedAt: Date.now(),
        };
      }

      if (res.status === 503) {
        return { name: 'vector_memory', status: 'degraded', latencyMs, detail: 'model loading...', checkedAt: Date.now() };
      }

      return { name: 'vector_memory', status: 'degraded', latencyMs, detail: `HTTP ${res.status}`, checkedAt: Date.now() };
    } catch (err) {
      const latencyMs = Date.now() - start;
      // fetch() says only "fetch failed"; the reason is in its cause.
      const isRefused = (err as { cause?: { code?: string } }).cause?.code === 'ECONNREFUSED';

      // Check if supervisor confirmed startup ready despite probe fetch error
      try {
        const { vectorMemorySupervisor } = await import('../memory/vectorMemorySupervisor.js');
        if (vectorMemorySupervisor.isHealthy()) {
          return {
            name: 'vector_memory',
            status: 'online',
            latencyMs,
            detail: 'service active',
            checkedAt: Date.now(),
          };
        }
      } catch { /* unreachable or refused: reported as offline below */ }

      return {
        name: 'vector_memory',
        status: 'degraded',
        latencyMs,
        detail: isRefused ? 'offline (lexical fallback active)' : 'probe timed out',
        checkedAt: Date.now(),
      };
    }
  }

  // ── Probe: LLM ─────────────────────────────────────────────────────────────

  /** The LLM check in flight, if any. */
  private llmCheck: Promise<void> | null = null;

  /**
   * The configured provider's real state: the last request or probe that
   * worked or failed (bridge/llmStatus.ts). It used to say "online" whenever a
   * key was set, so a rejected key or an exhausted quota still showed online.
   * When nothing is known from the last LLM_RECHECK_MS, a model-list check
   * (no generation quota) starts in the background; this probe never waits
   * for the network.
   */
  private async probeLLM(): Promise<ServiceHealth> {
    try {
      const { llmStatus } = await import('../bridge/llmStatus.js');
      const neverChecked = llmStatus.isStale(Number.POSITIVE_INFINITY);
      if (llmStatus.snapshot().hasKey && llmStatus.isStale(LLM_RECHECK_MS) && !this.llmCheck) {
        this.llmCheck = import('../bridge/groqProvider.js')
          .then(({ groqProvider }) => groqProvider.ping(AbortSignal.timeout(5_000)))
          .then(() => undefined, () => undefined) // the result is recorded in llmStatus
          .finally(() => { this.llmCheck = null; });
      }
      // Never checked yet: wait for that first check (at most LLM_FIRST_CHECK_WAIT_MS)
      // instead of reporting "unknown". The first probe after start always said
      // "unknown", so the system read as offline until a later poll. Later
      // re-checks stay in the background, as before.
      if (neverChecked && this.llmCheck) {
        let timer: ReturnType<typeof setTimeout> | undefined;
        await Promise.race([this.llmCheck, new Promise<void>((r) => { timer = setTimeout(r, LLM_FIRST_CHECK_WAIT_MS); })]);
        if (timer) clearTimeout(timer);
      }
      const h = llmStatus.health();
      // The model list answering (a ping) does not prove chat works: when the
      // last chat request failed, the language model is not "online".
      const chat = healthLedger.status(LEDGER_PIPELINES.llm);
      if (h.status === 'online' && (chat.state === 'degraded' || chat.state === 'failing')) {
        return { name: 'llm', status: 'degraded', detail: `${h.detail}; but ${chat.detail}`, checkedAt: Date.now() };
      }
      return { name: 'llm', status: h.status, detail: h.detail, checkedAt: Date.now() };
    } catch {
      return { name: 'llm', status: 'unknown', detail: 'config unavailable', checkedAt: Date.now() };
    }
  }

  // ── Probe: Tool Registry ───────────────────────────────────────────────────

  private async probeToolRegistry(): Promise<ServiceHealth> {
    try {
      const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
      try { await import('../core/terminalTools.js'); } catch { /* the count below then shows the tools are missing */ }
      const count = toolRegistryV2.names().length;
      // No tools yet: still starting, not "online" with nothing to run.
      return {
        name: 'tool_registry',
        status: count > 0 ? 'online' : 'loading',
        detail: count > 0 ? `${count} tools registered` : 'no tools registered yet',
        checkedAt: Date.now(),
      };
    } catch (err) {
      return { name: 'tool_registry', status: 'degraded', detail: (err as Error).message, checkedAt: Date.now() };
    }
  }

  // ── Probe: Pipeline (STT / TTS / WakeWord) ─────────────────────────────────

  private async probePipelines(): Promise<ServiceHealth[]> {
    try {
      const { nodeBridge, isSpeechFailure } = await import('../bridge/nodeBridge.js');
      const readyRoles = nodeBridge.getReadyClients();
      knowConnectedRoles(() => nodeBridge.getReadyClients());
      // The Gemini voice (Step B): mode, next model, counts, failures. No key, no text.
      const { geminiTtsChain, describeTtsStatus } = await import('../core/tts/ttsChain.js');
      const geminiStatus = geminiTtsChain.status();
      const geminiNote = geminiStatus.enabled ? `; ${describeTtsStatus(geminiStatus)}` : '';
      
      const results: ServiceHealth[] = [];
      const expectedServices = ['stt', 'tts', 'wakeword'];
      
      for (const svc of expectedServices) {
        const isReady = readyRoles.includes(svc);
        const displayName = svc === 'wakeword' ? 'wake_word' : svc;
        // Self-healing Phase 1: connected (transport) is not the same as
        // working (effect). The ledger holds what each service last produced:
        // a played reply, a transcript, a detection.
        const pipeline: LedgerPipeline = svc === 'tts' ? LEDGER_PIPELINES.tts : svc === 'stt' ? LEDGER_PIPELINES.stt : LEDGER_PIPELINES.wake;
        const effect = healthLedger.status(pipeline, readyRoles);
        const heard = svc === 'tts' ? nodeBridge.lastSpeechOutcome : null;
        if (isReady && (effect.state === 'degraded' || effect.state === 'failing')) {
          const what = svc === 'tts' && heard && isSpeechFailure(heard.outcome)
            ? `the last reply was not played: ${heard.outcome.replace(/_/g, ' ')}${heard.detail ? ` (${heard.detail.slice(0, 80)})` : ''}`
            : effect.detail;
          results.push({ name: displayName, status: 'degraded', detail: `connected, but ${what}${svc === 'tts' ? geminiNote : ''}`, checkedAt: Date.now() });
        } else if (isReady && (effect.state === 'unknown' || effect.state === 'stale')) {
          // Connected, but nothing proves it works yet (or not recently).
          results.push({ name: displayName, status: 'unknown', detail: `connected; ${effect.state === 'unknown' ? 'not verified yet' : effect.detail}`, checkedAt: Date.now() });
        } else if (isReady) {
          // Stopped by the user (cancelled) or queued while disconnected is not a fault.
          const last = heard ? `; last reply: ${heard.outcome.replace(/_/g, ' ')}${heard.engine ? ` (${heard.engine})` : ''}` : '';
          results.push({
            name: displayName,
            status: 'online',
            detail: `connected via bridge; ${effect.detail}${last}${svc === 'tts' ? geminiNote : ''}`,
            checkedAt: Date.now()
          });
        } else {
          results.push({
            name: displayName,
            status: 'offline',
            detail: 'not connected',
            checkedAt: Date.now()
          });
        }
      }
      return results;
    } catch {
      return ['stt', 'tts', 'wake_word'].map(name => ({
        name, status: 'unknown' as ServiceStatus, detail: 'NodeBridge unavailable', checkedAt: Date.now(),
      }));
    }
  }

  // ── System Metrics ─────────────────────────────────────────────────────────

  private collectMetrics(): SystemMetrics {
    const mem = process.memoryUsage();
    const cpu = process.cpuUsage();
    const load = os.loadavg();
    const totalRam = os.totalmem();
    const freeRam = os.freemem();
    return {
      heapUsedMB: Math.round(mem.heapUsed / 1024 / 1024),
      heapTotalMB: Math.round(mem.heapTotal / 1024 / 1024),
      rssMB: Math.round(mem.rss / 1024 / 1024),
      externalMB: Math.round(mem.external / 1024 / 1024),
      cpuUserMs: Math.round(cpu.user / 1000),
      cpuSystemMs: Math.round(cpu.system / 1000),
      uptimeSeconds: Math.round((Date.now() - this.startTime) / 1000),
      loadAvg1m: Math.round(load[0] * 100) / 100,
      freeRamMB: Math.round(freeRam / 1024 / 1024),
      totalRamMB: Math.round(totalRam / 1024 / 1024),
    };
  }

  // ── Full Health Snapshot ───────────────────────────────────────────────────

  async probe(): Promise<HealthSnapshot> {
    const [redis, vector, llm, toolReg, pipelines] = await Promise.all([
      this.probeRedis(),
      this.probeVectorMemory(),
      this.probeLLM(),
      this.probeToolRegistry(),
      this.probePipelines(),
    ]);

    const services: Record<string, ServiceHealth> = {
      redis,
      vector_memory: vector,
      llm,
      tool_registry: toolReg,
    };

    for (const p of pipelines) {
      services[p.name] = p;
    }

    const metrics = this.collectMetrics();
    
    // Core critical services that determine overall system online status
    const coreServices = [services.llm, services.tool_registry];
    const isCoreOnline = coreServices.every(s => s && s.status === 'online');

    // Memory components (redis + vector_memory) - online or active fallback
    const memoryServices = [services.redis, services.vector_memory];
    const isCoreMemoryFunctional = memoryServices.every(s => s && (s.status === 'online' || s.status === 'degraded' || s.status === 'loading'));

    // Offline only when a core service cannot work (LLM: no key, key refused,
    // model missing; or not known). A busy, slow or failed-over LLM is
    // "degraded": on the owner's PC a Gemini 503 showed "System: OFFLINE"
    // while every service was up (2026-11-30).
    const isCoreDown = coreServices.some(s => !s || s.status === 'offline' || s.status === 'unknown');

    let overallStatus: ServiceStatus = 'degraded';
    if (isCoreOnline && isCoreMemoryFunctional) {
      // Core system intelligence & memory are fully operational.
      // Disconnected optional voice modules ('offline') do not degrade overall system status.
      overallStatus = 'online';
    } else if (isCoreDown) {
      overallStatus = 'offline';
    } else {
      overallStatus = 'degraded';
    }

    this.snapshot = {
      timestamp: Date.now(),
      services,
      metrics,
      activeAgents: [...this.activeAgents],
      overallStatus,
    };

    return this.snapshot;
  }

  /** Returns the last computed snapshot without reprobing. */
  getSnapshot(): HealthSnapshot {
    return this.snapshot;
  }

  // ── JSON Lines log output ──────────────────────────────────────────────────

  async writeLog(logPath = path.join(dataRoot(process.cwd()), 'logs', 'jarvis-health.jsonl')): Promise<void> {
    try {
      const dir = path.dirname(logPath);
      if (!fs.existsSync(dir)) fs.mkdirSync(dir, { recursive: true });
      const line = JSON.stringify(this.snapshot) + '\n';
      fs.appendFileSync(logPath, line, 'utf8');
    } catch { /* non-fatal */ }
  }

  private emptySnapshot(): HealthSnapshot {
    return {
      timestamp: Date.now(),
      services: {},
      metrics: {
        heapUsedMB: 0, heapTotalMB: 0, rssMB: 0, externalMB: 0,
        cpuUserMs: 0, cpuSystemMs: 0, uptimeSeconds: 0,
        loadAvg1m: 0, freeRamMB: 0, totalRamMB: 0,
      },
      activeAgents: [],
      overallStatus: 'unknown',
    };
  }
}

export const healthManager = new HealthManager();
