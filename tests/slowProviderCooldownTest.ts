/**
 * tests/slowProviderCooldownTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * After a time-out, a provider with a backup is skipped for a while.
 *
 * The owner's usage log (2026-11-30 to 2026-12-06): Gemini's planning time-outs
 * come in bursts (4 in 2 minutes on 1 and 2 December, 3 in a minute on 6
 * December). Each request in a burst waited the full time limit (10 s) on
 * Gemini again before the backup answered, as the breaker counted only rate
 * limits. And Gemini's own time-out was not in the usage log: only the
 * backup's answer was.
 *
 *   1. a time-out: the backup answers; the next request goes straight to the
 *      backup, without asking the slow provider
 *   2. after the cooldown it is asked again; an answer ends the cooldown (also
 *      one during it, to a request naming the provider); a new time-out
 *      starts it again
 *   3. unchanged: a rate limit (its own breaker), a server error, a provider
 *      with no backup, a cancelled request, JARVIS_LLM_SLOW_COOLDOWN_S=0
 *   4. the slow provider's time-out is in the usage log
 *
 * The providers are stand-ins: no network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-slow-provider-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_LLM_PROVIDER'] = 'groq';
process.env['GROQ_API_KEY'] = 'test-not-a-real-key';
process.env['JARVIS_LLM_SLOW_COOLDOWN_S'] = '1';
delete process.env['JARVIS_LLM_SLOW_AFTER'];

const { ModelRouter } = await import('../bridge/modelRouter.js');
const { usageLog } = await import('../bridge/modelCategories.js');
import type { ILLMProvider, ILLMRequest, ILLMResponse } from '../bridge/llmTypes.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

type Mode = 'timeout' | 'ok' | '429' | '500' | 'hang';
interface Stand extends ILLMProvider { calls: number; mode: Mode; isConfigured(): boolean }
function primary(): Stand {
  return {
    calls: 0,
    mode: 'timeout',
    isConfigured: () => true,
    async chat(req: ILLMRequest): Promise<ILLMResponse> {
      this.calls++;
      if (this.mode === 'ok') return { content: 'answer from the primary' };
      if (this.mode === 'timeout') throw new Error('[LLM:groq] Timed out (attempt 1 of 3; not retried, a fallback provider follows). Last error: LLM_TIMEOUT after 10000ms');
      if (this.mode === '429') throw Object.assign(new Error('[LLM:groq] HTTP 429: rate limit reached'), { status: 429 });
      if (this.mode === '500') throw Object.assign(new Error('[LLM:groq] HTTP 500: server error'), { status: 500 });
      return new Promise((_, reject) => req.signal?.addEventListener('abort', () => reject(Object.assign(new Error('aborted'), { name: 'AbortError' }))));
    },
  } as Stand;
}
function backup(configured = true): Stand {
  return {
    calls: 0,
    mode: 'ok',
    isConfigured: () => configured,
    async chat(): Promise<ILLMResponse> { this.calls++; return { content: 'answer from the backup' }; },
  } as Stand;
}
let n = 0;
const req = (signal?: AbortSignal): ILLMRequest => ({ messages: [{ role: 'user', content: `question ${++n}` }], category: 'planning', ...(signal ? { signal } : {}) });
function router(withBackup = true) {
  const r = new ModelRouter('groq');
  const p = primary();
  const b = backup(withBackup);
  r.registerProvider('groq', p);
  r.registerProvider('openai', b);
  return { r, p, b };
}

console.log('\n=== After a time-out, a provider with a backup is skipped for a while ===\n');

// 1 and 2.
{
  const { r, p, b } = router();
  const first = await r.chat(req());
  ok('1. a time-out: the backup answers', first.content === 'answer from the backup' && p.calls === 1 && b.calls === 1, `primary ${p.calls}, backup ${b.calls}`);
  const second = await r.chat(req());
  ok('1. the next request goes straight to the backup (the slow provider is not asked)', second.content === 'answer from the backup' && p.calls === 1 && b.calls === 2, `primary ${p.calls}, backup ${b.calls}`);
  await sleep(1_100);
  p.mode = 'ok';
  const third = await r.chat(req());
  ok('2. after the cooldown the provider is asked again, and answers', third.content === 'answer from the primary' && p.calls === 2, `primary ${p.calls}, backup ${b.calls}`);
  const fourth = await r.chat(req());
  ok('2. …and it is the primary again', fourth.content === 'answer from the primary' && p.calls === 3, `primary ${p.calls}`);
  p.mode = 'timeout';
  await r.chat(req());
  await r.chat(req());
  ok('2. a new time-out starts the cooldown again', p.calls === 4 && b.calls === 4, `primary ${p.calls}, backup ${b.calls}`);
}

// 2. An answer during the cooldown (a request naming the provider) ends it at once.
{
  const { r, p, b } = router();
  await r.chat(req());
  p.mode = 'ok';
  const named = await r.chat(req(), 'groq');
  const next = await r.chat(req());
  ok('2. an answer during the cooldown (a request naming it) ends the cooldown at once', named.content === 'answer from the primary' && next.content === 'answer from the primary' && p.calls === 3 && b.calls === 1, `primary ${p.calls}, backup ${b.calls}`);
}

// 3. Unchanged cases.
{
  const { r, p } = router();
  p.mode = '429';
  await r.chat(req());
  await r.chat(req());
  ok('3. a rate limit: its own breaker (two in a row), not the time-out cooldown', p.calls === 2, `primary ${p.calls}`);
}
{
  const { r, p } = router();
  p.mode = '500';
  await r.chat(req());
  await r.chat(req());
  ok('3. a server error: no cooldown, the provider is asked each time', p.calls === 2, `primary ${p.calls}`);
}
{
  const { r, p } = router(false);
  let threw = 0;
  for (let i = 0; i < 2; i++) { try { await r.chat(req()); } catch { threw++; } }
  ok('3. no backup: the provider is asked each time, never skipped', p.calls === 2 && threw === 2, `primary ${p.calls}`);
}
{
  const { r, p, b } = router();
  await r.chat(req(), 'groq').catch(() => undefined);
  await r.chat(req(), 'groq').catch(() => undefined);
  ok('3. a request naming the provider is never skipped', p.calls === 2 && b.calls === 0, `primary ${p.calls}, backup ${b.calls}`);
}
{
  const { r, p } = router();
  p.mode = 'hang';
  const ac = new AbortController();
  const asked = r.chat(req(ac.signal)).catch(() => undefined);
  await sleep(50);
  ac.abort();
  await asked;
  p.mode = 'ok';
  const res = await r.chat(req());
  ok('3. a cancelled request does not count as a time-out', res.content === 'answer from the primary' && p.calls === 2, `primary ${p.calls}`);
}
{
  process.env['JARVIS_LLM_SLOW_COOLDOWN_S'] = '0';
  const { r, p } = router();
  await r.chat(req());
  await r.chat(req());
  ok('3. JARVIS_LLM_SLOW_COOLDOWN_S=0: off, the provider is asked each time', p.calls === 2, `primary ${p.calls}`);
  process.env['JARVIS_LLM_SLOW_COOLDOWN_S'] = '1';
}
{
  process.env['JARVIS_LLM_SLOW_AFTER'] = '2';
  const { r, p } = router();
  await r.chat(req());
  await r.chat(req());
  await r.chat(req());
  ok('3. JARVIS_LLM_SLOW_AFTER=2: skipped only after two time-outs in a row', p.calls === 2, `primary ${p.calls}`);
  delete process.env['JARVIS_LLM_SLOW_AFTER'];
}

// 4. The usage log.
{
  const before = usageLog().length;
  const { r } = router();
  await r.chat(req());
  const recs = usageLog().slice(before);
  const slow = recs.find((x) => x.provider === 'groq');
  ok('4. the slow provider\'s time-out is in the usage log', !!slow && slow.ok === false && /Timed out/.test(slow.error ?? ''), JSON.stringify(recs.map((x) => ({ p: x.provider, ok: x.ok, fb: x.fallbackUsed }))));
  ok('4. …and the backup\'s answer still is, as a fallback', recs.some((x) => x.provider === 'openai' && x.ok && x.fallbackUsed));
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
