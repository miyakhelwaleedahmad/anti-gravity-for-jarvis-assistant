/**
 * tests/voiceApprovalTimingTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-24: two facts to save, two approvals, neither given.
 *
 *  - The online voice failed twice, so the first question was heard 11 s after
 *    it was asked. The gate had stopped waiting for it at 10 s and started the
 *    20 s for the answer, which ended 8 s after the question did.
 *  - "Jarvis approved approved approved Jarvis approve" was heard as JARVIS
 *    began the second question. A wake word while JARVIS is busy interrupts it:
 *    the request was stopped and the approval cancelled. With "Jarvis" in the
 *    middle, the words were not read as an answer either.
 *
 *   1. a question said late: the answer time starts again when it has been
 *      said; "approve" then approves, not before
 *   2. nothing is ever said: the answer time ends as before
 *   3. a question that starts late and never ends: the wait is bounded
 *   4. "approve" while JARVIS is still asking: it approves nothing and stops
 *      nothing; any other words interrupt as before
 *   5. "Jarvis" between the words of an answer
 *   6. jarvis.ts uses it (its handlers run only inside the app: the source)
 *   7. "approve" said once more after the yes: it stops nothing (owner's PC,
 *      2026-12-28: "approve Jarvis" two seconds later stopped the camera)
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-approval-timing-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

const { approvalGate } = await import('../security/approvalGate.js');
const { buildApprovalRequest, classifyVoiceAnswer } = await import('../security/approvalRequest.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const listen = await import('../core/voiceApprovalListen.js') as Record<string, any>;
approvalGate.attachConsole();

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const gate = approvalGate as any;
const request = () => buildApprovalRequest({ tool: 'save_relation', title: 'Keep in long-term memory', target: '"User LOVES Red"', request: 'i love red', risk: 1, source: 'voice' });
const windows: { from: number; until: number }[] = [];
approvalGate.onVoiceAnswerWindow((w) => { windows.push(w); });
/** A speaker that needs `startMs` to begin and speaks for `playMs` (undefined: never starts / never ends). */
const speaker = (startMs?: number, playMs?: number) => {
  (nodeBridge as any).speakToClients = () => {
    if (startMs === undefined) return;
    setTimeout(() => {
      nodeBridge.ttsStartedMs = Date.now();
      if (playMs !== undefined) setTimeout(() => { nodeBridge.ttsEndedMs = Date.now(); }, playMs);
    }, startMs);
  };
};
const quiet = () => { nodeBridge.ttsStartedMs = 0; nodeBridge.ttsEndedMs = 0; windows.length = 0; };
const state = async (p: Promise<boolean>) => Promise.race([p.then((v) => (v ? 'approved' : 'denied')), sleep(0).then(() => 'open')]);

console.log('\n=== When an answer counts ===\n');
console.log('--- 1. A question said late ---');
{
  quiet(); speaker(10_600, 2_500);
  const asked = approvalGate.requestApproval(request(), '', '', '', 'voice', 1);
  await sleep(11_000);
  ok('1. while it is being said: "approve" approves nothing', approvalGate.offerVoiceAnswer('approve') === false && await state(asked) === 'open', await state(asked));
  await sleep(1_300);   // the old answer time (1 s from 10 s on) is over, the question is still being said
  ok('1. the answer time does not run out while it is being said', await state(asked) === 'open', await state(asked));
  for (let i = 0; i < 100 && !(nodeBridge.ttsEndedMs > nodeBridge.ttsStartedMs); i++) await sleep(20);
  await sleep(450);
  ok('1. the listener is told the new answer time', windows.length === 2 && windows[1]!.from >= nodeBridge.ttsEndedMs, `${windows.length} window(s)`);
  const taken = approvalGate.offerVoiceAnswer('approve');
  ok('1. "approve" after the question approves', taken && await asked === true, String(taken));
}

console.log('\n--- 2 and 3. No question, or one that never ends ---');
{
  quiet(); speaker();
  const t0 = Date.now();
  const none = await approvalGate.requestApproval(request(), '', '', '', 'voice', 1);
  const took = Date.now() - t0;
  ok('2. nothing is said: denied when the answer time ends', none === false && took > 10_500 && took < 13_000, `${took} ms`);

  quiet(); speaker(10_300);
  const realNow = Date.now;
  const asked = approvalGate.requestApproval(request(), '', '', '', 'voice', 1);
  await sleep(11_800);
  ok('3. it started and has not ended: still open', await state(asked) === 'open', await state(asked));
  Date.now = () => realNow() + 90_000;
  const late = await Promise.race([asked.then((v) => (v ? 'approved' : 'denied')), sleep(4_000).then(() => 'open')]);
  Date.now = realNow;
  ok('3. after 90 s the wait ends, and no answer denies', late === 'denied', late);
}

console.log('\n--- 4. Words heard while JARVIS is still asking ---');
{
  const wake = listen['wakeWordWhileAsking'] as ((hasCommand: boolean, asking: boolean, log: (m: string) => void) => boolean) | undefined;
  const early = listen['earlyApproval'] as ((text: string) => boolean) | undefined;
  quiet(); speaker(50, 600);
  const asked = approvalGate.requestApproval(request(), '', '', '', 'voice', 2);
  await sleep(250);
  const asking = gate.stillAsking?.();
  ok('4. the gate says that JARVIS is still asking', asking === true, String(asking));
  ok('4. "Jarvis …" then waits for its words instead of interrupting', wake?.(true, asking, () => {}) === true);
  ok('4. "Jarvis" alone interrupts, as before', wake?.(false, asking, () => {}) === false);
  ok('4. no approval being asked: interrupts, as before', wake?.(true, false, () => {}) === false);
  ok('4. approval words are told apart from others', early?.('Jarvis approved approved approved Jarvis approve') === true && early?.('yes') === true
    && early?.('stop') === false && early?.('cancel') === false && early?.('open youtube') === false);
  ok('4. they approve nothing', approvalGate.offerVoiceAnswer('approved approved approved Jarvis approve') === false && await state(asked) === 'open');
  await sleep(1_100);
  ok('4. after the question: no longer asking', gate.stillAsking?.() === false);
  ok('4. …and "approve" approves', approvalGate.offerVoiceAnswer('approve') && await asked === true);
  ok('4. answered: not asking', gate.stillAsking?.() === false);
}

console.log('\n--- 5. "Jarvis" between the words ---');
for (const [text, want] of [
  ['approved approved approved Jarvis approve', 'approve'], ['Jarvis approved approved approved Jarvis approve', 'approve'], ['yes Jarvis yes', 'approve'],
  ['hey Jarvis approve', 'approve'], ['no Jarvis', 'deny'], ['Jarvis cancel Jarvis', 'deny'],
  ['approve Jarvis cancel', 'other'], ['Jarvis approved date', 'other'], ['Jarvis', 'other'], ['Jarvis open youtube', 'other'], ['do not approve Jarvis', 'other'],
] as const) ok(`5. "${text}" → ${want}`, classifyVoiceAnswer(text) === want, classifyVoiceAnswer(text));

console.log('\n--- 6. jarvis.ts ---');
{
  const main = fs.readFileSync(path.join(path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'), 'jarvis.ts'), 'utf8');
  const wake = main.slice(main.indexOf("nodeBridge.on('wake_word'"), main.indexOf("nodeBridge.on('stt_result'"));
  const stt = main.slice(main.indexOf("nodeBridge.on('stt_result'"));
  ok('6. a wake word with words, while JARVIS asks, does not interrupt at once',
    wake.indexOf('wakeWordWhileAsking(') > 0 && wake.indexOf('wakeWordWhileAsking(') < wake.indexOf('interruptForWakeWord('));
  ok('6. its words: an early "approve" is left out, after the gate and before anything else',
    stt.indexOf('earlyApproval(') > stt.indexOf('offerVoiceAnswer(') && stt.indexOf('earlyApproval(') < stt.indexOf('normalizeVoiceInput('));
  ok('6. …and other words interrupt then, as the wake word did', /heldWakeAt[\s\S]{0,700}interruptForWakeWord\(true/.test(stt));
  ok('7. jarvis.ts asks whether the yes was just given', /wakeWordWhileAsking\(!!hasCommand, approvalGate\.stillAsking\(\) \|\| justApproved\(approvalGate\.recentDecisions\(1\)\)/.test(wake));
}

console.log('\n--- 7. "approve" once more after the yes ---');
{
  const just = listen['justApproved'] as ((d: ReturnType<typeof approvalGate.recentDecisions>, now?: number) => boolean) | undefined;
  /** The answer, as soon as JARVIS has finished asking. */
  const answer = async (words: string) => { for (let i = 0; i < 60 && !approvalGate.offerVoiceAnswer(words); i++) await sleep(50); };
  speaker(10, 100);
  const asked = approvalGate.requestApproval(request(), '', '', '', 'voice', 2);
  await answer('approved');
  ok('7. approved', await asked === true);
  const last = approvalGate.recentDecisions(1);
  ok('7. the yes was just given', just?.(last) === true);
  ok('7. "approve Jarvis" is still an answer to nothing', approvalGate.offerVoiceAnswer('approve') === false);
  ok('7. ten seconds later a wake word interrupts as before', just?.(last, last[0]!.at + 10_001) === false);
  ok('7. a clock set back does not count', just?.(last, last[0]!.at - 60_000) === false);
  ok('7. nothing was asked: interrupts as before', just?.([]) === false);
  const refused = approvalGate.requestApproval(request(), '', '', '', 'voice', 2);
  await answer('cancel');
  ok('7. after a no: interrupts as before', await refused === false && just?.(approvalGate.recentDecisions(1)) === false);
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
