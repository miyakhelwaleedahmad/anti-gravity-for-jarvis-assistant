/**
 * tests/selfHealFalseAlarmTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Fix A (owner-approved 2026-12-09): two false alarms seen in the owner's
 * issue list on 2026-12-09 (self_healing/selfHealingManager.ts, how a Python
 * service's output and exit are read).
 *
 *   1. Ctrl+C in JARVIS's window reaches every service in it, and on Windows
 *      they end with 3221225786 (STATUS_CONTROL_C_EXIT, 0xC000013A; also
 *      written -1073741510) before JARVIS's own shutdown runs. That is not a
 *      crash: it is not recorded as an issue and the service is not restarted.
 *      (Vision was recorded as failing 5 times this way.)
 *   2. A service repeating the text it is about to say is not an error:
 *      tts.py logs "Queued: …" and "Speaking: …" with the sentence itself,
 *      and "Queued: Failed to enable full control" was recorded as a TTS
 *      failure.
 *   3. Real errors are still recorded: a traceback, an "ERROR:" line, a
 *      "failed to" line that is not quoted speech, also in the same chunk as a
 *      quoted line; any other non-zero exit is still recorded and restarted;
 *      a stop JARVIS asked for is still not a failure.
 *
 * A stand-in process; no Python is started.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { EventEmitter } from 'events';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-false-alarm-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];

const { selfHealingManager } = await import('../self_healing/selfHealingManager.js');
const { issueStore } = await import('../core/issueStore.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const mgr = selfHealingManager as any;
const restarts: string[] = [];
mgr.scheduleRestart = (label: string) => { restarts.push(label); };
mgr.handleFailure = async () => { /* recovery actions are not part of this test */ };

/** A stand-in for a spawned Python service, watched the way the manager watches a real one. */
function service(label: string): any {
  const p: any = new EventEmitter();
  p.stdout = new EventEmitter();
  p.stderr = new EventEmitter();
  p.pid = 4242;
  ok(`(setup) the manager has watchProcess() for ${label}`, typeof mgr.watchProcess === 'function');
  mgr.watchProcess?.(label, p);
  return p;
}
const issues = () => issueStore.all().map((i) => `${i.component}: ${i.summary}`);
const quiet = <T>(fn: () => T): T => {
  const [w, e, l] = [process.stderr.write, console.error, console.log];
  (process.stderr as any).write = () => true;
  console.error = () => {};
  console.log = () => {};
  try { return fn(); } finally { (process.stderr as any).write = w; console.error = e; console.log = l; }
};

console.log('\n=== 1. Ctrl+C is not a crash ===\n');
{
  const tts = service('Vision');
  quiet(() => tts.emit('exit', 3221225786));
  ok('1. exit code 3221225786 (Ctrl+C): no issue recorded', issues().length === 0, JSON.stringify(issues()));
  ok('1. …and not restarted', restarts.length === 0, restarts.join());
  const again = service('Vision');
  quiet(() => again.emit('exit', -1073741510));
  ok('1. the same code written as -1073741510: no issue, no restart', issues().length === 0 && restarts.length === 0, JSON.stringify(issues()));
}

console.log('\n=== 2. Quoted speech is not an error ===\n');
{
  const tts = service('TTS');
  quiet(() => {
    tts.stderr.emit('data', Buffer.from('[TTS] Queued: Failed to enable full control,…\n'));
    tts.stderr.emit('data', Buffer.from('[TTS] Speaking: Error: the file was not found, sir. I failed to open it.\n'));
  });
  ok('2. "Queued: Failed to …" and "Speaking: Error: …": no issue recorded', issues().length === 0, JSON.stringify(issues()));
}

console.log('\n=== 3. Real errors are still recorded ===\n');
{
  const tts = service('TTS');
  quiet(() => tts.stderr.emit('data', Buffer.from('[TTS] Queued: all good…\nTraceback (most recent call last):\n  File "voice/tts.py", line 10, in speak\nRuntimeError: audio device lost\n')));
  issueStore.flush();
  ok('3. a traceback in the same chunk as a quoted line: recorded', issues().some((i) => /service:tts/.test(i) && /RuntimeError|audio device lost|Traceback/.test(i)), JSON.stringify(issues()));
  const n = issues().length;
  quiet(() => tts.stderr.emit('data', Buffer.from('[TTS] ERROR: edge-tts failed to connect to the speech service\n')));
  ok('3. an "ERROR:" line that is not quoted speech: recorded', issues().length === n + 1, JSON.stringify(issues()));
  const stt = service('STT');
  quiet(() => stt.emit('exit', 1));
  ok('3. any other non-zero exit: recorded and restarted', issues().some((i) => /service:stt/.test(i) && /exited with code 1/.test(i)) && restarts.join() === 'STT', `${JSON.stringify(issues())} ${restarts.join()}`);
  const before = issues().length;
  const w = service('WakeWord');
  mgr.intendedStops.add(w);
  quiet(() => w.emit('exit', 1));
  ok('3. a stop JARVIS asked for: not recorded, not restarted', issues().length === before && restarts.join() === 'STT');
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
