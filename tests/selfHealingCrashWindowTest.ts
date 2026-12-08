/**
 * tests/selfHealingCrashWindowTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The crash limit counts crashes within a time window (Phase 4, step 1 / R2,
 * owner-approved 2026-12-08).
 *
 * A crashed voice service is restarted three times and switched off on the
 * fourth crash (self_healing/selfHealingManager.ts, MAX_RESTARTS = 3; the
 * control in tests/selfHealingRestartPolicyTest.ts §9 is unchanged). The count
 * never went down, so three crashes hours apart switched a service off for
 * the rest of the run. Now:
 *
 *   1. three crashes within 30 minutes are restarted; the fourth within
 *      30 minutes switches the service off (as before, for a crash loop)
 *   2. crashes outside the 30-minute window do not add up: crashes 31 minutes
 *      apart never switch it off
 *   3. old crashes drop out: three, a gap, three more: still on; one more
 *      within the window of the last three: off
 *   4. the wait before a restart and the attempt number use the same window
 *      (before: the lifetime count, so the wait kept growing)
 *   5. JARVIS_SELFHEAL_RESTART_WINDOW_MIN changes the window; a value that is
 *      not a number keeps 30 minutes
 *
 * No process is started: the entries are stand-ins, the clock is a stand-in,
 * and every restart that would be scheduled is cancelled.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-crash-window-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_SELFHEAL_RESTART_WINDOW_MIN'];

const { selfHealingManager } = await import('../self_healing/selfHealingManager.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const MIN = 60_000;
const mgr = selfHealingManager as any;
let clock = Date.parse('2026-12-08T08:00:00Z');
mgr.now = () => clock;

/** A stand-in service entry, as launchPythonService makes one, without starting a process. */
function service(label: string): any {
  const entry = { name: label, script: 'none.py', proc: null, restarts: 0 };
  mgr.processes.set(label, entry);
  return entry;
}
/** One crash: what the manager does when a crashed service is to be restarted. */
function crash(label: string): boolean {
  return mgr.countRestart(label, mgr.processes.get(label));
}

console.log('\n=== The crash limit counts crashes within 30 minutes ===\n');

// 1. A crash loop: three restarts, the fourth crash switches it off.
{
  const e = service('loop');
  const r = [crash('loop'), crash('loop'), crash('loop')];
  clock += 5 * MIN;
  ok('1. three crashes within 30 minutes are restarted', r.every(Boolean) && !e.disabledAt, JSON.stringify(r));
  const fourth = crash('loop');
  ok('1. the fourth crash within 30 minutes switches the service off', fourth === false && !!e.disabledAt, `returned ${fourth}`);
}

// 2. Crashes far apart do not add up.
{
  const e = service('spread');
  const r: boolean[] = [];
  for (let i = 0; i < 10; i++) { r.push(crash('spread')); clock += 31 * MIN; }
  ok('2. ten crashes 31 minutes apart: still on, each restarted', r.every(Boolean) && !e.disabledAt, JSON.stringify(r));
}

// 3. Old crashes drop out of the window.
{
  const e = service('gap');
  crash('gap'); clock += 1 * MIN; crash('gap'); clock += 1 * MIN; crash('gap');
  clock += 40 * MIN;
  const later = [crash('gap'), crash('gap'), crash('gap')];
  ok('3. three crashes, a 40-minute gap, three more: still on', later.every(Boolean) && !e.disabledAt, JSON.stringify(later));
  clock += 2 * MIN;
  const next = crash('gap');
  ok('3. …one more within 30 minutes of the last three: off', next === false && !!e.disabledAt);
}

// 4. The wait and the attempt number use the window.
{
  const e = service('wait');
  const lines: string[] = [];
  const warn = console.warn;
  console.warn = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); };
  try {
    for (let i = 0; i < 5; i++) {
      mgr.scheduleRestart('wait');
      clearTimeout(e.pendingRestart); e.pendingRestart = undefined;
      clock += 31 * MIN;
    }
  } finally {
    console.warn = warn;
  }
  const last = lines.filter((l) => /Scheduling restart of wait/.test(l)).at(-1) ?? '';
  ok('4. the fifth crash, after four far-apart ones, is attempt 1 of 3 with the first wait (3000 ms)', /in 3000ms \(attempt 1\/3\)/.test(last), last);
}

// 5. The setting.
{
  process.env['JARVIS_SELFHEAL_RESTART_WINDOW_MIN'] = '10';
  const e = service('setting');
  crash('setting'); crash('setting'); crash('setting');
  clock += 11 * MIN;
  ok('5. JARVIS_SELFHEAL_RESTART_WINDOW_MIN=10: crashes 11 minutes earlier no longer count', crash('setting') === true && !e.disabledAt);
  process.env['JARVIS_SELFHEAL_RESTART_WINDOW_MIN'] = 'soon';
  const f = service('bad-setting');
  crash('bad-setting'); crash('bad-setting'); crash('bad-setting');
  clock += 20 * MIN;
  ok('5. a value that is not a number keeps 30 minutes (crashes 20 minutes earlier still count)', crash('bad-setting') === false && !!f.disabledAt);
  delete process.env['JARVIS_SELFHEAL_RESTART_WINDOW_MIN'];
}

for (const label of ['loop', 'spread', 'gap', 'wait', 'setting', 'bad-setting']) mgr.processes.delete(label);
try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
