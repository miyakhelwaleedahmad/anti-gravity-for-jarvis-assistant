/**
 * tests/stoppedSpeechTurnTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-11-29: after a barge-in ("Jarvis" said while JARVIS spoke)
 * tts.py stopped and sent speaking_end, NodeBridge ignored it ("speaking_end
 * for replies no longer in flight — ignored"), and the conversation bus stayed
 * "speaking" until its guard timer: 12 s, once 40 s, with the wake word paused.
 * Run record: ai_workflows/runs/2026-11-29_stopped-speech-turn/.
 *
 *   1. a reply is stopped, tts.py reports speaking_end for it: the speaking
 *      turn ends at once (speaking:end fires, the bus is not speaking)
 *   2. unchanged: a late speaking_end of an old reply while a newer reply is
 *      in flight does not end the newer reply's turn
 *   3. unchanged: a normal speaking_end (no stop) ends the turn
 *
 * Stand-in tts.py socket; no audio.
 */
process.env['JARVIS_SPEAKING_WATCHDOG_MS'] = '60000';

const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { conversationBus } = await import('../core/conversationBus.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const bridge = nodeBridge as any;
const sentToTts: any[] = [];
bridge.readyClients = new Map([
  ['tts', { readyState: 1, send(data: string, cb?: (e?: Error) => void) { sentToTts.push(JSON.parse(data)); cb?.(); } }],
  ['wakeword', { readyState: 1, send() { /* stand-in */ } }],
]);
let busEnds = 0;
conversationBus.on('speaking:end', () => { busEnds++; });
const lastId = () => String(sentToTts.filter((m) => m.type === 'tts').at(-1)?.payload?.id);
const reset = () => { conversationBus.speakingEnded(); bridge._inFlight.clear(); busEnds = 0; };

console.log('\n=== A stopped reply ends the speaking turn ===\n');

console.log('--- 1. Barge-in: the reply is stopped ---');
{
  reset();
  nodeBridge.speakToClients('JARVIS version 2 is online, sir.', { allowRepeat: true });
  const id = lastId();
  nodeBridge.handleSpeakingLifecycleSignal('speaking_start', { reason: 'playback_start' });
  ok('1. speaking while the reply plays', conversationBus.isSpeaking);
  busEnds = 0;
  nodeBridge.sendToRole('tts', { type: 'command', payload: { action: 'stop' } } as any);
  nodeBridge.handleSpeakingLifecycleSignal('speaking_end', { reason: 'queue_empty', ids: [id] });
  ok('1. after tts.py reports the stopped reply ended, the bus is not speaking', !conversationBus.isSpeaking);
  ok('1. speaking:end fired (the wake word is resumed now, not after a timer)', busEnds === 1, `${busEnds} time(s)`);
}

console.log('\n--- 2. A late end of an old reply while a newer one is in flight ---');
{
  reset();
  nodeBridge.speakToClients('first reply', { allowRepeat: true });
  const oldId = lastId();
  nodeBridge.handleSpeakingLifecycleSignal('speaking_start', { reason: 'playback_start' });
  nodeBridge.sendToRole('tts', { type: 'command', payload: { action: 'stop' } } as any);
  nodeBridge.speakToClients('the new reply', { allowRepeat: true });
  nodeBridge.handleSpeakingLifecycleSignal('speaking_start', { reason: 'playback_start' });
  busEnds = 0;
  nodeBridge.handleSpeakingLifecycleSignal('speaking_end', { reason: 'queue_empty', ids: [oldId] });
  ok('2. the newer reply\'s turn stays open', conversationBus.isSpeaking && busEnds === 0, `speaking=${conversationBus.isSpeaking}, ends=${busEnds}`);
  nodeBridge.handleSpeakingLifecycleSignal('speaking_end', { reason: 'queue_empty', ids: [lastId()] });
  ok('2. …and ends with its own speaking_end', !conversationBus.isSpeaking && busEnds === 1, `ends=${busEnds}`);
}

console.log('\n--- 3. A normal end ---');
{
  reset();
  nodeBridge.speakToClients('a normal reply', { allowRepeat: true });
  nodeBridge.handleSpeakingLifecycleSignal('speaking_start', { reason: 'playback_start' });
  busEnds = 0;
  nodeBridge.handleSpeakingLifecycleSignal('speaking_end', { reason: 'queue_empty', ids: [lastId()] });
  ok('3. the turn ends', !conversationBus.isSpeaking && busEnds === 1, `ends=${busEnds}`);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
