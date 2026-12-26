/**
 * tests/quietWarningsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS's own warnings do not disturb.
 *
 *   1. A warning waits until JARVIS is quiet. It used to be spoken into the
 *      middle of a reply. One that has waited more than five minutes is not
 *      spoken any more; the log and the window have it.
 *   2. The same warning is spoken once, also when a number in it changes
 *      ("Event loop lag 1234ms", "… 1250ms" were two warnings).
 *   3. One problem, one message: a voice service that is switched off, or
 *      that failed, was announced twice in different words.
 *
 * The real conversation bus; a stand-in for the voice.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-quiet-'));
for (const dir of ['memory', 'data', path.join('data', 'logs')]) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_VOICE_ALERT_LEVEL'];

const { alertManager } = await import('../self_healing/alertManager.js');
const { conversationBus } = await import('../core/conversationBus.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { selfHealingManager } = await import('../self_healing/selfHealingManager.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const tick = () => new Promise((r) => setTimeout(r, 20));
const said: string[] = [];
(nodeBridge as any).speakToClients = (t: string) => { said.push(t); };
const am = alertManager as any;
am._bridge = null;
const emitted: string[] = [];
alertManager.on('alert', (a: { message: string }) => emitted.push(a.message));
const realNow = Date.now;
let shift = 0;
Date.now = () => realNow() + shift;
const later = (minutes: number) => { shift += minutes * 60_000; };
const fresh = () => { said.length = 0; emitted.length = 0; later(120); };

console.log('\n=== Warnings do not disturb ===\n--- 1. Only when JARVIS is quiet ---');
alertManager.critical('vector_memory', 'service down', 'test');
await tick();
ok('JARVIS is quiet: spoken at once', said.length === 1 && /service down/.test(said[0]!), said.join(' | '));
fresh();
conversationBus.speakingStarted();
alertManager.critical('vector_memory', 'service down', 'test');
await tick();
ok('JARVIS is speaking: not spoken into it', said.length === 0, said.join(' | '));
ok('…but in the window and the log at once', emitted.length === 1);
alertManager.critical('brain_to_llm', 'no answer', 'test');
later(1);
alertManager.critical('brain_to_memory', 'could not save', 'test');
await tick();
conversationBus.speakingEnded();
await tick();
ok('when it is quiet again, the first one is spoken, not all at once', said.length === 1 && /service down/.test(said[0]!), said.join(' | '));
conversationBus.speakingStarted(); conversationBus.speakingEnded();
await tick();
ok('…and the next one after that', said.length === 2 && /could not save/.test(said[1]!), said.join(' | '));
fresh();
conversationBus.speakingStarted();
alertManager.critical('vector_memory', 'service down', 'test');
await tick();
later(6);
conversationBus.speakingEnded();
await tick();
ok('a warning that waited six minutes is not spoken any more', said.length === 0, said.join(' | '));

console.log('\n--- 2. Once ---');
fresh();
for (const ms of [1234, 1250, 2100, 1100]) { alertManager.critical('event_loop', `Event loop lag ${ms}ms (threshold: 1000ms)`, 'test'); await tick(); later(1); }
ok('four times with another number: one warning', said.length === 1 && emitted.length === 1, `${said.length} spoken, ${emitted.length} shown`);
later(5);
alertManager.critical('event_loop', 'Event loop lag 1300ms (threshold: 1000ms)', 'test');
await tick();
ok('still there after some minutes: shown again, not spoken again', emitted.length === 2 && said.length === 1, `${said.length} spoken, ${emitted.length} shown`);
later(61);
alertManager.critical('event_loop', 'Event loop lag 1300ms (threshold: 1000ms)', 'test');
await tick();
ok('an hour later: spoken again', said.length === 2, said.join(' | '));
fresh();
alertManager.critical('event_loop', 'Event loop lag 1300ms', 'test');
await tick(); later(1);
alertManager.critical('event_loop', 'Event loop is blocked', 'test');
await tick();
ok('another problem is another warning', said.length === 2, said.join(' | '));

console.log('\n--- 3. One problem, one message ---');
fresh();
const sh = selfHealingManager as any;
const entry = { name: 'TTS', script: 'tts.py', restarts: 0, restartTimes: [Date.now(), Date.now(), Date.now(), Date.now()] };
const allowed = sh.countRestart('TTS', entry);
await tick();
ok('a service is switched off: said once', allowed === false && said.length === 1 && /TTS module has failed repeatedly and has been disabled/.test(said[0]!), said.join(' | '));
ok('…and shown', emitted.length === 1 && /circuit-broken/.test(emitted[0]!), emitted.join(' | '));
fresh();
const { repairExecutor } = await import('../self_healing/repairExecutor.js');
(repairExecutor as any).execute = async () => ({ success: false });
await sh.handleFailure({ failure: { type: 'RuntimeCrash', module: 'STT', severity: 'critical', message: 'exit 1' } });
await tick();
ok('a service failed and JARVIS says what it does: said once', said.length === 1 && /am recovering from/.test(said[0]!), said.join(' | '));
ok('…and shown', emitted.length === 1, emitted.join(' | '));
fresh();
conversationBus.speakingStarted();
sh.countRestart('STT', { ...entry, name: 'STT', restartTimes: [Date.now(), Date.now(), Date.now(), Date.now()] });
await tick();
ok('these wait for quiet too', said.length === 0, said.join(' | '));
conversationBus.speakingEnded();
await tick();
ok('…and are spoken then', said.length === 1, said.join(' | '));
process.env['JARVIS_VOICE_ALERT_LEVEL'] = 'off';
fresh();
alertManager.critical('vector_memory', 'service down', 'test');
await tick();
ok('JARVIS_VOICE_ALERT_LEVEL=off is respected', said.length === 0 && emitted.length === 1, said.join(' | '));

Date.now = realNow;
console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
