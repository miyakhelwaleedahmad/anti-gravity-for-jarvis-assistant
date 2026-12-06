/**
 * tests/voiceApprovalListenTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Answering an approval by voice through the real microphone path (owner's
 * PC, 2026-12-05 and 2026-12-06).
 *
 * The wake-word listener forwards speech without "Jarvis" only in a follow-up
 * window, and JARVIS opened one only when idle. While a request waits for its
 * approval JARVIS is not idle: "approve" was heard three times and dropped,
 * and the request timed out. "approved Jarvis" and "Jarvis, approve" were
 * worse: any wake word while JARVIS is busy interrupts it, so the task was
 * stopped and the approval cancelled.
 *
 * tests/voiceApprovalTest.ts feeds answers straight to the gate; this one
 * checks what was missing between the microphone and the gate:
 *   1. When JARVIS has finished asking, the gate tells its listeners the
 *      answer window, and the wake-word listener is asked to forward speech
 *      without the wake word until it ends.
 *   2. The window is known while it is open, and not before (while asking)
 *      or after (answered).
 *   3. A wake word in the window is the start of the answer, not an
 *      interruption: with words after it, they go to the gate; alone, STT
 *      listens for the answer. Outside a window it is an interruption, as
 *      before.
 *   4. "approve" then approves.
 *   5. jarvis.ts does both (its handlers run only inside the app, so the
 *      source is checked).
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-voice-approval-listen-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

const { approvalGate } = await import('../security/approvalGate.js');
const { buildApprovalRequest } = await import('../security/approvalRequest.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { answerListenSeconds, wakeWordDuringApproval } = await import('../core/voiceApprovalListen.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// The speaker: the question plays for 300 ms.
(nodeBridge as any).speakToClients = () => {
  nodeBridge.ttsStartedMs = Date.now();
  setTimeout(() => { nodeBridge.ttsEndedMs = Date.now(); }, 300);
};

// What jarvis.ts does when the window opens (the same call, recorded here).
const windows: { from: number; until: number }[] = [];
const sent: { role: string; msg: any }[] = [];
approvalGate.onVoiceAnswerWindow((w) => {
  windows.push(w);
  sent.push({ role: 'wakeword', msg: { type: 'command', payload: { action: 'context_active', duration: answerListenSeconds(w) } } });
});

console.log('\n=== Answering an approval by voice through the microphone path ===\n');

const request = buildApprovalRequest({ tool: 'save_relation', title: 'Keep in long-term memory', target: '"User IS vegetarian"', request: 'remember that I am vegetarian', risk: 1, source: 'voice' });
const asked = approvalGate.requestApproval(request);

// While JARVIS is still asking: no window, and a wake word is an interruption as before.
await sleep(100);
ok('2. while JARVIS is still asking, no answer window is open', approvalGate.voiceAnswerWindow() === undefined && windows.length === 0);
let listened = 0;
const deps = { window: () => approvalGate.voiceAnswerWindow(), startListening: () => { listened++; }, log: () => {} };
ok('3. a wake word while JARVIS is still asking is not taken as an answer', !wakeWordDuringApproval(false, deps));

// JARVIS has finished asking.
for (let i = 0; i < 100 && windows.length === 0; i++) await sleep(20);
const w = windows[0];
ok('1. when JARVIS has finished asking, the answer window is announced', !!w && w.until > w.from, JSON.stringify(w));
ok('1. …and the wake-word listener is asked to forward speech without "Jarvis" until it ends',
  sent.length === 1 && sent[0]!.msg.payload.action === 'context_active' && sent[0]!.msg.payload.duration >= 20 && sent[0]!.msg.payload.duration <= 22, JSON.stringify(sent));
ok('2. the window is known while it is open', JSON.stringify(approvalGate.voiceAnswerWindow()) === JSON.stringify(w));

ok('3. "Jarvis, approve" in the window: the words go to the approval, no interruption', wakeWordDuringApproval(true, deps) && listened === 0);
ok('3. "Jarvis" alone in the window: STT listens for the answer, no interruption', wakeWordDuringApproval(false, deps) && listened === 1);

await sleep(350);   // past the echo tail
ok('4. "approve" is taken as the answer', approvalGate.offerVoiceAnswer('approve'));
ok('4. …and approves', (await asked) === true);
ok('2. after the answer no window is open', approvalGate.voiceAnswerWindow() === undefined);
ok('3. after the answer a wake word is an interruption again', !wakeWordDuringApproval(false, deps));

// The window itself: from when listening starts to the end of the answer time.
ok('1. the listening time covers the rest of the window (rounded up)', answerListenSeconds({ from: 1_000, until: 21_000 }, 1_000) === 20 && answerListenSeconds({ from: 1_000, until: 21_000 }, 11_500) === 10 && answerListenSeconds({ from: 5_000, until: 25_000 }, 1_000) === 20);

// 5. jarvis.ts uses both (it only runs inside the app, so its source is checked).
const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const main = fs.readFileSync(path.join(repoRoot, 'jarvis.ts'), 'utf8');
const wakeHandler = main.slice(main.indexOf("nodeBridge.on('wake_word'"));
ok('5. jarvis.ts asks the wake-word listener to forward speech when the answer window opens',
  /approvalGate\.onVoiceAnswerWindow\([\s\S]{0,400}context_active[\s\S]{0,40}answerListenSeconds|approvalGate\.onVoiceAnswerWindow\([\s\S]{0,300}answerListenSeconds[\s\S]{0,300}context_active/.test(main));
ok('5. jarvis.ts checks for an approval before treating a wake word as an interruption',
  wakeHandler.indexOf('wakeWordDuringApproval(') > 0 && wakeHandler.indexOf('wakeWordDuringApproval(') < wakeHandler.indexOf('accepted as barge-in'));

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
