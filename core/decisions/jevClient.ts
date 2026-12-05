/**
 * core/decisions/jevClient.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 2 step 1: typed decisions from TypeSafe's Jev 1.13, through
 * OpenRouter's Decisions API (POST /api/alpha/decisions; schema reference
 * https://openrouter.ai/docs/guides/features/decisions-schema.md, read
 * 2026-12-04). Jev is not a chat model: it answers typed questions about a
 * `state`, so this is its own client, not a chat provider in the router.
 *
 * Jev only advises. Every failure comes back as { ok: false, reason } for the
 * caller to fall back from: nothing throws, nothing waits past the time limit,
 * and with Jev off (the default) nothing is sent. Settings: config/jevConfig.ts.
 *
 *   - The request is checked before it is sent: question keys are 1–64 of
 *     A-Za-z0-9_- (the strictest rule in the reference), criteria fit the
 *     type, nothing is nested over 64 levels. Only noul, choice and score are
 *     asked (box is not confirmed for Jev).
 *   - Strings in the state are redacted (security/redactor.ts). No user, trace
 *     or session_id is sent. With JARVIS_JEV_ZDR (default) only Zero Data
 *     Retention endpoints are asked for; a call none can serve fails.
 *   - The answer is checked against its question ("Alpha: the shape may
 *     change"): a noul in 0–1, a choice among the keys sent, a score in
 *     0..N-1, or a refusal. Anything else is invalid, never guessed.
 *   - 401/403 (key), 402 (credit) and 404 (model or ZDR endpoint) pause Jev
 *     for the rest of the run. 429 counts towards its own breaker
 *     (bridge/providerGuard.ts, name "jev"). Nothing is retried.
 *   - The key is never logged or returned; the state is never logged.
 */

import { jevConfig, type JevConfig } from '../../config/jevConfig.js';
import { ProviderGuard, ProviderUnavailableError, type GuardTicket } from '../../bridge/providerGuard.js';
import { recordUsage } from '../../bridge/modelCategories.js';
import { redact } from '../../security/redactor.js';

export type JevQuestion =
  | { type: 'noul'; instructions: string; criteria: { true: string; false: string } }
  | { type: 'choice'; instructions: string; criteria: Record<string, string> }
  | { type: 'score'; instructions: string; criteria: string[] };

export type JevAnswer =
  | { type: 'noul'; noul: number; confidence?: number }
  | { type: 'choice'; choice: string; probabilities?: Record<string, number>; confidence?: number }
  | { type: 'score'; score: number; probabilities?: Record<string, number>; legend?: Record<string, string>; confidence?: number }
  | { type: 'refusal' };

export type JevFailure =
  | 'disabled' | 'no_key' | 'paused' | 'limit' | 'breaker_open'
  | 'invalid_request' | 'auth' | 'payment' | 'not_found' | 'too_large'
  | 'rate_limit' | 'busy' | 'server' | 'timeout' | 'network' | 'aborted' | 'invalid_answer';

export type JevResult =
  | {
    ok: true;
    answers: Record<string, JevAnswer>;
    model: string;
    provider?: string;
    id?: string;
    usage: { inputTokens: number; outputTokens: number; cost?: number };
    latencyMs: number;
  }
  | { ok: false; reason: JevFailure; detail: string; latencyMs?: number };

export interface JevInput {
  /** What the questions are about: text, or a JSON object or array of context. */
  state: string | Record<string, unknown> | unknown[];
  questions: Record<string, JevQuestion>;
}

const KEY_RULE = /^[A-Za-z0-9_-]{1,64}$/;
const MAX_DEPTH = 64;
const HOUR = 3_600_000;
const PAUSING: ReadonlySet<JevFailure> = new Set(['auth', 'payment', 'not_found']);

function depthOf(v: unknown, d = 0): number {
  if (d > MAX_DEPTH) return d;
  if (Array.isArray(v)) return v.reduce<number>((m, x) => Math.max(m, depthOf(x, d + 1)), d);
  if (v && typeof v === 'object') return Object.values(v).reduce<number>((m, x) => Math.max(m, depthOf(x, d + 1)), d);
  return d;
}

function redactDeep(v: unknown): unknown {
  if (typeof v === 'string') return redact(v);
  if (Array.isArray(v)) return v.map(redactDeep);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, redactDeep(x)]));
  return v;
}

const isText = (s: unknown): s is string => typeof s === 'string' && s.trim().length > 0;
const isNum = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n);
const isProbMap = (m: unknown): m is Record<string, number> =>
  !!m && typeof m === 'object' && !Array.isArray(m) && Object.values(m).every((p) => isNum(p) && p >= 0 && p <= 1);

/** Why the request may not be sent, or undefined. */
function requestProblem(input: JevInput): string | undefined {
  const s = input?.state;
  if (!(isText(s) || (s && typeof s === 'object'))) return 'the state is empty';
  const entries = Object.entries(input?.questions ?? {});
  if (!entries.length) return 'no questions';
  for (const [key, q] of entries) {
    if (!KEY_RULE.test(key)) return `question key "${key.slice(0, 70)}" is not 1–64 of A-Za-z0-9_-`;
    if (!isText(q?.instructions)) return `question "${key}" has no instructions`;
    const c = (q as { criteria?: unknown }).criteria;
    if (q.type === 'noul') {
      const cc = c as Record<string, unknown> | undefined;
      if (!cc || typeof cc !== 'object' || Array.isArray(cc) || !isText(cc['true']) || !isText(cc['false']) || Object.keys(cc).length !== 2) {
        return `question "${key}" (noul) needs exactly "true" and "false" criteria`;
      }
    } else if (q.type === 'choice') {
      if (!c || typeof c !== 'object' || Array.isArray(c) || Object.keys(c).length < 2 || !Object.values(c).every(isText)) {
        return `question "${key}" (choice) needs at least two named options`;
      }
    } else if (q.type === 'score') {
      if (!Array.isArray(c) || c.length < 2 || !c.every(isText)) return `question "${key}" (score) needs at least two levels`;
    } else {
      return `question "${key}" has an unsupported type "${String((q as { type?: unknown }).type).slice(0, 20)}"`;
    }
  }
  if (depthOf(s) > MAX_DEPTH || entries.some(([, q]) => depthOf(q) > MAX_DEPTH)) return `nested over ${MAX_DEPTH} levels`;
  return undefined;
}

/** The answer to one question, checked against it; undefined when it does not fit. */
function checkAnswer(q: JevQuestion, a: unknown): JevAnswer | undefined {
  const x = a as Record<string, unknown> | null;
  if (!x || typeof x !== 'object') return undefined;
  if (x['type'] === 'refusal') return { type: 'refusal' };
  if (x['type'] !== q.type) return undefined;
  const conf = x['confidence'] === undefined ? {} : isNum(x['confidence']) ? { confidence: x['confidence'] } : null;
  if (!conf) return undefined;
  if (q.type === 'noul') {
    const p = x['noul'];
    return isNum(p) && p >= 0 && p <= 1 ? { type: 'noul', noul: p, ...conf } : undefined;
  }
  if (q.type === 'choice') {
    const choice = x['choice'];
    const probs = x['probabilities'];
    if (typeof choice !== 'string' || !Object.prototype.hasOwnProperty.call(q.criteria, choice)) return undefined;
    if (probs !== undefined && !isProbMap(probs)) return undefined;
    return { type: 'choice', choice, ...(probs ? { probabilities: probs as Record<string, number> } : {}), ...conf };
  }
  const score = x['score'];
  const probs = x['probabilities'];
  const legend = x['legend'];
  if (!isNum(score) || score < 0 || score > q.criteria.length - 1) return undefined;
  if (probs !== undefined && !isProbMap(probs)) return undefined;
  if (legend !== undefined && (!legend || typeof legend !== 'object' || Array.isArray(legend) || !Object.values(legend).every((v) => typeof v === 'string'))) return undefined;
  return { type: 'score', score, ...(probs ? { probabilities: probs as Record<string, number> } : {}), ...(legend ? { legend: legend as Record<string, string> } : {}), ...conf };
}

function failureForStatus(status: number): JevFailure {
  if (status === 401 || status === 403) return 'auth';
  if (status === 402) return 'payment';
  if (status === 404) return 'not_found';
  if (status === 413) return 'too_large';
  if (status === 429) return 'rate_limit';
  if (status === 503 || status === 529) return 'busy';
  if (status >= 500) return 'server';
  return 'invalid_request';
}

export interface JevClientOptions {
  env?: Record<string, string | undefined>;
  now?: () => number;
}

export class JevClient {
  private readonly env: Record<string, string | undefined>;
  private readonly now: () => number;
  private readonly guard: ProviderGuard;
  private paused: { reason: JevFailure; detail: string } | null = null;
  private calls: number[] = [];

  constructor(opts: JevClientOptions = {}) {
    this.env = opts.env ?? process.env;
    this.now = opts.now ?? Date.now;
    this.guard = new ProviderGuard('jev', this.env, this.now);
  }

  config(): JevConfig { return jevConfig(this.env); }

  /** For the dashboard and the probe: never the key itself. */
  status(): { enabled: boolean; keySet: boolean; model: string; zdr: boolean; paused?: string } {
    const c = this.config();
    return { enabled: c.enabled, keySet: !!c.apiKey, model: c.model, zdr: c.zdr, ...(this.paused ? { paused: `${this.paused.reason}: ${this.paused.detail}` } : {}) };
  }

  async decide(input: JevInput, opts: { signal?: AbortSignal; timeoutMs?: number } = {}): Promise<JevResult> {
    const c = this.config();
    if (!c.enabled) return { ok: false, reason: 'disabled', detail: 'JARVIS_JEV_ENABLED is not "true"' };
    if (!c.apiKey) return { ok: false, reason: 'no_key', detail: 'JARVIS_JEV_API_KEY is empty' };
    if (this.paused) return { ok: false, reason: 'paused', detail: `paused for this run after ${this.paused.reason}: ${this.paused.detail}` };
    const problem = requestProblem(input);
    if (problem) return { ok: false, reason: 'invalid_request', detail: problem };

    const t = this.now();
    this.calls = this.calls.filter((at) => t - at < HOUR);
    if (this.calls.length >= c.maxCallsPerHour) return { ok: false, reason: 'limit', detail: `${c.maxCallsPerHour} calls an hour reached (JARVIS_JEV_MAX_CALLS_PER_HOUR)` };

    let ticket: GuardTicket;
    try { ticket = this.guard.check(true); } catch (err) {
      return { ok: false, reason: 'breaker_open', detail: err instanceof ProviderUnavailableError ? err.message : String(err) };
    }
    this.calls.push(t);

    const body = {
      model: c.model,
      state: redactDeep(input.state),
      questions: input.questions,
      ...(c.zdr ? { provider: { zdr: true } } : {}),
    };
    const timeoutMs = opts.timeoutMs ?? c.timeoutMs;
    const timer = AbortSignal.timeout(timeoutMs);
    const signal = opts.signal ? AbortSignal.any([opts.signal, timer]) : timer;
    const started = this.now();
    const scrub = (s: string) => redact(s.split(c.apiKey).join('[key]')).replace(/\s+/g, ' ').slice(0, 200);
    const finish = (r: JevResult, tokens?: { input: number; output: number }): JevResult => {
      const latencyMs = this.now() - started;
      if (r.ok || (r.reason !== 'aborted')) {
        recordUsage({
          category: 'unspecified', provider: 'openrouter-decisions', model: c.model, latencyMs, ok: r.ok,
          fallbackUsed: false, streamed: false, promptTokens: tokens?.input ?? null, completionTokens: tokens?.output ?? null,
          ...(r.ok ? { servedModel: r.model } : { error: `${r.reason}: ${r.detail}`.slice(0, 200) }),
        });
      }
      const qs = Object.keys(input.questions).length;
      if (r.ok) {
        console.log(`[Jev] ${qs} question(s) answered in ${latencyMs} ms by ${r.provider ?? 'an unnamed provider'} (${r.model}); ${r.usage.inputTokens} input tokens${r.usage.cost !== undefined ? `, cost ${r.usage.cost}` : ''}.`);
      } else if (r.reason !== 'aborted') {
        console.warn(`[Jev] ${qs} question(s) not answered after ${latencyMs} ms: ${r.reason} (${r.detail}).`);
      }
      return { ...r, latencyMs } as JevResult;
    };

    let res: Response;
    try {
      res = await fetch(`${c.baseURL}/alpha/decisions`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${c.apiKey}` },
        body: JSON.stringify(body),
        signal,
      });
    } catch (err) {
      if (opts.signal?.aborted) { this.guard.noteCancelled(ticket); return finish({ ok: false, reason: 'aborted', detail: 'cancelled by the caller' }); }
      if (timer.aborted) { this.guard.noteFailure(new Error('timed out'), ticket); return finish({ ok: false, reason: 'timeout', detail: `no answer within ${timeoutMs} ms` }); }
      this.guard.noteFailure(err, ticket);
      return finish({ ok: false, reason: 'network', detail: scrub(err instanceof Error ? err.message : String(err)) });
    }

    let json: any = null;
    let text = '';
    try { text = await res.text(); json = text ? JSON.parse(text) : null; } catch (err) {
      if (opts.signal?.aborted) { this.guard.noteCancelled(ticket); return finish({ ok: false, reason: 'aborted', detail: 'cancelled by the caller' }); }
      if (timer.aborted) { this.guard.noteFailure(new Error('timed out'), ticket); return finish({ ok: false, reason: 'timeout', detail: `no answer within ${timeoutMs} ms` }); }
      if (res.ok) { this.guard.noteFailure(err, ticket); return finish({ ok: false, reason: 'invalid_answer', detail: 'the answer is not JSON' }); }
    }

    if (!res.ok) {
      const reason = failureForStatus(res.status);
      const message = typeof json?.error?.message === 'string' ? json.error.message : text || res.statusText;
      const detail = scrub(`HTTP ${res.status}: ${message}`);
      this.guard.noteFailure(Object.assign(new Error(detail), { status: res.status }), ticket);
      if (PAUSING.has(reason)) {
        this.paused = { reason, detail };
        console.warn(`[Jev] Paused for the rest of this run: ${reason} (${detail}). JARVIS works without Jev.`);
      }
      return finish({ ok: false, reason, detail });
    }

    const answers: Record<string, JevAnswer> = {};
    const raw = json?.answers;
    const usage = json?.usage;
    let bad = '';
    if (!raw || typeof raw !== 'object' || Array.isArray(raw)) bad = 'no answers';
    else if (!usage || !isNum(usage.input_tokens) || !isNum(usage.output_tokens)) bad = 'no usage token counts';
    else if (usage.cost !== undefined && !isNum(usage.cost)) bad = 'usage.cost is not a number';
    else if (typeof json.model !== 'string' || !json.model) bad = 'no model';
    else {
      for (const [key, q] of Object.entries(input.questions)) {
        const a = checkAnswer(q, raw[key]);
        if (!a) { bad = `the answer to "${key}" does not fit its question`; break; }
        answers[key] = a;
      }
    }
    if (bad) {
      this.guard.noteFailure(new Error(`invalid answer: ${bad}`), ticket);
      return finish({ ok: false, reason: 'invalid_answer', detail: bad });
    }
    this.guard.noteSuccess(ticket);
    return finish({
      ok: true, answers, model: json.model,
      ...(typeof json.provider === 'string' ? { provider: json.provider } : {}),
      ...(typeof json.id === 'string' ? { id: json.id } : {}),
      usage: { inputTokens: usage.input_tokens, outputTokens: usage.output_tokens, ...(usage.cost !== undefined ? { cost: usage.cost } : {}) },
      latencyMs: 0,
    }, { input: usage.input_tokens, output: usage.output_tokens });
  }
}

/** The client JARVIS uses (settings from the environment). */
export const jevClient = new JevClient();
