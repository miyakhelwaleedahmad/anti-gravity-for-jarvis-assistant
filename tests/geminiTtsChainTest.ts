/**
 * tests/geminiTtsChainTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Gemini TTS through OpenRouter, Step A (owner-approved 2026-12-05): the
 * settings (config/ttsConfig.ts), one request (core/tts/openRouterTts.ts) and
 * the failover chain (core/tts/ttsChain.ts). Step B (voice/tts.py playing the
 * audio, nodeBridge.ts) is not part of this test.
 *
 *   1. Settings: off by default; the key from OPENROUTER_API_KEY, else
 *      JARVIS_JEV_API_KEY; economy and quality order; a model turned off;
 *      failover off; an unknown voice; the description has no key.
 *   2. The request: endpoint, auth, body (the sentence unchanged, voice,
 *      instructions, wav, ZDR); a real WAV, raw PCM wrapped, a WAV with open
 *      sizes repaired, headerless bytes and an empty WAV refused; every error
 *      status mapped; the key never in a detail; a time limit; a cancel; the
 *      429 breaker.
 *   3. The chain (the owner's acceptance list): the primary speaks; the
 *      primary fails and the secondary speaks; both fail and the sentence is
 *      handed on (edge-tts / offline); quality mode; a model turned off;
 *      recovery after the interval; an account error pauses Gemini without
 *      retrying the other model; failover off; no attempt when off; a cancel;
 *      the status.
 *
 * No paid calls: a stand-in OpenRouter server and stand-in model answers.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as os from 'os';
import * as path from 'path';

const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-gemini-tts-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
process.chdir(work);

const { ttsConfig, describeTtsConfig } = await import('../config/ttsConfig.js');
const { synthesizeGemini, wavFromPcm, checkWav, resetTtsGuards } = await import('../core/tts/openRouterTts.js');
const { GeminiTtsChain, describeTtsStatus, geminiEngineName } = await import('../core/tts/ttsChain.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const KEY = 'sk-or-v1-standin0123456789abcdef0123456789';
const pcm = (seconds: number) => Buffer.alloc(Math.round(24_000 * 2 * seconds), 1);

console.log('\n=== Gemini TTS through OpenRouter (Step A) ===\n');

console.log('--- 1. Settings ---');
{
  const d = ttsConfig({});
  ok('1. off by default', !d.enabled && /JARVIS_TTS_GEMINI/.test(d.offReason ?? ''), d.offReason);
  const noKey = ttsConfig({ JARVIS_TTS_GEMINI: 'on' });
  ok('1. on without a key: off, and it says why', !noKey.enabled && /key/.test(noKey.offReason ?? ''), noKey.offReason);
  const jev = ttsConfig({ JARVIS_TTS_GEMINI: 'on', JARVIS_JEV_API_KEY: KEY });
  ok('1. the key from JARVIS_JEV_API_KEY when OPENROUTER_API_KEY is empty', jev.enabled && jev.keySource === 'JARVIS_JEV_API_KEY' && jev.apiKey === KEY);
  const own = ttsConfig({ JARVIS_TTS_GEMINI: 'on', JARVIS_JEV_API_KEY: 'sk-or-v1-other', OPENROUTER_API_KEY: KEY });
  ok('1. OPENROUTER_API_KEY comes before JARVIS_JEV_API_KEY', own.keySource === 'OPENROUTER_API_KEY' && own.apiKey === KEY);
  // The owner's PC: OPENROUTER_API_KEY is set in Windows (an account without
  // credit) and wins over .env, so the voice needs a key of its own.
  const voiceKey = ttsConfig({ JARVIS_TTS_GEMINI: 'on', JARVIS_TTS_API_KEY: KEY, OPENROUTER_API_KEY: 'sk-or-v1-windows', JARVIS_JEV_API_KEY: 'sk-or-v1-other' });
  ok('1. JARVIS_TTS_API_KEY comes first of all', voiceKey.enabled && voiceKey.keySource === 'JARVIS_TTS_API_KEY' && voiceKey.apiKey === KEY, voiceKey.keySource);
  const { looksSecret } = await import('../system/childEnv.js');
  ok('1. the voice key counts as a secret, so it never reaches the Python voice services (SEC-101)', looksSecret('JARVIS_TTS_API_KEY'));
  ok('1. …and the description names it, never the key', /key from JARVIS_TTS_API_KEY/.test(describeTtsConfig(voiceKey)) && !describeTtsConfig(voiceKey).includes(KEY));
  ok('1. economy (default): Flash-Lite, then Flash', JSON.stringify(jev.order) === '["flash-lite","flash"]' && jev.mode === 'economy', JSON.stringify(jev.order));
  const q = ttsConfig({ JARVIS_TTS_GEMINI: 'on', OPENROUTER_API_KEY: KEY, JARVIS_TTS_MODE: 'quality' });
  ok('1. quality: Flash, then Flash-Lite', JSON.stringify(q.order) === '["flash","flash-lite"]', JSON.stringify(q.order));
  const noLite = ttsConfig({ JARVIS_TTS_GEMINI: 'on', OPENROUTER_API_KEY: KEY, JARVIS_TTS_GEMINI_FLASH_LITE: 'off' });
  ok('1. Flash-Lite turned off: Flash only', JSON.stringify(noLite.order) === '["flash"]', JSON.stringify(noLite.order));
  const none = ttsConfig({ JARVIS_TTS_GEMINI: 'on', OPENROUTER_API_KEY: KEY, JARVIS_TTS_GEMINI_FLASH_LITE: 'off', JARVIS_TTS_GEMINI_FLASH: 'off' });
  ok('1. both turned off: Gemini off, and it says why', !none.enabled && /both/.test(none.offReason ?? ''), none.offReason);
  const nf = ttsConfig({ JARVIS_TTS_GEMINI: 'on', OPENROUTER_API_KEY: KEY, JARVIS_TTS_FAILOVER: 'off' });
  ok('1. failover off: the primary only', JSON.stringify(nf.order) === '["flash-lite"]', JSON.stringify(nf.order));
  ok('1. model IDs: the verified defaults', jev.models['flash-lite'] === 'google/gemini-3.8-flash-lite-tts' && jev.models.flash === 'google/gemini-3.8-flash-tts');
  ok('1. voice: Charon by default; any listed voice, any case', jev.voice === 'Charon' && ttsConfig({ JARVIS_TTS_GEMINI_VOICE: 'orus' }).voice === 'Orus');
  const bad = ttsConfig({ JARVIS_TTS_GEMINI_VOICE: 'Darth' });
  ok('1. an unknown voice: Charon, and it says so', bad.voice === 'Charon' && /not a Gemini voice/.test(bad.voiceProblem ?? ''), bad.voiceProblem);
  ok('1. ZDR on by default; JARVIS_TTS_ZDR=false turns it off', jev.zdr && !ttsConfig({ JARVIS_TTS_ZDR: 'false' }).zdr);
  const line = describeTtsConfig(own);
  ok('1. the description names the order and never the key', /Gemini Flash-Lite → Gemini Flash → edge-tts → offline voice/.test(line) && !line.includes(KEY), line);
}

console.log('\n--- 2. The request (a stand-in OpenRouter server) ---');
let reply: (req: http.IncomingMessage, body: any, res: http.ServerResponse) => void = (_q, _b, res) => res.end();
const seen: { url?: string; method?: string; auth?: string; body?: any }[] = [];
const server = http.createServer((req, res) => {
  let raw = '';
  req.on('data', (d) => { raw += d; });
  req.on('end', () => {
    let body: any = null;
    try { body = JSON.parse(raw); } catch { /* not JSON */ }
    seen.push({ url: req.url, method: req.method, auth: req.headers.authorization, body });
    reply(req, body, res);
  });
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
const port = (server.address() as { port: number }).port;
const env = { JARVIS_TTS_GEMINI: 'on', OPENROUTER_API_KEY: KEY, JARVIS_TTS_BASE_URL: `http://127.0.0.1:${port}/api`, JARVIS_TTS_GEMINI_TIMEOUT_MS: '1000' };
const cfg = ttsConfig(env);
const wavReply = (seconds: number) => (_q: unknown, _b: unknown, res: http.ServerResponse) => {
  res.writeHead(200, { 'Content-Type': 'audio/wav', 'X-Generation-Id': 'gen-tts-1' });
  res.end(wavFromPcm(pcm(seconds)));
};
const errorReply = (status: number, message: string) => (_q: unknown, _b: unknown, res: http.ServerResponse) => {
  res.writeHead(status, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify({ error: { message } }));
};
const SENTENCE = 'Good evening, sir. Your meeting starts in ten minutes.';
{
  reply = wavReply(1.5);
  seen.length = 0;
  const r = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  const s = seen[0];
  ok('2. POST /api/v1/audio/speech with the key as Bearer', s?.method === 'POST' && s.url === '/api/v1/audio/speech' && s.auth === `Bearer ${KEY}`, `${s?.method} ${s?.url}`);
  ok('2. body: model, the sentence unchanged, voice, instructions, wav, ZDR', s?.body?.model === 'google/gemini-3.8-flash-lite-tts' && s.body.input === SENTENCE && s.body.voice === 'Charon'
    && typeof s.body.instructions === 'string' && s.body.response_format === 'wav' && s.body.provider?.zdr === true, JSON.stringify(s?.body).slice(0, 200));
  ok('2. no user, trace or session id', !!s?.body && !('user' in s.body) && !('trace' in s.body) && !('session_id' in s.body));
  ok('2. a real WAV: ok, with its length and generation id', r.ok && Math.abs(r.seconds - 1.5) < 0.01 && r.generationId === 'gen-tts-1', JSON.stringify(r.ok ? { seconds: r.seconds, id: r.generationId } : r));
}
{
  reply = (_q, _b, res) => { res.writeHead(200, { 'Content-Type': 'audio/pcm' }); res.end(pcm(1)); };
  const r = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  ok('2. raw PCM (audio/pcm): wrapped in a WAV header, 24 kHz mono', r.ok && r.wav.toString('ascii', 0, 4) === 'RIFF' && Math.abs(r.seconds - 1) < 0.01, r.ok ? `${r.seconds}s` : r.reason);
}
{
  const open = wavFromPcm(pcm(0.5));
  open.writeUInt32LE(0xFFFFFFFF, 4);
  open.writeUInt32LE(0xFFFFFFFF, 40);
  const fixed = checkWav(open);
  ok('2. a WAV with open sizes (streamed): its real sizes are written', fixed.ok && fixed.wav.readUInt32LE(40) === pcm(0.5).length && Math.abs(fixed.seconds - 0.5) < 0.01);
}
{
  reply = (_q, _b, res) => { res.writeHead(200, { 'Content-Type': 'audio/wav' }); res.end(pcm(1)); };
  const r = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  ok('2. headerless bytes labelled audio/wav: refused, never played as WAV', !r.ok && r.reason === 'bad_audio' && r.scope === 'model', r.ok ? 'ok' : r.detail);
  reply = (_q, _b, res) => { res.writeHead(200, { 'Content-Type': 'audio/wav' }); res.end(wavFromPcm(Buffer.alloc(0))); };
  const e = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  ok('2. a WAV with no audio: refused', !e.ok && e.reason === 'bad_audio', e.ok ? 'ok' : e.detail);
}
for (const [status, reason, scope] of [
  [400, 'invalid_request', 'model'], [401, 'auth', 'account'], [403, 'auth', 'account'], [402, 'payment', 'account'], [404, 'not_found', 'model'],
  [413, 'too_large', 'model'], [500, 'server', 'model'], [502, 'server', 'model'], [503, 'busy', 'model'], [529, 'busy', 'model'],
] as const) {
  resetTtsGuards();
  reply = errorReply(status, `problem with key ${KEY}`);
  const r = await synthesizeGemini(SENTENCE, 'flash', cfg, { env });
  ok(`2. HTTP ${status}: ${reason} (${scope}), the key not in the detail`, !r.ok && r.reason === reason && r.scope === scope && !r.detail.includes(KEY), r.ok ? 'ok' : `${r.reason} ${r.scope} ${r.detail}`);
}
{
  resetTtsGuards();
  reply = (_q, _b, res) => { setTimeout(() => { try { res.writeHead(200, { 'Content-Type': 'audio/wav' }); res.end(wavFromPcm(pcm(1))); } catch { /* closed */ } }, 2_500); };
  const t0 = Date.now();
  const r = await synthesizeGemini(SENTENCE, 'flash', cfg, { env });
  ok('2. no answer within the limit (1 s here): timeout, without waiting for ever', !r.ok && r.reason === 'timeout' && Date.now() - t0 < 2_000, `${Date.now() - t0} ms`);
  const ac = new AbortController();
  setTimeout(() => ac.abort(), 100);
  const a = await synthesizeGemini(SENTENCE, 'flash', cfg, { env, signal: ac.signal });
  ok('2. cancelled by the caller: aborted', !a.ok && a.reason === 'aborted', a.ok ? 'ok' : a.reason);
}
{
  resetTtsGuards();
  reply = errorReply(429, 'rate limited');
  seen.length = 0;
  const a = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  const b = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  const c = await synthesizeGemini(SENTENCE, 'flash-lite', cfg, { env });
  ok('2. two 429s open the breaker: the third is not sent', !a.ok && a.reason === 'rate_limit' && !b.ok && b.reason === 'rate_limit' && !c.ok && c.reason === 'breaker_open' && seen.length === 2, `${seen.length} sent`);
  resetTtsGuards();
}

console.log('\n--- 3. The chain ---');
type Script = Partial<Record<'flash-lite' | 'flash', 'ok' | 'timeout' | 'rate_limit' | 'auth' | 'payment' | 'server' | 'bad_audio' | 'slow'>>;
function chainWith(script: Script, extraEnv: Record<string, string> = {}) {
  let now = 1_000_000;
  const calls: string[] = [];
  const chain = new GeminiTtsChain({
    env: { JARVIS_TTS_GEMINI: 'on', OPENROUTER_API_KEY: KEY, JARVIS_TTS_RECOVERY_S: '300', ...extraEnv },
    now: () => now,
    synth: async (_text, tier, c, opts) => {
      calls.push(tier);
      const what = script[tier] ?? 'ok';
      if (what === 'slow') {
        await new Promise((r) => setTimeout(r, 200));
        if (opts.signal?.aborted) return { ok: false, reason: 'aborted', scope: 'model', detail: 'cancelled', latencyMs: 200, model: c.models[tier] };
      }
      if (what === 'ok' || what === 'slow') return { ok: true, wav: wavFromPcm(pcm(1)), seconds: 1, latencyMs: 700, model: c.models[tier] };
      const scope = what === 'auth' || what === 'payment' ? 'account' : 'model';
      return { ok: false, reason: what, scope, detail: `${what} (test)`, latencyMs: 300, model: c.models[tier] };
    },
  });
  return { chain, calls, advance: (ms: number) => { now += ms; } };
}
{
  const { chain, calls } = chainWith({});
  const r = await chain.speak(SENTENCE);
  ok('3. acceptance 1: Flash-Lite speaks as primary', r.ok && r.tier === 'flash-lite' && !r.fellBack && calls.join() === 'flash-lite', calls.join());
}
{
  const { chain, calls, advance } = chainWith({ 'flash-lite': 'timeout' });
  const r = await chain.speak(SENTENCE);
  ok('3. acceptance 2: Flash-Lite fails, Flash takes over (a fallback)', r.ok && r.tier === 'flash' && r.fellBack && calls.join() === 'flash-lite,flash' && chain.status().fallbacks === 1, calls.join());
  calls.length = 0;
  await chain.speak(SENTENCE);
  ok('3. the failed primary is skipped while it recovers (no time limit per sentence)', calls.join() === 'flash', calls.join());
  ok('3. the status says it is cooling down', chain.status().tiers['flash-lite'].coolingDownForS > 0 && chain.status().next === 'flash', JSON.stringify(chain.status().tiers['flash-lite']));
  advance(301_000);
  calls.length = 0;
  const back = await chain.speak(SENTENCE);
  ok('3. acceptance 7: after the interval Flash-Lite is tried again; it fails again, Flash speaks', calls.join() === 'flash-lite,flash' && back.ok && back.tier === 'flash', calls.join());
}
{
  const script: Script = { 'flash-lite': 'server' };
  const { chain, calls, advance } = chainWith(script);
  await chain.speak(SENTENCE);
  script['flash-lite'] = 'ok';
  advance(301_000);
  calls.length = 0;
  const r = await chain.speak(SENTENCE);
  ok('3. acceptance 7: Flash-Lite healthy again: it is the primary again', r.ok && r.tier === 'flash-lite' && !r.fellBack && calls.join() === 'flash-lite', calls.join());
}
{
  const { chain, calls } = chainWith({ 'flash-lite': 'rate_limit', flash: 'server' });
  const r = await chain.speak(SENTENCE);
  ok('3. acceptance 3: both fail: handed on to edge-tts / the offline voice', !r.ok && calls.join() === 'flash-lite,flash' && chain.status().handedOn === 1, r.ok ? 'ok' : r.why);
  calls.length = 0;
  const again = await chain.speak(SENTENCE);
  ok('3. acceptance 8: the next sentence makes no request while both recover (no retry loop)', !again.ok && calls.length === 0, calls.join());
}
{
  const { chain, calls } = chainWith({}, { JARVIS_TTS_MODE: 'quality' });
  const r = await chain.speak(SENTENCE);
  ok('3. acceptance 4/5: quality mode: Flash is the primary', r.ok && r.tier === 'flash' && !r.fellBack && calls.join() === 'flash', calls.join());
}
{
  const { chain, calls } = chainWith({ flash: 'timeout' }, { JARVIS_TTS_MODE: 'quality' });
  const r = await chain.speak(SENTENCE);
  ok('3. quality mode: Flash fails, Flash-Lite takes over', r.ok && r.tier === 'flash-lite' && r.fellBack && calls.join() === 'flash,flash-lite', calls.join());
}
{
  const { chain, calls } = chainWith({}, { JARVIS_TTS_GEMINI_FLASH_LITE: 'off' });
  const r = await chain.speak(SENTENCE);
  ok('3. acceptance 6: Flash-Lite turned off: only Flash is asked', r.ok && r.tier === 'flash' && calls.join() === 'flash', calls.join());
}
for (const what of ['auth', 'payment'] as const) {
  const { chain, calls } = chainWith({ 'flash-lite': what });
  const r = await chain.speak(SENTENCE);
  ok(`3. ${what}: the other model (same key) is not tried; Gemini is paused`, !r.ok && calls.join() === 'flash-lite' && !!chain.status().paused, calls.join());
  calls.length = 0;
  await chain.speak(SENTENCE);
  ok(`3. ${what}: no further requests this run`, calls.length === 0, calls.join());
}
{
  const { chain, calls } = chainWith({ 'flash-lite': 'timeout' }, { JARVIS_TTS_FAILOVER: 'off' });
  const r = await chain.speak(SENTENCE);
  ok('3. failover off: the primary fails, Flash is not asked', !r.ok && calls.join() === 'flash-lite', calls.join());
}
{
  const { chain, calls } = chainWith({}, { JARVIS_TTS_GEMINI: 'off' });
  const r = await chain.speak(SENTENCE);
  ok('3. Gemini off: no request at all', !r.ok && calls.length === 0, r.ok ? 'ok' : r.why);
}
{
  const { chain, calls } = chainWith({ 'flash-lite': 'slow' });
  const ac = new AbortController();
  setTimeout(() => ac.abort(), 50);
  const r = await chain.speak(SENTENCE, { signal: ac.signal });
  ok('3. cancelled (barge-in): no fallback is asked', !r.ok && calls.join() === 'flash-lite', calls.join());
}
{
  const { chain } = chainWith({ 'flash-lite': 'bad_audio' });
  await chain.speak(SENTENCE);
  const s = chain.status();
  const json = JSON.stringify(s);
  ok('3. the status: last model, fallback count, failure counts; no key, no sentence', s.lastUsed === 'flash' && s.fallbacks === 1 && s.tiers['flash-lite'].failed.bad_audio === 1
    && !json.includes(KEY) && !json.includes('meeting'), json.slice(0, 200));
}
{
  const { chain, advance } = chainWith({ 'flash-lite': 'timeout' });
  ok('3. willTry: both models before any failure', chain.willTry() === 2);
  await chain.speak(SENTENCE);
  ok('3. willTry: one while Flash-Lite cools down', chain.willTry() === 1);
  advance(301_000);
  ok('3. willTry: both again after the interval', chain.willTry() === 2);
  const line = describeTtsStatus(chain.status());
  ok('3. the status line: mode, next model, counts, average time, fallbacks; no key, no sentence',
    /economy/.test(line) && /next Flash-Lite/.test(line) && /Flash 1\/1 \(700 ms avg\)/.test(line) && /1 fallback,/.test(line) && !line.includes(KEY) && !line.includes('meeting'), line);
  ok('3. the status: audio seconds made per model', chain.status().tiers.flash.audioS === 1, JSON.stringify(chain.status().tiers.flash));
}
{
  const { chain } = chainWith({ 'flash-lite': 'payment' });
  await chain.speak(SENTENCE);
  ok('3. willTry: none while paused, and the line says so', chain.willTry() === 0 && /paused/.test(describeTtsStatus(chain.status())), describeTtsStatus(chain.status()));
  const off = chainWith({}, { JARVIS_TTS_GEMINI: 'off' }).chain;
  ok('3. willTry: none when off, and the line says so', off.willTry() === 0 && describeTtsStatus(off.status()) === 'Gemini voice off');
  ok('3. the names tts.py reports fit the dashboard', geminiEngineName('flash-lite') === 'gemini-lite' && geminiEngineName('flash') === 'gemini-flash');
}

server.close();
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
