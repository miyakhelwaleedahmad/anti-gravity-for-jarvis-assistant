/**
 * tests/followUpFilterTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Speech heard without the wake word (the follow-up window) may be anyone in
 * the room (owner's PC, 2026-12-06: "the tranco mein" from people nearby
 * became a web search). voice/wakeWords.py labels it via: follow_up.
 *
 *   1. core/followUpFilter.ts, an extra safeguard for the LOCAL, English-only
 *      voice: a follow-up with clearly romanized Urdu/Hindi words is not a
 *      command; English follow-ups pass. It is not the background filter
 *      itself (that is the window cap and the loudness check in wakeWords.py).
 *   2. While an approval waits for a spoken answer, a follow-up that is not
 *      an answer neither denies the request nor runs: it used to deny it and
 *      then run as a command. "approve" and "no" work as before; the same
 *      words said with "Jarvis" (not labelled) are handled as before.
 *   3. jarvis.ts offers the approval answer first, then filters only
 *      follow-ups; the filter is not used by the Gemini voice (core/tts).
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-follow-up-filter-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const { followUpRejection } = await import('../core/followUpFilter.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { buildApprovalRequest } = await import('../security/approvalRequest.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

console.log('\n=== Follow-ups: speech heard without the wake word ===\n');

// 1. The language safeguard.
const otherSpeech = ['the tranco mein', 'Pahada Mein Lakadi', 'kya haal hai', 'nahi yaar abhi nahi', 'acha theek hai', 'mujhe bhi chahiye'];
const english = ['what time is it', 'and tomorrow', 'open notepad', 'change the song to Sanam Re', 'remember that I am vegetarian',
  'close the main tab', 'what is the weather today', 'approve', 'no', 'tell me more about the moon', 'hum a song for me', 'yeah sure'];
const missed = otherSpeech.filter((t) => !followUpRejection(t));
ok('1. follow-ups with romanized Urdu/Hindi words are not taken as commands', missed.length === 0, JSON.stringify(missed));
const blocked = english.filter((t) => followUpRejection(t));
ok('1. English follow-ups pass (including "main", "tab", "hum", "yeah")', blocked.length === 0, JSON.stringify(blocked));
ok('1. the reason names what was heard and says to use the wake word', /mein/.test(followUpRejection('the tranco mein') ?? '') && /Jarvis/.test(followUpRejection('the tranco mein') ?? ''), followUpRejection('the tranco mein'));

// 2. Approval answers from the follow-up window.
(nodeBridge as any).speakToClients = () => {
  nodeBridge.ttsStartedMs = Date.now();
  setTimeout(() => { nodeBridge.ttsEndedMs = Date.now(); }, 200);
};
// The answer is returned inside an object: an async function returning a promise would wait for it.
async function asked(): Promise<{ answer: Promise<boolean> }> {
  const request = buildApprovalRequest({ tool: 'save_relation', title: 'Keep in long-term memory', target: '"User IS_A Vegetarian"', request: 'remember that I am vegetarian', risk: 1, source: 'voice' });
  const answer = approvalGate.requestApproval(request);
  for (let i = 0; i < 100 && !approvalGate.voiceAnswerWindow(); i++) await sleep(20);
  await sleep(350); // past the echo tail
  return { answer };
}

let { answer } = await asked();
ok('2. background speech while waiting is taken off the line (not run as a command)', approvalGate.offerVoiceAnswer('and the price was very high', { followUp: true }) === true);
ok('2. …and does not deny the request: it still waits', approvalGate.voiceAnswerWindow() !== undefined);
ok('2. "approve" from the follow-up window then approves', approvalGate.offerVoiceAnswer('approve', { followUp: true }) === true && (await answer) === true);

({ answer } = await asked());
ok('2. "no" from the follow-up window denies, as before', approvalGate.offerVoiceAnswer('no', { followUp: true }) === true && (await answer) === false);

({ answer } = await asked());
ok('2. other words said with "Jarvis" (not labelled) deny and run as a command, as before', approvalGate.offerVoiceAnswer('open notepad') === false && (await answer) === false);

// 3. jarvis.ts: the approval answer first, then the filter for follow-ups only.
const main = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
const handler = main.slice(main.indexOf("nodeBridge.on('stt_result'"));
const offer = handler.indexOf('approvalGate.offerVoiceAnswer(');
const filter = handler.indexOf('followUpRejection(');
ok('3. jarvis.ts offers the answer with the follow-up label', /approvalGate\.offerVoiceAnswer\(rawText, \{ followUp: viaFollowUp \}\)/.test(handler));
ok('3. …then filters, and only follow-ups', offer > 0 && filter > offer && /if \(viaFollowUp\)[\s\S]{0,120}followUpRejection\(/.test(handler));
ok('3. the follow-up label is read from the message', /via === 'follow_up'/.test(handler));
const ttsDir = path.join(repo, 'core', 'tts');
const geminiUses = fs.readdirSync(ttsDir).filter((f) => fs.readFileSync(path.join(ttsDir, f), 'utf8').includes('followUpFilter'));
ok('3. the Gemini voice (core/tts) does not use the local follow-up filter', geminiUses.length === 0, JSON.stringify(geminiUses));

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
