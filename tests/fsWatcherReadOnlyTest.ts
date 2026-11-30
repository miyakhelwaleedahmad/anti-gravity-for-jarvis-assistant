/**
 * tests/fsWatcherReadOnlyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-11-30: on the first start of the morning the file watcher
 * reported "Change detected" for voice/tts.py and voice/stt.py and restarted
 * both services, though no file had changed. On Windows, fs.watch also
 * reports a file's last-access time changing, which happens when a service
 * opens its own script to run it. Run record:
 * ai_workflows/runs/2026-11-30_watcher-read-not-change/.
 *
 *   1. an event for a file not modified since the start: no restart
 *   2. a file modified after the start: one restart
 *   3. another event with no new modification: no second restart
 *   4. modified again: restarted again
 *
 * The watcher's event handler is called directly (Linux does not report
 * reads); restarts are recorded by a stand-in scheduleRestart().
 */
import fs from 'fs';
import os from 'os';
import path from 'path';

const { FSWatcher } = await import('../self_healing/fsWatcher.js');
const { selfHealingManager } = await import('../self_healing/selfHealingManager.js');
const { conversationBus } = await import('../core/conversationBus.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const base = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-fswatch-'));
fs.mkdirSync(path.join(base, 'voice'));
const sttPath = path.join(base, 'voice', 'stt.py');
fs.writeFileSync(sttPath, 'print("stt")\n');

const restarts: string[] = [];
const shm = selfHealingManager as any;
shm.getManagedProcesses = () => new Map([['STT', { script: 'stt.py', proc: {} }]]);
shm.scheduleRestart = (label: string) => { restarts.push(label); };

const watcher = new FSWatcher() as any;
watcher.start(base);
const startTime: number = watcher.START_TIME;
const setMtime = (ms: number) => fs.utimesSync(sttPath, new Date(ms), new Date(ms));

console.log('\n=== File watcher: a file that was only read is not a change ===\n');
ok('JARVIS is idle (the watcher acts at once)', conversationBus.isIdle);

console.log('--- 1. Opened, not changed since the start ---');
setMtime(startTime - 60_000);
watcher.handleFileChange('voice/stt.py');
ok('1. no restart', restarts.length === 0, `restarts=${restarts.join(',')}`);

console.log('\n--- 2. Changed after the start ---');
setMtime(Date.now() + 1_000);
watcher.handleFileChange('voice/stt.py');
ok('2. STT restarted once', restarts.length === 1 && restarts[0] === 'STT', `restarts=${restarts.join(',')}`);

console.log('\n--- 3. Another event, no new change ---');
watcher.handleFileChange('voice/stt.py');
ok('3. no second restart', restarts.length === 1, `restarts=${restarts.join(',')}`);

console.log('\n--- 4. Changed again ---');
setMtime(Date.now() + 5_000);
watcher.handleFileChange('voice/stt.py');
ok('4. restarted again', restarts.length === 2, `restarts=${restarts.join(',')}`);

watcher.stop();
fs.rmSync(base, { recursive: true, force: true });
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
