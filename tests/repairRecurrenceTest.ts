/**
 * tests/repairRecurrenceTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 4 step 2 (owner-approved 2026-12-08).
 *
 * R1: a failure that keeps coming back is not treated as temporary for ever.
 * The issue store counts how often a resolved issue returns
 * (recurrenceCount), but the repair decision (core/repairRun.ts planFor) never
 * read it: a speech crash that returned ten times got ten restarts and
 * nothing said that a restart was not holding.
 *
 *   1. an issue that came back JARVIS_REPAIR_RECURRENCE_LIMIT times (default
 *      3) is still restarted (the voice keeps working), and the plan says so
 *   2. the reply, the report item, the spoken result and "why can't you fix
 *      it" say that restarts are not holding and a deeper cause is likely,
 *      with the count and the last error; the issue's next action says it
 *      too (it is shown in its Obsidian note)
 *   3. below the limit nothing changes; code defects, outside services,
 *      refusals and missing programs are planned as before
 *   4. nothing new runs on its own: one restart, as before
 *
 * R3: code repair can never change the self-healing safety rules.
 *
 *   5. pathProblem() refuses self_healing/repairExecutor.ts,
 *      self_healing/recoveryPlanner.ts and self_healing/selfHealingManager.ts
 *      (also written another way); the other self_healing files stay allowed
 *
 * Stand-in store, ledger and restarts; no process, model or network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-repair-recurrence-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
delete process.env['JARVIS_REPAIR_RECURRENCE_LIMIT'];

const { IssueStore } = await import('../core/issueStore.js');
const { HealthLedger } = await import('../monitoring/healthLedger.js');
const { RepairRunner, planFor, spokenResult } = await import('../core/repairRun.js');
const { pathProblem } = await import('../core/worktreeExecutor.js');
const { overclaims } = await import('../core/selfCheck.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let caseN = 0;
function world() {
  const dir = path.join(root, `case-${++caseN}`);
  const store = new IssueStore(dir);
  const ledger = new HealthLedger();
  store.attachLedger(ledger);
  const restarts: string[] = [];
  const notes: string[] = [];
  const runner = new RepairRunner({
    store, ledger, dir: path.join(dir, 'runs'),
    restart: async (l) => { restarts.push(l); return { ok: true, reason: `${l} restarted` }; },
    connected: () => true,
    speakProbe: () => {},
    notify: (t) => notes.push(t),
    timing: { pollMs: 5, reconnectMs: 200, probeMs: 200 },
  });
  return { store, ledger, runner, restarts, notes };
}

/**
 * A speech-recognition failure that was fixed and came back `times` times (the ledger's success resolves it).
 * The first occurrence exits with code 1, the later ones with code 2: one issue (numbers are not part of the
 * signature), and the latest error is the one to report (Graphify review of PR #54, P2).
 */
function recurring(w: ReturnType<typeof world>, times: number) {
  let issue = w.store.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 1 (stt.py)' }).issue;
  for (let i = 0; i < times; i++) {
    w.ledger.record('stt_to_brain', true, 'a transcript was produced');
    issue = w.store.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 2 (stt.py)' }).issue;
  }
  return w.store.get(issue.issueId)!;
}

console.log('\n=== R1: a failure that keeps coming back ===\n');

// 1, 2, 4: three recurrences.
{
  const w = world();
  const issue = recurring(w, 3);
  ok('(setup) the issue came back 3 times and is open again', issue.recurrenceCount === 3 && issue.status === 'REOPENED', `${issue.recurrenceCount}, ${issue.status}`);
  const plan = planFor(issue) as any;
  ok('1. it is still restarted (the voice keeps working)', plan.kind === 'restart' && plan.label === 'STT', JSON.stringify(plan));
  ok('1. …and the plan marks it as recurring, with the count', plan.recurring?.count === 3, JSON.stringify(plan.recurring));
  const { reply, settled } = w.runner.start('all', 'cli');
  ok('2. the reply says restarts are not holding and a deeper cause is likely', /come back 3 times/.test(reply) && /restarts are not holding/.test(reply) && /deeper cause/.test(reply), reply);
  const run = await settled;
  ok('4. nothing new runs on its own: one restart, as before', w.restarts.join() === 'STT', w.restarts.join());
  const item = run.items.find((i) => /speech recognition/.test(i.name));
  ok('2. the report item says it, with the last error (the latest occurrence, not the first)', !!item && /came back 3 times/.test(item.detail) && /restarts are not holding/.test(item.detail) && /exited with code 2/.test(item.detail) && !/code 1/.test(item.detail), item?.detail);
  ok('2. the spoken result says it, without over-claiming', /keeps coming back/.test(spokenResult(run)) && !overclaims(spokenResult(run)), spokenResult(run));
  ok('2. "why can\'t you fix it" explains it', /restarts are not holding/.test(w.runner.explainBlock()), w.runner.explainBlock());
  const after = w.store.get(issue.issueId)!;
  ok('2. the issue\'s next action says it (shown in its Obsidian note)', /restarts are not holding/.test(after.nextAction ?? '') && /propose a code repair/.test(after.nextAction ?? ''), after.nextAction);
}

// 2: two speech-recognition issues repaired together, only one recurring: the warning stays on its own issue
// (Graphify review of PR #54, P3).
{
  const w = world();
  const rec = recurring(w, 3);
  const fresh = w.store.recordOccurrence({ component: 'stt_to_brain', pipeline: 'stt_to_brain', message: 'speech recognition stream stalled' }).issue;
  ok('(setup) two open speech-recognition issues, one recurring', rec.issueId !== fresh.issueId && fresh.recurrenceCount === 0, `${rec.issueId} ${fresh.issueId}`);
  const { settled } = w.runner.start('all', 'cli');
  await settled;
  const recAfter = w.store.get(rec.issueId)!;
  const freshAfter = w.store.get(fresh.issueId)!;
  ok('2. the recurring issue carries the warning', /restarts are not holding/.test(recAfter.nextAction ?? ''), recAfter.nextAction);
  ok('2. …the other issue, repaired in the same run, does not', !/not holding/.test(freshAfter.nextAction ?? '') && !freshAfter.history.some((h) => /not holding/.test(h.reason)), freshAfter.nextAction);
  ok('2. one restart for both, as before', w.restarts.join() === 'STT', w.restarts.join());
}

// 3: below the limit, and other kinds.
{
  const w = world();
  const issue = recurring(w, 2);
  const plan = planFor(issue) as any;
  ok('3. came back twice: restarted, not marked', plan.kind === 'restart' && plan.recurring === undefined, JSON.stringify(plan));
  const { reply } = w.runner.start('all', 'cli');
  ok('3. …and the reply is as before', !/not holding/.test(reply), reply);
}
{
  const w = world();
  process.env['JARVIS_REPAIR_RECURRENCE_LIMIT'] = '2';
  const plan = planFor(recurring(w, 2)) as any;
  ok('3. JARVIS_REPAIR_RECURRENCE_LIMIT=2: marked after two', plan.recurring?.count === 2, JSON.stringify(plan));
  process.env['JARVIS_REPAIR_RECURRENCE_LIMIT'] = 'often';
  const plan2 = planFor(recurring(world(), 2)) as any;
  ok('3. a value that is not a number keeps 3', plan2.recurring === undefined, JSON.stringify(plan2));
  delete process.env['JARVIS_REPAIR_RECURRENCE_LIMIT'];
}
{
  const w = world();
  const mk = (component: string, message: string, pipeline?: string, error?: unknown) => {
    let i = w.store.recordOccurrence({ component, message, ...(pipeline ? { pipeline } : {}), ...(error ? { error } : {}) }).issue;
    for (let n = 0; n < 4; n++) {
      w.store.resolve(i.issueId, { passed: true, evidence: 'worked again' });
      i = w.store.recordOccurrence({ component, message, ...(pipeline ? { pipeline } : {}), ...(error ? { error } : {}) }).issue;
    }
    return w.store.get(i.issueId)!;
  };
  const code = planFor(mk('tool:files', "TypeError: Cannot read properties of undefined (reading 'x')", 'tool_execution', new TypeError("Cannot read properties of undefined (reading 'x')")));
  const llm = planFor(mk('brain_to_llm', 'Groq API error 401: invalid api key', 'brain_to_llm'));
  const env = planFor(mk('service:tts', "ModuleNotFoundError: No module named 'edge_tts'", 'brain_to_tts'));
  const refusal = planFor(mk('tool:control_app', 'Permission denied by the owner'));
  ok('3. a recurring code defect, outside service, missing module and refusal are planned as before',
    code.kind === 'blocked' && /code change is needed/.test((code as any).reason)
      && llm.kind === 'blocked' && /API key, quota and network/.test((llm as any).reason)
      && env.kind === 'blocked' && /missing on this machine/.test((env as any).reason)
      && refusal.kind === 'skip', [code, llm, env, refusal].map((p) => p.kind).join(','));
}

console.log('\n=== R3: code repair cannot change the self-healing safety rules ===\n');
{
  const refused = ['self_healing/repairExecutor.ts', 'self_healing/recoveryPlanner.ts', 'self_healing/selfHealingManager.ts',
    './self_healing/repairExecutor.ts', 'SELF_HEALING/RepairExecutor.ts'];
  const notRefused = refused.filter((p) => !/protected runtime file/.test(pathProblem(p) ?? ''));
  ok('5. code repair refuses the self-healing safety files (also written another way)', notRefused.length === 0, JSON.stringify(notRefused));
  const allowed = ['self_healing/healthScorer.ts', 'self_healing/alertManager.ts'];
  const blocked = allowed.filter((p) => pathProblem(p) !== undefined);
  ok('5. the other self_healing files stay allowed', blocked.length === 0, JSON.stringify(blocked));
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
