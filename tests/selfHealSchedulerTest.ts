/**
 * tests/selfHealSchedulerTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 4 step 4 (owner-approved 2026-12-08, the one startup line in jarvis.ts
 * included): idle healing and during-conversation healing
 * (core/selfHealScheduler.ts).
 *
 *   1. both modes off (the default): nothing runs, however long JARVIS is idle
 *   2. idle healing: only after 3 minutes without conversation or speech
 *      (JARVIS_SELFHEAL_IDLE_MIN), at most once every 30 minutes
 *      (JARVIS_SELFHEAL_IDLE_GAP_MIN), and only for an error that is new or
 *      changed since it was last investigated; a failure that cannot be
 *      repaired at runtime is investigated, nothing is restarted
 *   3. talking stops an idle repair: the restart under way finishes, nothing
 *      new starts, and idle healing waits for 3 quiet minutes again
 *   4. conversation healing: while the owner talks, a new error is
 *      investigated at once (non-disruptive) and its restart is queued, not
 *      run; it runs once the owner has been quiet for a minute; a queued
 *      error that was fixed meanwhile is dropped; switching the mode off drops
 *      the queue; "self-heal now" runs at once and empties it
 *   5. code is never changed: a code defect is only investigated
 *   6. status shows the modes, the queue and whether the scheduler runs;
 *      switching a mode on says what it will do
 *   7. jarvis.ts starts the scheduler next to the issue recording
 *
 * Stand-in store, runner restarts, conversation bus and clock; no process.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { EventEmitter } from 'events';
import { fileURLToPath } from 'url';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-self-heal-scheduler-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
for (const k of ['JARVIS_SELFHEAL_IDLE_MIN', 'JARVIS_SELFHEAL_IDLE_GAP_MIN', 'JARVIS_REPAIR_RECURRENCE_LIMIT']) delete process.env[k];

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const { IssueStore } = await import('../core/issueStore.js');
const { HealthLedger } = await import('../monitoring/healthLedger.js');
const { RepairRunner } = await import('../core/repairRun.js');
const { SelfHealService } = await import('../core/selfHealService.js');
const { handleSelfHealCommand } = await import('../core/selfHealCommands.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let sched: typeof import('../core/selfHealScheduler.js') | undefined;
try { sched = await import('../core/selfHealScheduler.js'); }
catch (err) { ok('(setup) core/selfHealScheduler.ts exists', false, (err as Error).message.slice(0, 100)); }

const SEC = 1000;
const MIN = 60 * SEC;

/** A stand-in conversation bus: the events and isIdle of core/conversationBus.ts. */
class Bus extends EventEmitter {
  active = false;
  speaking = false;
  get isIdle() { return !this.active && !this.speaking; }
  talk() { this.active = true; this.emit('conversation:start'); }
  done() { this.active = false; this.emit('conversation:end'); this.emit('idle'); }
}

let caseN = 0;
function world(opts: { slowRestartMs?: number } = {}) {
  const dir = path.join(root, `case-${++caseN}`);
  let clock = Date.parse('2026-11-01T20:00:00Z');   // before the real clock: a ledger success (real time) comes after it
  const now = () => clock;
  const store = new IssueStore(dir);
  const ledger = new HealthLedger();
  store.attachLedger(ledger);
  const restarts: string[] = [];
  const runner = new RepairRunner({
    store, ledger, dir: path.join(dir, 'runs'),
    restart: async (l) => {
      restarts.push(l);
      if (opts.slowRestartMs) await new Promise((r) => setTimeout(r, opts.slowRestartMs));
      return { ok: true, reason: `${l} restarted` };
    },
    connected: () => true,
    speakProbe: () => {},
    notify: () => {},
    timing: { pollMs: 5, reconnectMs: 100, probeMs: 100 },
  });
  const service = new SelfHealService({ store, runner, dir, now, notes: () => ({ searched: true, hits: [] }) });
  const bus = new Bus();
  const s = new sched!.SelfHealScheduler({ service, store, runner, bus, now, log: () => {} });
  s.start();
  return {
    dir, store, ledger, runner, restarts, service, bus, s,
    advance: (ms: number) => { clock += ms; },
    settle: async () => { for (let i = 0; i < 200 && runner.active(); i++) await new Promise((r) => setTimeout(r, 10)); },
    sttFails: (code = 1) => store.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: `Process exited with code ${code} (stt.py)`, at: clock }).issue,
  };
}
const analyzed = (w: ReturnType<typeof world>, id: string) => typeof (w.store.get(id)!.diagnosis as any).analyzedAt === 'string';

if (sched) {
  console.log('\n=== 1. Both modes off: nothing runs ===\n');
  {
    const w = world();
    const i = w.sttFails();
    w.advance(5 * 60 * MIN);
    const did = await w.s.tick();
    await w.settle();
    ok('1. idle for five hours with an open error, both modes off: nothing restarted or investigated', w.restarts.length === 0 && !analyzed(w, i.issueId) && did === 'nothing', `${did} ${w.restarts.join()}`);
    w.s.stop();
  }

  console.log('\n=== 2. Idle healing ===\n');
  {
    const w = world();
    w.service.setMode('idle', true);
    const i = w.sttFails();
    w.advance(2 * MIN + 50 * SEC);
    ok('2. idle for under 3 minutes: nothing yet', await w.s.tick() === 'nothing' && w.restarts.length === 0);
    w.advance(15 * SEC);
    const did = await w.s.tick();
    await w.settle();
    ok('2. after 3 quiet minutes: investigated and repaired (one restart)', did === 'ran-idle' && w.restarts.join() === 'STT' && analyzed(w, i.issueId), `${did} ${w.restarts.join()}`);
    w.advance(5 * MIN);
    ok('2. the same error, unchanged, is not repaired again', await w.s.tick() === 'nothing' && w.restarts.length === 1);
    w.ledger.record('stt_to_brain', true, 'a transcript was produced');
    w.sttFails(2);
    w.advance(5 * MIN);
    ok('2. it fails again 10 minutes later: not before 30 minutes have passed', await w.s.tick() === 'nothing' && w.restarts.length === 1);
    w.advance(21 * MIN);
    const again = await w.s.tick();
    await w.settle();
    ok('2. …31 minutes after the last idle repair: repaired again', again === 'ran-idle' && w.restarts.length === 2, `${again} ${w.restarts.join()}`);
    w.advance(31 * MIN);
    ok('2. another 31 minutes with no new failure: nothing (an unchanged error is not repaired again)', await w.s.tick() === 'nothing' && w.restarts.length === 2);
    w.s.stop();
  }
  {
    const w = world();
    w.service.setMode('idle', true);
    const llm = w.store.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com' }).issue;
    w.advance(4 * MIN);
    const did = await w.s.tick();
    ok('2. an outside-service failure while idle: investigated, no repair run, nothing restarted', did === 'investigated' && analyzed(w, llm.issueId) && w.restarts.length === 0 && w.runner.latest() === undefined, did);
    w.s.stop();
  }
  {
    process.env['JARVIS_SELFHEAL_IDLE_MIN'] = '10';
    const w = world();
    w.service.setMode('idle', true);
    w.sttFails();
    w.advance(5 * MIN);
    ok('2. JARVIS_SELFHEAL_IDLE_MIN=10: nothing after 5 quiet minutes', await w.s.tick() === 'nothing');
    w.advance(6 * MIN);
    ok('2. …repaired after 11', await w.s.tick() === 'ran-idle');
    await w.settle();
    w.s.stop();
    process.env['JARVIS_SELFHEAL_IDLE_MIN'] = 'soon';
    const v = world();
    v.service.setMode('idle', true);
    v.sttFails();
    v.advance(3 * MIN + SEC);
    ok('2. a value that is not a number keeps 3 minutes', await v.s.tick() === 'ran-idle');
    await v.settle();
    v.s.stop();
    delete process.env['JARVIS_SELFHEAL_IDLE_MIN'];
  }

  console.log('\n=== 3. Talking stops an idle repair ===\n');
  {
    const w = world({ slowRestartMs: 150 });
    w.service.setMode('idle', true);
    w.sttFails();
    w.store.recordOccurrence({ component: 'service:tts', pipeline: 'brain_to_tts', message: 'Process exited with code 1 (tts.py)' });
    w.advance(4 * MIN);
    const did = await w.s.tick();
    ok('3. (setup) an idle repair of two services started', did === 'ran-idle' && !!w.runner.active());
    await new Promise((r) => setTimeout(r, 30));
    w.bus.talk();
    await w.settle();
    const run = w.runner.latest()!;
    ok('3. the owner speaks: the restart under way finishes, the next does not start', w.restarts.length === 1 && run.status === 'CANCELLED', `${w.restarts.join()} ${run.status}`);
    w.bus.done();
    w.advance(2 * MIN);
    ok('3. idle healing waits for 3 quiet minutes again', await w.s.tick() === 'nothing');
    w.s.stop();
  }

  console.log('\n=== 4. Conversation healing ===\n');
  {
    const w = world();
    w.service.setMode('conversation', true);
    w.bus.talk();
    const i = w.sttFails();
    const did = await w.s.tick();
    ok('4. while talking, a new error is investigated at once', analyzed(w, i.issueId), did);
    ok('4. …and its restart is queued, not run', did === 'queued' && w.restarts.length === 0 && w.s.queued().some((q) => q.issueId === i.issueId), `${did} ${JSON.stringify(w.s.queued())}`);
    const st = handleSelfHealCommand('self-heal status', { source: 'cli', viaWake: true }, w.service)!;
    ok('6. status shows the queue', /queued until you finish: 1/i.test(st.text) && st.text.includes(i.issueId), st.text);
    w.advance(5 * MIN);
    ok('4. still talking five minutes later: still not run', await w.s.tick() === 'nothing' && w.restarts.length === 0);
    w.bus.done();
    w.advance(30 * SEC);
    ok('4. quiet for 30 seconds: still waiting', await w.s.tick() === 'nothing' && w.restarts.length === 0);
    w.advance(31 * SEC);
    const ran = await w.s.tick();
    await w.settle();
    ok('4. quiet for a minute: the queued restart runs, once, and the queue is empty', ran === 'ran-queue' && w.restarts.join() === 'STT' && w.s.queued().length === 0, `${ran} ${w.restarts.join()}`);
    w.s.stop();
  }
  {
    const w = world();
    w.service.setMode('conversation', true);
    w.bus.talk();
    w.sttFails();
    await w.s.tick();
    w.ledger.record('stt_to_brain', true, 'a transcript was produced');
    w.bus.done();
    w.advance(2 * MIN);
    const did = await w.s.tick();
    ok('4. a queued error fixed meanwhile is dropped: no repair run, nothing restarted', did !== 'ran-queue' && w.runner.latest() === undefined && w.restarts.length === 0 && w.s.queued().length === 0, did);
    w.s.stop();
  }
  {
    const w = world();
    w.bus.talk();
    const i = w.sttFails();
    const did = await w.s.tick();
    ok('4. conversation healing off: nothing investigated or queued while talking', did === 'nothing' && !analyzed(w, i.issueId) && w.s.queued().length === 0, did);
    w.service.setMode('conversation', true);
    await w.s.tick();
    ok('(setup) switched on: queued', w.s.queued().length === 1);
    w.service.setMode('conversation', false);
    w.bus.done();
    w.advance(2 * MIN);
    await w.s.tick();
    await w.settle();
    ok('4. switching it off drops the queue: nothing restarted', w.s.queued().length === 0 && w.restarts.length === 0, `${w.s.queued().length} ${w.restarts.join()}`);
    w.s.stop();
  }
  {
    // Switched off in the settings file itself (not through the command): the queue goes too.
    const w = world();
    w.service.setMode('conversation', true);
    w.bus.talk();
    w.sttFails();
    await w.s.tick();
    fs.writeFileSync(w.service.settingsPath(), JSON.stringify({ schemaVersion: 1, idle: false, conversation: false, changes: [] }));
    w.bus.done();
    w.advance(2 * MIN);
    await w.s.tick();
    ok('4. switched off in the settings file: the queue is dropped, nothing restarted', w.s.queued().length === 0 && w.restarts.length === 0, `${w.s.queued().length} ${w.restarts.join()}`);
    w.s.stop();
  }
  {
    const w = world();
    w.service.setMode('conversation', true);
    w.bus.talk();
    w.sttFails();
    await w.s.tick();
    const r = handleSelfHealCommand('self-heal now', { source: 'cli', viaWake: true }, w.service)!;
    await r.settled;
    ok('4. "self-heal now" while talking runs at once and empties the queue', w.restarts.join() === 'STT' && w.s.queued().length === 0, `${w.restarts.join()} ${w.s.queued().length}`);
    w.s.stop();
  }
  {
    const w = world({ slowRestartMs: 150 });
    w.service.setMode('idle', true);
    w.sttFails();
    const manual = w.service.healNow('all', 'cli');
    // A new failure arrives while the manual repair is still running.
    w.store.recordOccurrence({ component: 'service:tts', pipeline: 'brain_to_tts', message: 'Process exited with code 1 (tts.py)' });
    w.advance(4 * MIN);
    const did = await w.s.tick();
    ok('4. a repair already running (manual), and a new failure: the scheduler starts nothing', did === 'nothing' && !!w.runner.active(), did);
    await manual.settled;
    w.s.stop();
  }

  console.log('\n=== 5. Code is never changed ===\n');
  {
    const w = world();
    w.service.setMode('idle', true);
    w.service.setMode('conversation', true);
    const e = new TypeError("Cannot read properties of undefined (reading 'steps')");
    const bug = w.store.recordOccurrence({ component: 'tool:goal', message: e.message, error: e }).issue;
    w.bus.talk();
    ok('5. a code defect while talking: investigated, not queued', await w.s.tick() === 'investigated' && analyzed(w, bug.issueId) && w.s.queued().length === 0);
    w.bus.done();
    w.advance(4 * MIN);
    await w.s.tick();
    await w.settle();
    ok('5. …and while idle: no restart, no repair run, no code change proposed', w.restarts.length === 0 && w.runner.latest() === undefined && !fs.existsSync(path.join(w.dir, 'code-repairs')), w.runner.latest()?.status ?? 'no run');
    w.s.stop();
  }

  console.log('\n=== 6. Status and the mode switches ===\n');
  {
    const w = world();
    const on = w.service.setMode('idle', true);
    ok('6. switching idle healing on says what it will do', /3 minutes/.test(on.text) && /30 minutes/.test(on.text) && /speak|talk/i.test(on.text) && !/not built/i.test(on.text), on.text);
    const conv = w.service.setMode('conversation', true);
    ok('6. switching conversation healing on says it queues repairs until you finish', /queue/i.test(conv.text) && /finish/i.test(conv.text) && !/not built/i.test(conv.text), conv.text);
    const st = w.service.status();
    ok('6. status: both on, the scheduler running, nothing queued', /idle healing: on/i.test(st.text) && /conversation healing: on/i.test(st.text) && !/not built/i.test(st.text) && /queued until you finish: 0/i.test(st.text), st.text);
    w.s.stop();
    ok('6. with the scheduler stopped, status says the modes are not acting', /not running/i.test(w.service.status().text), w.service.status().text);
  }

  console.log('\n=== 7. jarvis.ts starts it ===\n');
  {
    const main = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
    const rec = main.indexOf('startIssueRecording(healthLedger);');
    const start = main.indexOf('startSelfHealScheduler()');
    ok('7. jarvis.ts starts the scheduler after the issue recording', rec > 0 && start > rec && start - rec < 1500, `${rec} ${start}`);
  }
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
