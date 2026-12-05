/**
 * core/tts/ttsChain.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The Gemini part of JARVIS's voice: for one sentence, the configured primary,
 * then the secondary (config/ttsConfig.ts). When neither gives audio, the
 * caller lets voice/tts.py speak the sentence as today (edge-tts, then the
 * offline PC voice).
 *
 *   - One try per model and sentence, each with its own time limit: nothing
 *     waits for ever and nothing is retried in a loop.
 *   - A model that failed is skipped for JARVIS_TTS_RECOVERY_S (default 5
 *     min), so an outage does not cost a time limit on every sentence and the
 *     order does not flip back and forth. After that the next new sentence
 *     tries it again; if it works, it is the primary again. A sentence that is
 *     already playing is never touched: the choice is made before any audio.
 *   - An account problem (401/403 key, 402 credit) is the same for both models
 *     (one key): Gemini is paused for the run, not retried.
 *   - Counts per model and the number of fallbacks are kept for the Control
 *     Center and the dashboard. No sentence text is kept.
 */

import { ttsConfig, describeTtsConfig, type GeminiTtsTier, type TtsConfig } from '../../config/ttsConfig.js';
import { synthesizeGemini, type TtsFailure, type TtsResult } from './openRouterTts.js';

export interface ChainAttempt { tier: GeminiTtsTier; model: string; ok: boolean; reason?: TtsFailure; latencyMs: number }

export type ChainResult =
  | { ok: true; wav: Buffer; seconds: number; tier: GeminiTtsTier; model: string; fellBack: boolean; attempts: ChainAttempt[] }
  | { ok: false; why: string; attempts: ChainAttempt[] };

type Synth = (text: string, tier: GeminiTtsTier, cfg: TtsConfig, opts: { signal?: AbortSignal; env?: Record<string, string | undefined> }) => Promise<TtsResult>;

interface TierStats { tries: number; ok: number; failed: Partial<Record<TtsFailure, number>>; skipUntil: number; lastReason?: TtsFailure; okMs: number; audioS: number }

/** The name tts.py reports for audio a Gemini model made (short: the dashboard shows "TTS (<name>)" in 18 characters). */
export function geminiEngineName(tier: GeminiTtsTier): string {
  return tier === 'flash' ? 'gemini-flash' : 'gemini-lite';
}

export interface TtsChainStatus {
  config: string;
  enabled: boolean;
  mode: TtsConfig['mode'];
  order: GeminiTtsTier[];
  /** The model the next sentence will try first, if any. */
  next?: GeminiTtsTier;
  /** The model that spoke the last sentence Gemini voiced. */
  lastUsed?: GeminiTtsTier;
  fallbacks: number;
  /** Sentences no Gemini model voiced (left to edge-tts / the offline voice). */
  handedOn: number;
  paused?: string;
  tiers: Record<GeminiTtsTier, { tries: number; ok: number; failed: Partial<Record<TtsFailure, number>>; coolingDownForS: number; lastReason?: TtsFailure; avgMs?: number; audioS: number }>;
}

export class GeminiTtsChain {
  private readonly env: Record<string, string | undefined>;
  private readonly synth: Synth;
  private readonly now: () => number;
  private stats: Record<GeminiTtsTier, TierStats> = {
    'flash-lite': { tries: 0, ok: 0, failed: {}, skipUntil: 0, okMs: 0, audioS: 0 },
    flash: { tries: 0, ok: 0, failed: {}, skipUntil: 0, okMs: 0, audioS: 0 },
  };
  private paused: string | undefined;
  private fallbacks = 0;
  private handedOn = 0;
  private lastUsed: GeminiTtsTier | undefined;

  constructor(opts: { env?: Record<string, string | undefined>; synth?: Synth; now?: () => number } = {}) {
    this.env = opts.env ?? process.env;
    this.synth = opts.synth ?? synthesizeGemini;
    this.now = opts.now ?? Date.now;
  }

  config(): TtsConfig { return ttsConfig(this.env); }

  /** The models this sentence will try, in order, skipping those cooling down. */
  private plan(cfg: TtsConfig): GeminiTtsTier[] {
    const t = this.now();
    return cfg.order.filter((tier) => this.stats[tier].skipUntil <= t);
  }

  /**
   * How many Gemini models the next sentence would try (0: off, paused, or
   * every model cooling down). The caller allows this many time limits.
   */
  willTry(): number {
    const cfg = this.config();
    return cfg.enabled && !this.paused ? this.plan(cfg).length : 0;
  }

  async speak(text: string, opts: { signal?: AbortSignal } = {}): Promise<ChainResult> {
    const cfg = this.config();
    const attempts: ChainAttempt[] = [];
    if (!text.trim()) return { ok: false, why: 'nothing to say', attempts };
    if (!cfg.enabled) return { ok: false, why: cfg.offReason ?? 'off', attempts };
    if (this.paused) { this.handedOn++; return { ok: false, why: `paused: ${this.paused}`, attempts }; }
    const plan = this.plan(cfg);
    if (!plan.length) { this.handedOn++; return { ok: false, why: 'every Gemini model is cooling down after a failure', attempts }; }

    for (const tier of plan) {
      if (opts.signal?.aborted) break;
      const s = this.stats[tier];
      s.tries++;
      const r = await this.synth(text, tier, cfg, { ...(opts.signal ? { signal: opts.signal } : {}), env: this.env });
      attempts.push({ tier, model: r.model, ok: r.ok, ...(r.ok ? {} : { reason: r.reason }), latencyMs: r.latencyMs });
      if (r.ok) {
        s.ok++;
        s.okMs += r.latencyMs;
        s.audioS += r.seconds;
        s.skipUntil = 0;
        delete s.lastReason;
        // A fallback: the configured primary was not the one that spoke.
        const fellBack = tier !== cfg.order[0];
        if (fellBack) this.fallbacks++;
        this.lastUsed = tier;
        return { ok: true, wav: r.wav, seconds: r.seconds, tier, model: r.model, fellBack, attempts };
      }
      if (r.reason === 'aborted') return { ok: false, why: 'cancelled', attempts };
      s.failed[r.reason] = (s.failed[r.reason] ?? 0) + 1;
      s.lastReason = r.reason;
      if (r.scope === 'account') {
        this.paused = `${r.reason} (${r.detail})`;
        console.warn(`[TTS] Gemini paused for this run: ${r.reason} (${r.detail}). edge-tts and the offline voice speak instead.`);
        break;
      }
      s.skipUntil = this.now() + cfg.recoveryMs;
      console.warn(`[TTS] ${tier === 'flash' ? 'Gemini Flash' : 'Gemini Flash-Lite'} failed (${r.reason}: ${r.detail}); skipped for ${Math.round(cfg.recoveryMs / 1000)} s.`);
    }
    this.handedOn++;
    return { ok: false, why: attempts.length ? `no Gemini audio (${attempts.map((a) => `${a.tier}: ${a.reason}`).join(', ')})` : 'cancelled', attempts };
  }

  status(): TtsChainStatus {
    const cfg = this.config();
    const t = this.now();
    const plan = cfg.enabled && !this.paused ? this.plan(cfg) : [];
    const tier = (k: GeminiTtsTier) => {
      const s = this.stats[k];
      return {
        tries: s.tries, ok: s.ok, failed: { ...s.failed }, coolingDownForS: Math.max(0, Math.ceil((s.skipUntil - t) / 1000)),
        ...(s.lastReason ? { lastReason: s.lastReason } : {}),
        ...(s.ok ? { avgMs: Math.round(s.okMs / s.ok) } : {}),
        audioS: Math.round(s.audioS * 10) / 10,
      };
    };
    return {
      config: describeTtsConfig(cfg),
      enabled: cfg.enabled,
      mode: cfg.mode,
      order: cfg.order,
      ...(plan[0] ? { next: plan[0] } : {}),
      ...(this.lastUsed ? { lastUsed: this.lastUsed } : {}),
      fallbacks: this.fallbacks,
      handedOn: this.handedOn,
      ...(this.paused ? { paused: this.paused } : {}),
      tiers: { 'flash-lite': tier('flash-lite'), flash: tier('flash') },
    };
  }
}

/**
 * One line for the health report and the Control Center: whether Gemini
 * speaks, which model is next, what each model voiced, and failures. No text,
 * no key. Cost is on OpenRouter's Activity page (the reply does not carry it).
 */
export function describeTtsStatus(st: TtsChainStatus): string {
  if (!st.enabled) return 'Gemini voice off';
  const name = (t: GeminiTtsTier) => (t === 'flash' ? 'Flash' : 'Flash-Lite');
  if (st.paused) return `Gemini voice paused (${st.paused.slice(0, 80)}); edge-tts speaks`;
  const parts = st.order.map((t) => {
    const x = st.tiers[t];
    const fails = Object.values(x.failed).reduce((a, b) => a + (b ?? 0), 0);
    return `${name(t)} ${x.ok}/${x.tries}${x.avgMs !== undefined ? ` (${x.avgMs} ms avg)` : ''}${fails ? `, last failure ${x.lastReason}` : ''}${x.coolingDownForS ? `, skipped ${x.coolingDownForS} s more` : ''}`;
  });
  const next = st.next ? `next ${name(st.next)}` : 'every model cooling down';
  return `Gemini voice ${st.mode}, ${next}; ${parts.join('; ')}; ${st.fallbacks} fallback${st.fallbacks === 1 ? '' : 's'}, ${st.handedOn} handed to edge-tts`;
}

/** The chain JARVIS uses (settings from the environment). */
export const geminiTtsChain = new GeminiTtsChain();
