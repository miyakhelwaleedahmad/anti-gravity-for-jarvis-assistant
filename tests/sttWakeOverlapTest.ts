/**
 * tests/sttWakeOverlapTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-05 12:51. "Hi Jarvis" alone: STT started recording
 * (listen_start). JARVIS's greeting then ended, and the speaking:end and IDLE
 * handlers in jarvis.ts resumed the wake-word listener although STT still
 * held the mic ("WAKE_WORD tried to take mic but it is owned by STT
 * (wakeword_resume). Rejected." — but the resume was sent anyway).
 *
 * Both listeners heard "find the three best free note-taking apps…": the
 * wake-word listener sent it at 12:51:50, STT sent it again at 12:52:08, as a
 * barge-in that cut off the first answer, and it was answered twice.
 *
 * The wake word now resumes only when STT is not recording
 * (core/listenSession.ts resumeWakeWordWhenFree):
 *
 *   1. STT recording: not resumed; checked again when the session's time is up.
 *   2. STT done by then: resumed at the recheck (and stt_result/stt_no_speech
 *      resume it as before).
 *   3. STT "recording" past the longest session (a crash): resumed at once, so
 *      JARVIS never stays deaf.
 *   4. The mic free, the wake word's, or STT's but not recording: resumed at once.
 *   5. JARVIS_STT_SESSION_MAX_MS: honoured; an unusable value gives 45 s.
 *   6. jarvis.ts: speaking:end and the IDLE guard use it; neither sends the
 *      wake word an unconditional resume any more.
 *   7. The owner's PC after the fix (15:10:47): the follow-up window
 *      (context_active, sent when JARVIS goes idle) also turns the wake-word
 *      capture on (wakeWords.py _activate_context_capture), so the wake word
 *      still heard the sentence STT was recording. sttRecording() says when
 *      STT records, and jarvis.ts does not open the window then.
 *   8. The IDLE guard leaves the wake word paused while JARVIS speaks: it heard
 *      its own reply (owner's PC, 2026-12-27).
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const mod = await import('../core/listenSession.js') as Record<string, any>;
const resumeWakeWordWhenFree = mod['resumeWakeWordWhenFree'] as undefined | ((why: string, deps: any, env?: Record<string, string | undefined>) => void);
const sttSessionMaxMs = mod['sttSessionMaxMs'] as undefined | ((env?: Record<string, string | undefined>) => number);
ok('resumeWakeWordWhenFree and sttSessionMaxMs are exported', typeof resumeWakeWordWhenFree === 'function' && typeof sttSessionMaxMs === 'function');
if (typeof resumeWakeWordWhenFree !== 'function' || typeof sttSessionMaxMs !== 'function') {
  console.log('\n--- 7. The follow-up window waits too ---');
{
  const sttRecording = mod['sttRecording'] as undefined | ((s: { micOwner: string; sttListening: boolean; sttSince: number; now?: number }, env?: Record<string, string | undefined>) => boolean);
  ok('7. sttRecording is exported', typeof sttRecording === 'function');
  if (typeof sttRecording === 'function') {
    ok('7. STT recording for 2 s: recording', sttRecording({ micOwner: 'STT', sttListening: true, sttSince: 1_000_000 - 2_000, now: 1_000_000 }, {}) === true);
    ok('7. past the longest session: not counted as recording', sttRecording({ micOwner: 'STT', sttListening: true, sttSince: 1_000_000 - 60_000, now: 1_000_000 }, {}) === false);
    ok('7. mic STT but not listening: not recording', sttRecording({ micOwner: 'STT', sttListening: false, sttSince: 1_000_000, now: 1_000_000 }, {}) === false);
    ok('7. mic free: not recording', sttRecording({ micOwner: 'NONE', sttListening: true, sttSince: 1_000_000, now: 1_000_000 }, {}) === false);
  }
  const src = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'jarvis.ts'), 'utf8');
  const i = src.indexOf("conversationBus.on('idle'");
  const j = i >= 0 ? src.indexOf('// ── Voice Loop Part 5', i) : -1;
  const idleHandler = i >= 0 && j > i ? src.slice(i, j) : '';
  const guard = idleHandler.search(/sttRecording\(/);
  const send = idleHandler.search(/action: 'context_active'/);
  ok('7. the idle handler checks sttRecording before it opens the follow-up window', guard >= 0 && send > guard, idleHandler.slice(0, 160));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
  process.exit(1);
}

function world(owner: string, listening: boolean, sinceAgoMs: number) {
  let now = 1_000_000;
  const state = { owner, listening, since: now - sinceAgoMs };
  const resumed: string[] = [];
  const logs: string[] = [];
  const timers: { fn: () => void; ms: number }[] = [];
  const deps = {
    micOwner: () => state.owner,
    sttListening: () => state.listening,
    sttSince: () => state.since,
    now: () => now,
    resume: () => resumed.push('resume'),
    log: (m: string) => logs.push(m),
    schedule: (fn: () => void, ms: number) => timers.push({ fn, ms }),
  };
  return { state, resumed, logs, timers, deps, advance: (ms: number) => { now += ms; } };
}

console.log('\n=== The wake word waits while STT is recording ===\n');

console.log('--- 1 and 2. STT recording, then done ---');
{
  const w = world('STT', true, 2_000);
  resumeWakeWordWhenFree('tts_speaking_end', w.deps, {});
  ok('1. not resumed while STT records', w.resumed.length === 0, `${w.resumed.length} resume(s)`);
  ok('1. checked again when the session\'s time is up (45 s − 2 s)', w.timers.length === 1 && w.timers[0]!.ms === 43_000, JSON.stringify(w.timers.map((t) => t.ms)));
  ok('1. it says why', w.logs.some((l) => /STT is still listening/.test(l)), w.logs.join(' | '));
  // STT answered: jarvis.ts sets listening false and frees the mic.
  w.state.listening = false; w.state.owner = 'NONE';
  w.advance(43_000);
  w.timers[0]!.fn();
  ok('2. resumed at the recheck once STT is done', w.resumed.length === 1, `${w.resumed.length} resume(s)`);
}

console.log('\n--- 3. STT never answered (a crash) ---');
{
  const w = world('STT', true, 2_000);
  resumeWakeWordWhenFree('tts_speaking_end', w.deps, {});
  w.advance(43_000);
  w.timers[0]!.fn();
  ok('3. resumed at the recheck even though STT still "records"', w.resumed.length === 1 && w.timers.length === 1, `${w.resumed.length} resume(s), ${w.timers.length} timer(s)`);
}
{
  const w = world('STT', true, 60_000);
  resumeWakeWordWhenFree('idle_guard', w.deps, {});
  ok('3. past the longest session already: resumed at once', w.resumed.length === 1 && w.timers.length === 0, `${w.resumed.length} resume(s), ${w.timers.length} timer(s)`);
}

console.log('\n--- 4. Nothing recording ---');
for (const [owner, listening] of [['NONE', false], ['WAKE_WORD', false], ['STT', false], ['WAKE_WORD', true]] as const) {
  const w = world(owner, listening, 1_000);
  resumeWakeWordWhenFree('tts_speaking_end', w.deps, {});
  ok(`4. mic ${owner}, STT listening ${listening}: resumed at once`, w.resumed.length === 1 && w.timers.length === 0, `${w.resumed.length} resume(s), ${w.timers.length} timer(s)`);
}

console.log('\n--- 5. The setting ---');
ok('5. default 45 s', sttSessionMaxMs({}) === 45_000, String(sttSessionMaxMs({})));
ok('5. JARVIS_STT_SESSION_MAX_MS=60000 is honoured', sttSessionMaxMs({ JARVIS_STT_SESSION_MAX_MS: '60000' }) === 60_000);
for (const bad of ['abc', '-5', '0', '100', 'Infinity']) {
  ok(`5. "${bad}" gives 45 s`, sttSessionMaxMs({ JARVIS_STT_SESSION_MAX_MS: bad }) === 45_000, String(sttSessionMaxMs({ JARVIS_STT_SESSION_MAX_MS: bad })));
}
{
  const w = world('STT', true, 2_000);
  resumeWakeWordWhenFree('tts_speaking_end', w.deps, { JARVIS_STT_SESSION_MAX_MS: '10000' });
  ok('5. the recheck uses the setting (10 s − 2 s)', w.timers[0]?.ms === 8_000, JSON.stringify(w.timers.map((t) => t.ms)));
}

console.log('\n--- 6. jarvis.ts ---');
{
  const src = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'jarvis.ts'), 'utf8');
  const handler = (start: string, end: string) => {
    const i = src.indexOf(start);
    const j = i >= 0 ? src.indexOf(end, i) : -1;
    return i >= 0 && j > i ? src.slice(i, j) : '';
  };
  const speakingEnd = handler("conversationBus.on('speaking:end'", "agentStateMachine.on('watchdog_reset'");
  const idle = handler("agentStateMachine.on('state_changed'", '// 5. Health checks');
  const directResume = /sendToRole\('wakeword', \{ type: 'command', payload: \{ action: 'resume' \} \}\)/;
  ok('6. speaking:end uses resumeWakeWordWhenFree', /resumeWakeWordWhenFree\(/.test(speakingEnd), speakingEnd.slice(0, 120));
  ok('6. speaking:end sends no unconditional resume', !!speakingEnd && !directResume.test(speakingEnd));
  ok('6. the IDLE guard uses resumeWakeWordWhenFree', /resumeWakeWordWhenFree\(/.test(idle), idle.slice(0, 120));
  ok('6. the IDLE guard sends no unconditional resume', !!idle && !directResume.test(idle));
}

console.log('\n--- 7. The follow-up window waits too ---');
{
  const sttRecording = mod['sttRecording'] as undefined | ((s: { micOwner: string; sttListening: boolean; sttSince: number; now?: number }, env?: Record<string, string | undefined>) => boolean);
  ok('7. sttRecording is exported', typeof sttRecording === 'function');
  if (typeof sttRecording === 'function') {
    ok('7. STT recording for 2 s: recording', sttRecording({ micOwner: 'STT', sttListening: true, sttSince: 1_000_000 - 2_000, now: 1_000_000 }, {}) === true);
    ok('7. past the longest session: not counted as recording', sttRecording({ micOwner: 'STT', sttListening: true, sttSince: 1_000_000 - 60_000, now: 1_000_000 }, {}) === false);
    ok('7. mic STT but not listening: not recording', sttRecording({ micOwner: 'STT', sttListening: false, sttSince: 1_000_000, now: 1_000_000 }, {}) === false);
    ok('7. mic free: not recording', sttRecording({ micOwner: 'NONE', sttListening: true, sttSince: 1_000_000, now: 1_000_000 }, {}) === false);
  }
  const src = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'jarvis.ts'), 'utf8');
  const i = src.indexOf("conversationBus.on('idle'");
  const j = i >= 0 ? src.indexOf('// ── Voice Loop Part 5', i) : -1;
  const idleHandler = i >= 0 && j > i ? src.slice(i, j) : '';
  const guard = idleHandler.search(/sttRecording\(/);
  const send = idleHandler.search(/action: 'context_active'/);
  ok('7. the idle handler checks sttRecording before it opens the follow-up window', guard >= 0 && send > guard, idleHandler.slice(0, 160));
}

console.log('\n--- 8. JARVIS does not hear itself ---');
{
  // Owner's PC, 2026-12-27 19:54: "Still working on it" was playing when the request failed. The state went to IDLE, the
  // wake word was resumed, and it heard the next reply: "I am experiencing difficulty … open my camera" became one command.
  // The handler of jarvis.ts itself is run here, with stand-ins for what it uses.
  const src = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'jarvis.ts'), 'utf8').replace(/\r\n/g, '\n');
  const from = src.indexOf("agentStateMachine.on('state_changed', (state) => {");
  const body = src.slice(src.indexOf('{', from) + 1, src.indexOf('\n    });', from));
  const run = (state: string, isSpeaking: boolean) => {
    const w = world('NONE', false, 0);
    new Function('state', 'AgentState', 'conversationBus', '_micOwner', 'MicOwner', 'isSttListening', 'releaseMic', 'resumeWakeWordWhenFree', 'wakeResumeDeps', 'drainVoiceInputQueue', body)(
      state, { IDLE: 'IDLE' }, { isSpeaking }, 'NONE', { STT: 'STT' }, false, () => {}, (why: string, deps: any) => resumeWakeWordWhenFree(why, deps, {}), () => w.deps, () => {});
    return w.resumed.length;
  };
  ok('8. IDLE while JARVIS speaks: the microphone stays off', from > 0 && run('IDLE', true) === 0, `${run('IDLE', true)} resume(s)`);
  ok('8. IDLE and silent: it is turned on, as before', run('IDLE', false) === 1, `${run('IDLE', false)} resume(s)`);
  ok('8. another state: nothing', run('PLANNING', false) === 0);
  const { conversationBus } = await import('../core/conversationBus.js');
  let speakingAtEnd: boolean | undefined;
  conversationBus.on('speaking:end', () => { speakingAtEnd = conversationBus.isSpeaking; });
  conversationBus.speakingStarted();
  const during = conversationBus.isSpeaking;
  conversationBus.speakingEnded();
  ok('8. when the reply ends, speaking is over before the microphone is asked for', during && speakingAtEnd === false);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
