/**
 * core/tts/openRouterTts.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * One Gemini TTS request through OpenRouter's speech endpoint
 * (POST {base}/v1/audio/speech; https://openrouter.ai/docs/guides/overview/multimodal/tts,
 * read 2026-12-05). The answer is raw audio bytes; errors are JSON.
 *
 *   - Asks for `wav` (24 kHz mono for Gemini; mp3 is refused for Gemini). A
 *     reply that is raw PCM (Content-Type audio/pcm) is wrapped in a WAV header
 *     as documented (signed 16-bit little-endian, 24 kHz, mono). Anything else
 *     must be a real RIFF/WAVE file with audio in it, or it is `bad_audio`:
 *     headerless PCM is never played as a WAV.
 *   - A WAV whose sizes were left open by a streamed reply is given its real
 *     sizes, so the player reads it to the end.
 *   - The sentence goes in `input` unchanged; the style in `instructions`
 *     (Gemini reads `input` word for word). With ZDR only Zero Data Retention
 *     endpoints are asked. No user, trace or session id is sent.
 *   - Never throws. 401/403 and 402 are account problems (`scope: account`):
 *     the other Gemini model has the same key, so it is not tried. The rest
 *     belong to the model. 429 counts towards a breaker per model
 *     (bridge/providerGuard.ts). The key is never logged or returned.
 */

import { ProviderGuard, type GuardTicket } from '../../bridge/providerGuard.js';
import { recordUsage } from '../../bridge/modelCategories.js';
import { redact } from '../../security/redactor.js';
import type { GeminiTtsTier, TtsConfig } from '../../config/ttsConfig.js';

export type TtsFailure =
  | 'timeout' | 'network' | 'aborted' | 'breaker_open'
  | 'auth' | 'payment' | 'not_found' | 'invalid_request' | 'too_large'
  | 'rate_limit' | 'busy' | 'server' | 'bad_audio';

export type TtsResult =
  | { ok: true; wav: Buffer; seconds: number; latencyMs: number; model: string; generationId?: string }
  | { ok: false; reason: TtsFailure; scope: 'model' | 'account'; detail: string; latencyMs: number; model: string };

const PCM_RATE = 24_000;

/** A WAV header for raw 16-bit little-endian mono PCM. */
export function wavFromPcm(pcm: Buffer, rate = PCM_RATE): Buffer {
  const h = Buffer.alloc(44);
  h.write('RIFF', 0, 'ascii');
  h.writeUInt32LE(36 + pcm.length, 4);
  h.write('WAVE', 8, 'ascii');
  h.write('fmt ', 12, 'ascii');
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);           // PCM
  h.writeUInt16LE(1, 22);           // mono
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);    // byte rate
  h.writeUInt16LE(2, 32);           // block align
  h.writeUInt16LE(16, 34);          // bits per sample
  h.write('data', 36, 'ascii');
  h.writeUInt32LE(pcm.length, 40);
  return Buffer.concat([h, pcm]);
}

/**
 * A playable WAV with its length in seconds, or why it is not one. Sizes left
 * open (0 or 0xFFFFFFFF, as a streamed reply may leave them) are set to the
 * real ones.
 */
export function checkWav(buf: Buffer): { ok: true; wav: Buffer; seconds: number } | { ok: false; why: string } {
  if (buf.length < 44 || buf.toString('ascii', 0, 4) !== 'RIFF' || buf.toString('ascii', 8, 12) !== 'WAVE') {
    return { ok: false, why: `not a WAV file (${buf.length} bytes)` };
  }
  let at = 12;
  let rate = 0;
  let channels = 0;
  let bits = 0;
  while (at + 8 <= buf.length) {
    const id = buf.toString('ascii', at, at + 4);
    const size = buf.readUInt32LE(at + 4);
    if (id === 'fmt ' && at + 24 <= buf.length) {
      channels = buf.readUInt16LE(at + 10);
      rate = buf.readUInt32LE(at + 12);
      bits = buf.readUInt16LE(at + 22);
    }
    if (id === 'data') {
      const available = buf.length - (at + 8);
      const open = size === 0 || size === 0xFFFFFFFF || size > available;
      const dataBytes = open ? available : size;
      if (!rate || !channels || !bits) return { ok: false, why: 'WAV without a usable format chunk' };
      if (dataBytes <= 0) return { ok: false, why: 'WAV with no audio' };
      const out = open ? Buffer.from(buf) : buf;
      if (open) {
        out.writeUInt32LE(dataBytes, at + 4);
        out.writeUInt32LE(at + dataBytes, 4);
      }
      return { ok: true, wav: open ? out.subarray(0, at + 8 + dataBytes) : out, seconds: dataBytes / (rate * channels * (bits / 8)) };
    }
    if (size === 0xFFFFFFFF) break;
    at += 8 + size + (size % 2);
  }
  return { ok: false, why: 'WAV without a data chunk' };
}

function failureFor(status: number): { reason: TtsFailure; scope: 'model' | 'account' } {
  if (status === 401 || status === 403) return { reason: 'auth', scope: 'account' };
  if (status === 402) return { reason: 'payment', scope: 'account' };
  if (status === 404) return { reason: 'not_found', scope: 'model' };
  if (status === 413) return { reason: 'too_large', scope: 'model' };
  if (status === 429) return { reason: 'rate_limit', scope: 'model' };
  if (status === 503 || status === 529) return { reason: 'busy', scope: 'model' };
  if (status >= 500) return { reason: 'server', scope: 'model' };
  return { reason: 'invalid_request', scope: 'model' };
}

const guards = new Map<string, ProviderGuard>();
function guardFor(tier: GeminiTtsTier, env: Record<string, string | undefined>): ProviderGuard {
  const key = `tts_${tier}`;
  let g = guards.get(key);
  if (!g) { g = new ProviderGuard(key, env); guards.set(key, g); }
  return g;
}

/** For tests: forget the breakers. */
export function resetTtsGuards(): void { guards.clear(); }

export async function synthesizeGemini(
  text: string,
  tier: GeminiTtsTier,
  cfg: TtsConfig,
  opts: { signal?: AbortSignal; env?: Record<string, string | undefined> } = {},
): Promise<TtsResult> {
  const model = cfg.models[tier];
  const started = Date.now();
  const scrub = (s: string) => redact(cfg.apiKey ? s.split(cfg.apiKey).join('[key]') : s).replace(/\s+/g, ' ').slice(0, 200);
  const fail = (reason: TtsFailure, scope: 'model' | 'account', detail: string): TtsResult =>
    ({ ok: false, reason, scope, detail: scrub(detail), latencyMs: Date.now() - started, model });
  const record = (r: TtsResult) => {
    if (r.ok || r.reason !== 'aborted') {
      recordUsage({
        category: 'unspecified', provider: 'openrouter-tts', model, latencyMs: r.latencyMs, ok: r.ok,
        fallbackUsed: false, streamed: false, promptTokens: null, completionTokens: null,
        ...(r.ok ? {} : { error: `${r.reason}: ${r.detail}`.slice(0, 200) }),
      });
    }
    return r;
  };

  const guard = guardFor(tier, opts.env ?? process.env);
  let ticket: GuardTicket;
  try { ticket = guard.check(true); } catch (err) {
    return record(fail('breaker_open', 'model', err instanceof Error ? err.message : String(err)));
  }

  const timer = AbortSignal.timeout(cfg.timeoutMs);
  const signal = opts.signal ? AbortSignal.any([opts.signal, timer]) : timer;
  let res: Response;
  let body: Buffer;
  try {
    res = await fetch(`${cfg.baseURL}/v1/audio/speech`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${cfg.apiKey}` },
      body: JSON.stringify({
        model,
        input: text,
        voice: cfg.voice,
        instructions: cfg.style,
        response_format: 'wav',
        ...(cfg.zdr ? { provider: { zdr: true } } : {}),
      }),
      signal,
    });
    body = Buffer.from(await res.arrayBuffer());
  } catch (err) {
    if (opts.signal?.aborted) { guard.noteCancelled(ticket); return record(fail('aborted', 'model', 'cancelled')); }
    if (timer.aborted) { guard.noteFailure(new Error('timed out'), ticket); return record(fail('timeout', 'model', `no audio within ${cfg.timeoutMs} ms`)); }
    guard.noteFailure(err, ticket);
    return record(fail('network', 'model', err instanceof Error ? err.message : String(err)));
  }

  if (!res.ok) {
    let message = '';
    try { message = String((JSON.parse(body.toString('utf8')) as { error?: { message?: unknown } })?.error?.message ?? ''); } catch { /* not JSON */ }
    const f = failureFor(res.status);
    const detail = `HTTP ${res.status}: ${message || body.toString('utf8', 0, 200) || res.statusText}`;
    guard.noteFailure(Object.assign(new Error(detail), { status: res.status }), ticket);
    return record(fail(f.reason, f.scope, detail));
  }

  const type = (res.headers.get('content-type') ?? '').toLowerCase();
  const audio = type.startsWith('audio/pcm') ? wavFromPcm(body) : body;
  const wav = checkWav(audio);
  if (!wav.ok) {
    guard.noteFailure(new Error(wav.why), ticket);
    return record(fail('bad_audio', 'model', `${wav.why}; content-type ${type || 'none'}`));
  }
  guard.noteSuccess(ticket);
  const generationId = res.headers.get('x-generation-id') ?? undefined;
  return record({ ok: true, wav: wav.wav, seconds: wav.seconds, latencyMs: Date.now() - started, model, ...(generationId ? { generationId } : {}) });
}
