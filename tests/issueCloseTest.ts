/**
 * tests/issueCloseTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Fix B (owner-approved 2026-12-09): tool issues never closed. On the owner's
 * PC 11 of 17 open issues were one-off tool failures from earlier sessions:
 * the issue store resolved an issue only when its voice or model pipeline
 * worked again, never when the tool worked again.
 *
 *   1. a tool that runs successfully again (the registry's ledger success,
 *      "<tool> ran") resolves that tool's open issues, with that as evidence;
 *      another tool's success does not; a success from before the failure
 *      does not; a suspected code defect is not closed by a success (it needs
 *      a check, as before); a failure that comes back reopens the issue
 *   2. `self-heal close <id> [<id> …]` closes issues by hand: CANCELLED with
 *      the reason "closed by you", nothing deleted; unknown or already-closed
 *      ids are named; an issue a running repair is working on is refused; by
 *      voice it needs "Jarvis" (it changes records); a closed issue that fails
 *      again reopens
 *   3. Obsidian: a closed issue's note moves to "02 Resolved Errors", headed
 *      "Closed"; when it reopens it moves back to "01 Active Errors"; a note
 *      JARVIS did not write is never moved
 *
 * Stand-in store, ledger, runner and vault; no process.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-issue-close-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
const vault = path.join(root, 'vault');
fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
process.env['JARVIS_OBSIDIAN_VAULT'] = vault;

const { IssueStore } = await import('../core/issueStore.js');
const { HealthLedger } = await import('../monitoring/healthLedger.js');
const { RepairRunner } = await import('../core/repairRun.js');
const { SelfHealService } = await import('../core/selfHealService.js');
const { handleSelfHealCommand, parseSelfHealCommand } = await import('../core/selfHealCommands.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let caseN = 0;
function world(opts: { slowRestartMs?: number } = {}) {
  const dir = path.join(root, `case-${++caseN}`);
  const store = new IssueStore(dir);
  const ledger = new HealthLedger();
  store.attachLedger(ledger);
  const runner = new RepairRunner({
    store, ledger, dir: path.join(dir, 'runs'),
    restart: async (l) => { if (opts.slowRestartMs) await new Promise((r) => setTimeout(r, opts.slowRestartMs)); return { ok: true, reason: `${l} restarted` }; },
    connected: () => true, speakProbe: () => {}, notify: () => {},
    timing: { pollMs: 5, reconnectMs: 100, probeMs: 100 },
  });
  const service = new SelfHealService({ store, runner, dir, notes: () => ({ searched: true, hits: [] }) });
  // Failures at a fixed time well before the real clock: a ledger success (real time) comes after them.
  const at = Date.parse('2026-11-01T10:00:00Z');
  const tool = (name: string, message: string, error?: unknown) =>
    store.recordOccurrence({ component: `tool:${name}`, tool: name, pipeline: 'tool_execution', message, at, ...(error ? { error } : {}) }).issue;
  return { dir, store, ledger, runner, service, tool };
}
const cli = { source: 'cli' as const, viaWake: true };

console.log('\n=== 1. A tool that works again closes its issues ===\n');
{
  const w = world();
  const a = w.tool('control_app', 'VERIFICATION_FAILED: notepad is in front');
  const t = w.tool('control_app', 'Error: TIMEOUT: Tool "control_app" ran past its 15 s budget');
  const other = w.tool('youtube_search', 'VERIFICATION_FAILED: the new tab did not finish loading within 15 seconds');
  const e = new TypeError("Cannot read properties of undefined (reading 'x')");
  const bug = w.tool('control_app', e.message, e);
  w.ledger.record('tool_execution', true, 'open_app ran');
  ok('1. another tool\'s success closes nothing', [a, t, other, bug].every((i) => w.store.get(i.issueId)!.status === 'OPEN'));
  w.ledger.record('tool_execution', true, 'control_app ran');
  const ra = w.store.get(a.issueId)!;
  ok('1. control_app ran again: its verification and time-out issues are resolved', ra.status === 'RESOLVED' && w.store.get(t.issueId)!.status === 'RESOLVED', `${ra.status} ${w.store.get(t.issueId)!.status}`);
  ok('1. …with that as the evidence', /control_app/.test(ra.verification?.evidence ?? '') && /ran successfully again/.test(ra.verification?.evidence ?? ''), ra.verification?.evidence);
  ok('1. a suspected code defect of the same tool stays open (it needs a check)', w.store.get(bug.issueId)!.status === 'OPEN', w.store.get(bug.issueId)!.status);
  ok('1. the other tool\'s issue stays open', w.store.get(other.issueId)!.status === 'OPEN');
  const back = w.tool('control_app', 'VERIFICATION_FAILED: notepad is in front');
  ok('1. the same failure again: reopened, counted as coming back', back.issueId === a.issueId && back.status === 'REOPENED' && back.recurrenceCount === 1, `${back.status} ${back.recurrenceCount}`);
}
{
  const w = world();
  const later = w.store.recordOccurrence({ component: 'tool:files', tool: 'files', pipeline: 'tool_execution', message: 'file not found: notes.txt', at: Date.now() + 60_000 }).issue;
  w.ledger.record('tool_execution', true, 'files ran');
  ok('1. a success from before the failure closes nothing', w.store.get(later.issueId)!.status === 'OPEN');
  const past = w.tool('files', 'file not found: notes.txt');
  w.ledger.record('tool_execution', true, 'files ran slowly but fine');
  ok('1. a success that does not name the tool the registry\'s way closes nothing', w.store.get(past.issueId)!.status === 'OPEN', w.store.get(past.issueId)!.status);
}

console.log('\n=== 2. self-heal close ===\n');
{
  const key = (t: string) => JSON.stringify(parseSelfHealCommand(t) ?? null);
  ok('2. `self-heal close <id> <id>` is understood', key('self-heal close iss-0123456789ab iss-abcdefabcdef') === JSON.stringify({ kind: 'close', ids: ['iss-0123456789ab', 'iss-abcdefabcdef'] }), key('self-heal close iss-0123456789ab iss-abcdefabcdef'));
  ok('2. without an id: the command list, nothing closed', /close/.test(handleSelfHealCommand('self-heal close', cli, world().service)!.text));

  const w = world();
  const a = w.tool('control_app', 'VERIFICATION_FAILED: notepad is in front');
  const b = w.tool('browser_state', 'Error: Chrome is not reachable for JARVIS on 127.0.0.1:9222');
  w.store.flush();
  const active = path.join(vault, 'JARVIS', '01 Active Errors');
  const closedDir = path.join(vault, 'JARVIS', '02 Resolved Errors');
  ok('(setup) both notes are in 01 Active Errors', fs.existsSync(path.join(active, `${a.issueId}.md`)) && fs.existsSync(path.join(active, `${b.issueId}.md`)));
  const r = handleSelfHealCommand(`self-heal close ${a.issueId} ${b.issueId} iss-000000000000`, cli, w.service)!;
  const ra = w.store.get(a.issueId)!;
  ok('2. both closed: CANCELLED, reason "closed by you", nothing deleted', ra.status === 'CANCELLED' && w.store.get(b.issueId)!.status === 'CANCELLED' && ra.history.some((h) => h.to === 'CANCELLED' && /closed by you/.test(h.reason)) && ra.recent.length === 1, ra.status);
  ok('2. the reply names what was closed and the unknown id', r.text.includes(a.issueId) && r.text.includes(b.issueId) && /iss-000000000000/.test(r.text) && /no issue/i.test(r.text), r.text);
  ok('2. closed issues leave the open list', !w.service.issues().issues.some((i) => i.issueId === a.issueId));
  const again = handleSelfHealCommand(`self-heal close ${a.issueId}`, cli, w.service)!;
  ok('2. closing it again: says it is already closed', /already closed/i.test(again.text), again.text);

  w.store.flush();
  const moved = path.join(closedDir, `${a.issueId}.md`);
  ok('3. its note moved to 02 Resolved Errors, headed "Closed"', fs.existsSync(moved) && !fs.existsSync(path.join(active, `${a.issueId}.md`)) && /^# Closed: /m.test(fs.readFileSync(moved, 'utf8')));

  const back = w.tool('control_app', 'VERIFICATION_FAILED: notepad is in front');
  w.store.flush();
  ok('2. it fails again: reopened', back.issueId === a.issueId && back.status === 'REOPENED', back.status);
  ok('3. …and its note is back in 01 Active Errors', fs.existsSync(path.join(active, `${a.issueId}.md`)) && !fs.existsSync(moved));
}
{
  const w = world();
  const x = w.tool('files', 'file not found: notes.txt');
  const heard = handleSelfHealCommand(`self-heal close ${x.issueId}`, { source: 'voice', viaWake: false }, w.service)!;
  ok('2. by voice from the follow-up window: nothing closed, it says to use "Jarvis"', w.store.get(x.issueId)!.status === 'OPEN' && /jarvis/i.test(heard.spoken), heard.spoken);
}
{
  const w = world({ slowRestartMs: 200 });
  const stt = w.store.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 1 (stt.py)' }).issue;
  const { settled } = w.runner.start('all', 'cli');
  const r = handleSelfHealCommand(`self-heal close ${stt.issueId}`, cli, w.service)!;
  ok('2. an issue a running repair is working on: refused, left as it is', w.store.get(stt.issueId)!.status !== 'CANCELLED' && /repair/i.test(r.text), r.text);
  await settled;
}
{
  // A note JARVIS did not write, where a closed issue's note would go: left alone, reported as a conflict.
  const w = world();
  const x = w.tool('files', 'file not found: report.txt');
  w.store.flush();
  fs.mkdirSync(path.join(vault, 'JARVIS', '02 Resolved Errors'), { recursive: true });
  const owner = path.join(vault, 'JARVIS', '02 Resolved Errors', `${x.issueId}.md`);
  fs.writeFileSync(owner, '# My own note\n');
  handleSelfHealCommand(`self-heal close ${x.issueId}`, cli, w.service);
  w.store.flush();
  ok('3. a note JARVIS did not write at that path is never changed', fs.readFileSync(owner, 'utf8') === '# My own note\n' && w.store.get(x.issueId)!.obsidian?.syncStatus === 'conflict', w.store.get(x.issueId)!.obsidian?.syncStatus);
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
