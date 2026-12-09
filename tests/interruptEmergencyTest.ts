/**
 * tests/interruptEmergencyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Fix C, problem 1 (owner-approved 2026-12-09): interrupt() threw from
 * REFLECTING and REPAIRING (core/agentStateMachine.ts).
 *
 * interrupt() checks INTERRUPTIBLE_STATES, whose comment promises that an
 * emergency interrupt is legal from them "regardless of the normal transition
 * table", and REFLECTING and REPAIRING are in it. But it then went through
 * transition(), which checks the table, and the table does not list
 * INTERRUPTED for those two: "ILLEGAL TRANSITION REJECTED: REFLECTING ->
 * INTERRUPTED" on the owner's PC when they spoke while JARVIS was still
 * finishing a request (the speech_detected barge-in in jarvis.ts).
 *
 *   1. interrupt() from REFLECTING and from REPAIRING ends in INTERRUPTED,
 *      without throwing, and emits 'interrupted' once
 *   2. the table is unchanged: transition(INTERRUPTED) from REFLECTING or
 *      REPAIRING still throws; every other illegal move still throws
 *      (from REFLECTING: to EXECUTING and PLANNING; from REPAIRING: to
 *      SPEAKING, added on the owner's request 2026-12-09);
 *      after the interrupt, INTERRUPTED -> PLANNING still throws
 *   3. interrupt() from a state that is not interruptible (IDLE) is still
 *      ignored; from the states that already worked it still works
 *   4. an interrupt asked for inside a transition (a listener) waits its turn
 *      in the queue and then happens, without throwing
 *
 * No process, model or network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-interrupt-emergency-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { agentStateMachine: sm, AgentState: S } = await import('../core/agentStateMachine.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const quiet = <T>(fn: () => T): T => {
  const [l, e, w] = [console.log, console.error, console.warn];
  console.log = () => {}; console.error = () => {}; console.warn = () => {};
  try { return fn(); } finally { console.log = l; console.error = e; console.warn = w; }
};
/** From IDLE along a legal path. */
function walk(...states: string[]): void {
  quiet(() => { sm.reset(); for (const s of states) sm.transition((S as any)[s]); });
}
function attempt(fn: () => unknown): string {
  try { quiet(fn); return 'ok'; } catch (err) { return `threw: ${(err as Error).message.slice(0, 70)}`; }
}
const TO_REFLECTING = ['PLANNING', 'EXECUTING', 'OBSERVING', 'REFLECTING'];

console.log('\n=== 1. interrupt() from REFLECTING and REPAIRING ===\n');
for (const path_ of [TO_REFLECTING, [...TO_REFLECTING, 'REPAIRING']]) {
  const from = path_[path_.length - 1];
  walk(...path_);
  let events = 0;
  const count = () => { events++; };
  sm.on('interrupted', count);
  const r = attempt(() => sm.interrupt());
  sm.off('interrupted', count);
  ok(`1. interrupt() from ${from}: INTERRUPTED, no throw`, r === 'ok' && sm.currentState === S.INTERRUPTED, `${r} ${sm.currentState}`);
  ok(`1. …'interrupted' emitted once`, events === 1, `${events}`);
}

console.log('\n=== 2. The table is unchanged ===\n');
walk(...TO_REFLECTING);
ok('2. transition(INTERRUPTED) from REFLECTING still throws', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.INTERRUPTED))) && sm.currentState === S.REFLECTING);
walk(...TO_REFLECTING, 'REPAIRING');
ok('2. transition(INTERRUPTED) from REPAIRING still throws', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.INTERRUPTED))) && sm.currentState === S.REPAIRING);
walk(...TO_REFLECTING, 'REPAIRING');
ok('2. another illegal move from REPAIRING (to SPEAKING) still throws, and the state stays REPAIRING', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.SPEAKING))) && sm.currentState === S.REPAIRING, sm.currentState);
walk(...TO_REFLECTING);
ok('2. another illegal move from REFLECTING (to EXECUTING) still throws', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.EXECUTING))));
ok('2. …and to PLANNING', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.PLANNING))));
walk('LISTENING');
ok('2. LISTENING -> PLANNING still throws', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.PLANNING))));
walk(...TO_REFLECTING);
quiet(() => sm.interrupt());
ok('2. after an emergency interrupt, INTERRUPTED -> PLANNING still throws (no bypass left over)', /ILLEGAL TRANSITION/.test(attempt(() => sm.transition(S.PLANNING))) && sm.currentState === S.INTERRUPTED);
ok('2. …and INTERRUPTED -> IDLE is allowed as before', attempt(() => sm.transition(S.IDLE)) === 'ok' && sm.currentState === S.IDLE);

console.log('\n=== 3. Other states as before ===\n');
walk();
ok('3. interrupt() from IDLE: ignored, still IDLE', attempt(() => sm.interrupt()) === 'ok' && sm.currentState === S.IDLE, sm.currentState);
for (const p of [['LISTENING'], ['PLANNING'], ['PLANNING', 'EXECUTING'], ['PLANNING', 'EXECUTING', 'OBSERVING'], ['SPEAKING']]) {
  walk(...p);
  const r = attempt(() => sm.interrupt());
  ok(`3. interrupt() from ${p[p.length - 1]}: INTERRUPTED as before`, r === 'ok' && sm.currentState === S.INTERRUPTED, `${r} ${sm.currentState}`);
}

console.log('\n=== 4. An interrupt asked for during a transition ===\n');
{
  walk('PLANNING', 'EXECUTING', 'OBSERVING');
  let asked = false;
  const onChange = (state: unknown) => { if (state === S.REFLECTING && !asked) { asked = true; sm.interrupt(); } };
  sm.on('state_changed', onChange);
  const r = attempt(() => sm.transition(S.REFLECTING));
  sm.off('state_changed', onChange);
  ok('4. interrupt() inside the move to REFLECTING: queued, then INTERRUPTED, nothing thrown', asked && r === 'ok' && sm.currentState === S.INTERRUPTED, `${r} ${sm.currentState}`);
}

quiet(() => sm.reset());
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
