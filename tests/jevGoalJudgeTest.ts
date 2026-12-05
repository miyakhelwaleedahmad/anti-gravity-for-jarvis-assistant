/**
 * tests/jevGoalJudgeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 2 step 2 (owner-approved option A, 2026-12-05): a goal's "judge"
 * criterion is first asked of Jev 1.13 (core/decisions/jevClient.ts), a
 * yes/no decision model, instead of a full review-model call.
 *
 *   1. Jev off (the default): Jev is not asked; the review model judges, as before.
 *   2. Jev sure (≥ 80% met, or ≤ 20%): Jev's verdict is used, with a reason
 *      that says it was Jev and how sure; the review model is not asked.
 *   3. Jev unsure (between), a refusal, a failure or a throw: the review model
 *      judges, as before, with its own reason; its failure reason still
 *      reaches onFailure.
 *   4. A review model the owner configured (JARVIS_MODEL_REVIEW): Jev is not
 *      asked; the owner's reviewer judges.
 *   5. What Jev is asked: one noul question about the objective, the
 *      criterion and the evidence.
 *   6. Through verifyCriteria: the check is met with Jev's reason.
 *   7. With the real client against a stand-in server: the request goes to
 *      /alpha/decisions and the answer becomes the verdict.
 *
 * No network: a stand-in decide function and a stand-in HTTP server.
 */

import * as http from 'http';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import type { GoalCriterion, GoalTask } from '../core/goalLifecycle.js';
import type { JevInput, JevResult } from '../core/decisions/jevClient.js';

const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-jev-judge-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
process.chdir(work);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let mod: typeof import('../core/goalVerifier.js');
try {
  mod = await import('../core/goalVerifier.js');
} catch (err) {
  ok('core/goalVerifier.ts loads', false, String(err));
  process.exit(1);
}
const { verifyCriteria } = mod;
const jevFirstJudge = (mod as any).jevFirstJudge as undefined | ((fallback: any, opts?: any) => any);
ok('jevFirstJudge is exported', typeof jevFirstJudge === 'function');
if (typeof jevFirstJudge !== 'function') {
  console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
  process.exit(1);
}
const { JevClient } = await import('../core/decisions/jevClient.js');

const ON = { JARVIS_JEV_ENABLED: 'true', JARVIS_JEV_API_KEY: 'sk-or-v1-standin0123456789abcdef0123456789' };
const input = { objective: 'Pick a web framework', criterion: 'names a recommendation', evidence: '## compare\nReact recommended for its ecosystem.' };

function stand(answer: JevResult | (() => never)) {
  const asked: JevInput[] = [];
  const decide = async (i: JevInput): Promise<JevResult> => {
    asked.push(i);
    if (typeof answer === 'function') return answer();
    return answer;
  };
  return { asked, decide };
}
const okNoul = (noul: number): JevResult => ({
  ok: true, answers: { met: { type: 'noul', noul } }, model: 'typesafe/jev-1.13-20260917', provider: 'TypeSafe',
  usage: { inputTokens: 300, outputTokens: 30, cost: 0.0000126 }, latencyMs: 700,
});
function reviewer(verdict: { met: boolean; reason: string } | undefined, failure?: string) {
  const calls: unknown[] = [];
  const judge = async (i: { onFailure?: (r: string) => void }) => {
    calls.push(i);
    if (!verdict && failure) i.onFailure?.(failure);
    return verdict;
  };
  return { calls, judge };
}

console.log('\n=== Jev as the goal judge (Phase 2 step 2) ===\n');

console.log('--- 1. Jev off (the default) ---');
{
  const s = stand(okNoul(0.99));
  const r = reviewer({ met: false, reason: 'the review model says no recommendation is named' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: {} })(input);
  ok('1. Jev is not asked', s.asked.length === 0, `${s.asked.length} ask(s)`);
  ok('1. the review model judges, as before', r.calls.length === 1 && v?.met === false && /review model/.test(v.reason), JSON.stringify(v));
}

console.log('\n--- 2. Jev sure ---');
{
  const s = stand(okNoul(0.95));
  const r = reviewer({ met: false, reason: 'should not be used' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: ON })(input);
  ok('2. met at 95%: Jev\'s verdict is used', v?.met === true, JSON.stringify(v));
  ok('2. its reason says it was Jev and how sure', !!v && /\bJev\b/.test(v.reason) && /95%/.test(v.reason), v?.reason);
  ok('2. the review model is not asked', r.calls.length === 0, `${r.calls.length} call(s)`);
}
{
  const s = stand(okNoul(0.05));
  const r = reviewer({ met: true, reason: 'should not be used' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: ON })(input);
  ok('2. not met at 5%: Jev\'s verdict is used, 95% sure', v?.met === false && /95%/.test(v.reason) && r.calls.length === 0, JSON.stringify(v));
}
{
  const s = stand(okNoul(0.8));
  const r = reviewer({ met: false, reason: 'review' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: ON })(input);
  ok('2. exactly 80% counts as sure', v?.met === true && r.calls.length === 0, JSON.stringify(v));
}
{
  const s = stand(okNoul(0.2));
  const r = reviewer({ met: true, reason: 'review' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: ON })(input);
  ok('2. exactly 20% counts as sure (not met)', v?.met === false && r.calls.length === 0, JSON.stringify(v));
}

console.log('\n--- 3. Jev unsure, refusing, failing or throwing: the review model judges ---');
for (const [label, answer] of [
  ['79% (unsure)', okNoul(0.79)],
  ['21% (unsure)', okNoul(0.21)],
  ['50% (unsure)', okNoul(0.5)],
  ['a refusal', { ...okNoul(0.5), answers: { met: { type: 'refusal' } } } as JevResult],
  ['a timeout', { ok: false, reason: 'timeout', detail: 'no answer within 4000 ms' } as JevResult],
  ['no credit', { ok: false, reason: 'payment', detail: 'HTTP 402: insufficient credits' } as JevResult],
  ['a throw', (() => { throw new Error('boom'); }) as () => never],
] as const) {
  const s = stand(answer as JevResult | (() => never));
  const r = reviewer({ met: true, reason: 'the review model found the recommendation' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: ON })(input);
  ok(`3. ${label}: the review model's verdict and reason`, s.asked.length === 1 && r.calls.length === 1 && v?.met === true && v.reason === 'the review model found the recommendation', JSON.stringify(v));
}
{
  const s = stand({ ok: false, reason: 'timeout', detail: 'no answer within 4000 ms' });
  const r = reviewer(undefined, 'rate limited (429)');
  let why = '';
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: ON })({ ...input, onFailure: (x: string) => { why = x; } });
  ok('3. both fail: no verdict, and the review model\'s reason reaches onFailure', v === undefined && why === 'rate limited (429)', `${JSON.stringify(v)} / ${why}`);
}

console.log('\n--- 4. A review model the owner configured ---');
{
  const s = stand(okNoul(0.99));
  const r = reviewer({ met: false, reason: 'the owner\'s reviewer' });
  const v = await jevFirstJudge(r.judge, { decide: s.decide, env: { ...ON, JARVIS_MODEL_REVIEW: 'anthropic:claude-opus-5-5' } })(input);
  ok('4. Jev is not asked; the owner\'s reviewer judges', s.asked.length === 0 && r.calls.length === 1 && v?.met === false, JSON.stringify(v));
}

console.log('\n--- 5. What Jev is asked ---');
{
  const s = stand(okNoul(0.9));
  await jevFirstJudge(reviewer(undefined).judge, { decide: s.decide, env: ON })(input);
  const q = s.asked[0];
  const keys = Object.keys(q?.questions ?? {});
  const met = (q?.questions as any)?.met;
  const state = JSON.stringify(q?.state ?? '');
  ok('5. one question, "met", of type noul, with true and false criteria', keys.length === 1 && met?.type === 'noul' && !!met.criteria?.true && !!met.criteria?.false, JSON.stringify(q?.questions).slice(0, 160));
  ok('5. the instructions say: only the evidence; not shown means not met', /only the evidence/i.test(met?.instructions ?? '') && /not (?:show|met)/i.test(JSON.stringify(met)), met?.instructions);
  ok('5. the state holds the objective, the criterion and the evidence', state.includes('Pick a web framework') && state.includes('names a recommendation') && state.includes('React recommended'), state.slice(0, 160));
}

console.log('\n--- 6. Through verifyCriteria ---');
{
  const task = {
    id: 't1', title: 'compare', specialist: 'research_agent', status: 'completed', attempts: 1, maxAttempts: 3, failures: [],
    result: { summary: 'React recommended for its ecosystem.', findings: [], sources: [], confidence: 0.8, agent: 'research_agent' },
  } as unknown as GoalTask;
  const criterion = { id: 'c1', description: 'names a recommendation', kind: 'judge' } as GoalCriterion;
  const s = stand(okNoul(0.97));
  const v = await verifyCriteria({ objective: 'Pick a web framework', tasks: [task], criteria: [criterion], judge: jevFirstJudge(reviewer(undefined).judge, { decide: s.decide, env: ON }) });
  const c = v.checks.find((x) => x.id === 'c1');
  ok('6. the goal is met, the check carries Jev\'s reason', v.status === 'met' && c?.met === true && /\bJev\b/.test(c.evidence) && /97%/.test(c.evidence), JSON.stringify(c));
}

console.log('\n--- 7. With the real client against a stand-in server ---');
{
  const seen: { url?: string; body?: any } = {};
  const server = http.createServer((req, res) => {
    let raw = '';
    req.on('data', (d) => { raw += d; });
    req.on('end', () => {
      seen.url = req.url;
      try { seen.body = JSON.parse(raw); } catch { /* not JSON */ }
      res.setHeader('Content-Type', 'application/json');
      res.end(JSON.stringify({ id: 'dec-1', model: 'typesafe/jev-1.13-20260917', provider: 'TypeSafe', answers: { met: { type: 'noul', noul: 0.12 } }, usage: { input_tokens: 310, output_tokens: 30, cost: 0.000013 } }));
    });
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
  const port = (server.address() as { port: number }).port;
  const env = { ...ON, JARVIS_JEV_BASE_URL: `http://127.0.0.1:${port}/api` };
  const client = new JevClient({ env });
  const r = reviewer({ met: true, reason: 'should not be used' });
  const v = await jevFirstJudge(r.judge, { decide: (i: JevInput) => client.decide(i), env })(input);
  server.close();
  ok('7. the request went to /api/alpha/decisions with the met question', seen.url === '/api/alpha/decisions' && seen.body?.questions?.met?.type === 'noul' && seen.body?.model === 'typesafe/jev-1.13', `${seen.url} ${JSON.stringify(seen.body?.questions ?? {}).slice(0, 80)}`);
  ok('7. 12% met: not met, 88% sure, from Jev', v?.met === false && /88%/.test(v.reason) && r.calls.length === 0, JSON.stringify(v));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
