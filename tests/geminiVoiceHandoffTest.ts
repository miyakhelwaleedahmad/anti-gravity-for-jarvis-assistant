/**
 * tests/geminiVoiceHandoffTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Gemini TTS, Step B: a reply goes through the real bridge, which makes the
 * audio with Gemini through OpenRouter, to the real voice/tts.py, which plays
 * that audio instead of making its own.
 *
 * OpenRouter is a stand-in server here (no paid calls, no network); edge-tts
 * is a stand-in module that records the text it was given, as in
 * tests/realTtsHandoffTest.ts. pygame runs on SDL's silent "dummy" driver.
 * Checked, against the owner's acceptance points:
 *   - Gemini on: Flash-Lite makes the audio, tts.py plays it, edge-tts is not
 *     used, speaking_end says played by gemini-lite, the audio file is
 *     removed, JARVIS is IDLE again.
 *   - Two sentences at once: each is asked for once and played once, in
 *     order (no repeat, no overlap).
 *   - Flash-Lite fails: Flash speaks. Both fail: edge-tts speaks, once.
 *   - Stop while Gemini is still making the audio: nothing is played and
 *     nothing is handed to edge-tts afterwards.
 *   - Gemini off (the default): edge-tts as before, OpenRouter not asked.
 *   - tts.py plays and removes only audio files in JARVIS's own Gemini folder.
 *   - The health report shows the Gemini status, with no key and no text.
 *
 * Needs a Python with pygame and websockets: JARVIS_TEST_PYTHON, else JARVIS's
 * .venv. Without one: BLOCKED (exit 3), with the reason.
 */

import { spawn, spawnSync } from 'child_process';
import * as fs from 'fs';
import * as http from 'http';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
function blocked(reason: string): never {
  console.log(`BLOCKED: ${reason}`);
  process.exit(3);
}

const venvPython = process.platform === 'win32'
  ? path.join(repo, '.venv', 'Scripts', 'python.exe')
  : path.join(repo, '.venv', 'bin', 'python');
const python = process.env['JARVIS_TEST_PYTHON'] || (fs.existsSync(venvPython) ? venvPython : '');
if (!python) blocked('needs a Python with pygame and websockets: JARVIS\'s .venv, or set JARVIS_TEST_PYTHON.');
const probe = spawnSync(python, ['-c', 'import pygame, websockets'], { encoding: 'utf8', timeout: 60_000 });
if (probe.status !== 0) blocked(`${python} cannot import pygame and websockets: ${(probe.stderr || probe.error?.message || '').trim().split('\n').slice(-1)[0]}`);

// ── A workspace, ports, the bridge token ─────────────────────────────────────
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-gemini-voice-')));
for (const d of ['memory', 'data', path.join('data', 'logs'), 'logs']) fs.mkdirSync(path.join(root, d), { recursive: true });
const freePort = async () => { const s = net.createServer(); await new Promise<void>((r) => s.listen(0, '127.0.0.1', () => r())); const p = (s.address() as net.AddressInfo).port; await new Promise<void>((r) => s.close(() => r())); return p; };
const TOKEN = 'test-bridge-token-gemini-voice-0123456789';
const KEY = 'sk-or-v1-gemini-voice-test-key';
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['BRIDGE_PORT'] = String(await freePort());
process.env['HEALTH_PORT'] = String(await freePort());
process.env['JARVIS_BRIDGE_TOKEN'] = TOKEN;

// ── The stand-in OpenRouter ──────────────────────────────────────────────────
type Mode = 'ok' | 'lite-fails' | 'all-fail' | 'slow';
let mode: Mode = 'ok';
const asked: { model: string; input: string }[] = [];
let cancelled = 0;   // requests the caller gave up on before the answer (not paid for)
const PCM = Buffer.alloc(24_000 * 2 * 0.3);   // 0.3 s of silence, 24 kHz mono 16-bit
const openRouter = http.createServer((req, res) => {
  let body = '';
  req.on('data', (c) => { body += c; });
  req.on('end', () => {
    let j: { model?: string; input?: string } = {};
    try { j = JSON.parse(body); } catch { /* not JSON */ }
    asked.push({ model: String(j.model ?? ''), input: String(j.input ?? '') });
    const lite = String(j.model).includes('lite');
    if (mode === 'all-fail' || (mode === 'lite-fails' && lite)) {
      res.writeHead(500, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { message: 'stand-in failure' } }));
      return;
    }
    const send = () => { if (!res.destroyed) { res.writeHead(200, { 'content-type': 'audio/pcm' }); res.end(PCM); } };
    res.on('close', () => { if (!res.writableEnded) cancelled++; });
    if (mode === 'slow') setTimeout(send, 3_000); else send();
  });
});
const orPort = await freePort();
await new Promise<void>((r) => openRouter.listen(orPort, '127.0.0.1', () => r()));
process.env['JARVIS_TTS_GEMINI'] = 'on';
process.env['OPENROUTER_API_KEY'] = KEY;
process.env['JARVIS_TTS_BASE_URL'] = `http://127.0.0.1:${orPort}/api`;
process.env['JARVIS_TTS_RECOVERY_S'] = '0';
process.env['JARVIS_TTS_GEMINI_TIMEOUT_MS'] = '5000';

// ── The stand-in edge-tts ────────────────────────────────────────────────────
const stub = path.join(root, 'stub');
const spoken = path.join(root, 'spoken.txt');
fs.mkdirSync(stub);
fs.writeFileSync(path.join(stub, 'edge_tts.py'), `
__version__ = "stand-in"
SILENT_FRAME = bytes([0xFF, 0xFB, 0x90, 0x00]) + bytes(413)
class Communicate:
    def __init__(self, text, voice=None, rate=None, pitch=None, **kw):
        self.text = text
    async def save(self, path):
        with open(${JSON.stringify(spoken)}, "a", encoding="utf-8") as f:
            f.write(self.text + "\\n")
        with open(path, "wb") as f:
            f.write(SILENT_FRAME * 30)
`);
const edgeSaid = () => (fs.existsSync(spoken) ? fs.readFileSync(spoken, 'utf8').trim().split('\n').filter(Boolean) : []);

const { nodeBridge, GEMINI_AUDIO_DIR } = await import('../bridge/nodeBridge.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { agentStateMachine, AgentState } = await import('../core/agentStateMachine.js');
const { conversationBus } = await import('../core/conversationBus.js');
const { childEnv } = await import('../system/childEnv.js');
conversationBus.on('idle', () => { if (!agentStateMachine.is(AgentState.IDLE)) agentStateMachine.transition(AgentState.IDLE); });

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
async function until(cond: () => boolean, limitMs: number): Promise<boolean> {
  const t0 = Date.now();
  while (!cond() && Date.now() - t0 < limitMs) await sleep(25);
  return cond();
}
const audioFiles = () => (fs.existsSync(GEMINI_AUDIO_DIR) ? fs.readdirSync(GEMINI_AUDIO_DIR).filter((f) => f.endsWith('.wav')) : []);

const events: { type: string; payload: any }[] = [];
nodeBridge.onBridgeEvent('speaking_start', (p: any) => events.push({ type: 'speaking_start', payload: p }));
nodeBridge.onBridgeEvent('speaking_end', (p: any) => events.push({ type: 'speaking_end', payload: p }));
nodeBridge.start();
await sleep(300);

let ttsLog = '';
const tts = spawn(python, [path.join(repo, 'voice', 'tts.py')], {
  cwd: repo,
  env: childEnv({
    BRIDGE_WS_URI: `ws://127.0.0.1:${process.env['BRIDGE_PORT']}`,
    JARVIS_BRIDGE_TOKEN: TOKEN,
    SDL_AUDIODRIVER: 'dummy',
    PYTHONPATH: stub,
    PYTHONUNBUFFERED: '1',
    JARVIS_TTS_FALLBACK: 'off',
  }),
  stdio: ['ignore', 'pipe', 'pipe'],
});
tts.stdout?.on('data', (d) => { ttsLog += d.toString(); });
tts.stderr?.on('data', (d) => { ttsLog += d.toString(); });
const lastLines = () => ttsLog.trim().split('\n').slice(-6).join(' | ').slice(0, 600);
/** Waits until no reply is in flight and JARVIS is IDLE. */
const settled = () => until(() => !nodeBridge.speechInFlight && agentStateMachine.currentState === AgentState.IDLE, 15_000);

console.log('\n=== Gemini voice: the real bridge and the real tts.py (Step B) ===\n');
const ready = await until(() => nodeBridge.isRoleReady('tts'), 30_000);
ok('tts.py connects and authenticates', ready, ready ? '' : lastLines());

if (ready) {
  // 1. Gemini on: Flash-Lite makes the audio and tts.py plays it.
  events.length = 0; asked.length = 0;
  const REPLY = 'Opening Chrome, sir.';
  orchestrator.speak(REPLY);
  await until(() => events.some((e) => e.type === 'speaking_end') && !nodeBridge.speechInFlight, 20_000);
  let end = events.filter((e) => e.type === 'speaking_end').pop()?.payload ?? {};
  ok('1. Flash-Lite was asked once, with the exact text', asked.length === 1 && asked[0]!.model.includes('lite') && asked[0]!.input === REPLY, JSON.stringify(asked));
  ok('1. tts.py played it: speaking_start, then speaking_end "played"', events[0]?.type === 'speaking_start' && end.outcome === 'played', events.map((e) => e.type).join(' → ') || lastLines());
  ok('1. …by gemini-lite', end.engine === 'gemini-lite', JSON.stringify(end));
  ok('1. edge-tts was not used', edgeSaid().length === 0, JSON.stringify(edgeSaid()));
  ok('1. the audio file is removed after playing', await until(() => audioFiles().length === 0, 3_000), JSON.stringify(audioFiles()));
  ok('1. JARVIS is IDLE again', await settled(), agentStateMachine.currentState);
  ok('1. speech is recorded as played by gemini-lite', nodeBridge.lastSpeechOutcome?.outcome === 'played' && nodeBridge.lastSpeechOutcome?.engine === 'gemini-lite', JSON.stringify(nodeBridge.lastSpeechOutcome));
  const { healthManager } = await import('../monitoring/healthManager.js');
  const pipes = await (healthManager as unknown as { probePipelines(): Promise<{ name: string; detail: string }[]> }).probePipelines();
  const ttsLine = pipes.map((p) => p.detail).find((d) => /Gemini voice/.test(d)) ?? '';
  ok('1. the health report: last reply by gemini-lite, Gemini mode and counts; no key, no text',
    /gemini-lite/.test(ttsLine) && /Gemini voice economy, next Flash-Lite; Flash-Lite 1\/1/.test(ttsLine) && !ttsLine.includes(KEY) && !ttsLine.includes('Chrome'), ttsLine);

  // 2. Two sentences at once: each asked for once, played once, in order.
  events.length = 0; asked.length = 0;
  const A = 'The first sentence, sir.';
  const B = 'And the second one.';
  orchestrator.speak(A);
  orchestrator.speak(B);
  await until(() => !nodeBridge.speechInFlight, 20_000);
  const played = [...ttsLog.matchAll(/Speaking: (.*)/g)].map((m) => m[1]!.trim()).slice(-2);
  ok('2. each sentence asked for once, in order', asked.length === 2 && asked[0]!.input === A && asked[1]!.input === B, JSON.stringify(asked.map((a) => a.input)));
  ok('2. each played once, in order', played.length === 2 && played[0] === A && played[1] === B, JSON.stringify(played));
  // tts.py plays one sentence at a time (one queue): the sentences cannot overlap, and "each
  // played once, in order" is checked above. How many speaking_start / speaking_end it sends for
  // two sentences depends on timing: start, end on Linux; start, start, end on the Windows CI
  // runner (PR #44); start, end, start, end if the second came after the first had ended. What
  // holds in every case: it begins with a start, never ends more than it started, and ends last.
  const types = events.map((e) => e.type);
  let open = 0;
  let balanced = true;
  for (const t of types) { open += t === 'speaking_start' ? 1 : -1; if (open < 0) balanced = false; }
  ok('2. the speaking turn: begins with a start, no end before a start, an end last',
    balanced && types[0] === 'speaking_start' && types[types.length - 1] === 'speaking_end',
    types.join(' → '));
  ok('2. edge-tts was not used', edgeSaid().length === 0, JSON.stringify(edgeSaid()));
  ok('2. JARVIS is IDLE again', await settled(), agentStateMachine.currentState);

  // 3. Flash-Lite fails: Flash speaks.
  events.length = 0; asked.length = 0; mode = 'lite-fails';
  orchestrator.speak('Flash speaks this one.');
  await until(() => events.some((e) => e.type === 'speaking_end') && !nodeBridge.speechInFlight, 20_000);
  end = events.filter((e) => e.type === 'speaking_end').pop()?.payload ?? {};
  ok('3. Flash-Lite failed, then Flash was asked', asked.length === 2 && asked[0]!.model.includes('lite') && !asked[1]!.model.includes('lite'), JSON.stringify(asked.map((a) => a.model)));
  ok('3. played by gemini-flash', end.outcome === 'played' && end.engine === 'gemini-flash', JSON.stringify(end));
  ok('3. edge-tts was not used', edgeSaid().length === 0, JSON.stringify(edgeSaid()));
  ok('3. JARVIS is IDLE again', await settled(), agentStateMachine.currentState);

  // 4. Both fail: edge-tts speaks it, once.
  events.length = 0; asked.length = 0; mode = 'all-fail';
  const C = 'Edge speaks this one.';
  orchestrator.speak(C);
  await until(() => events.some((e) => e.type === 'speaking_end') && !nodeBridge.speechInFlight, 20_000);
  end = events.filter((e) => e.type === 'speaking_end').pop()?.payload ?? {};
  ok('4. both Gemini models were asked once each', asked.length === 2, JSON.stringify(asked.map((a) => a.model)));
  ok('4. edge-tts spoke it, once', edgeSaid().length === 1 && edgeSaid()[0] === C, JSON.stringify(edgeSaid()));
  ok('4. played by edge-tts', end.outcome === 'played' && end.engine === 'edge-tts', JSON.stringify(end));
  ok('4. JARVIS is IDLE again', await settled(), agentStateMachine.currentState);

  // 5. Stop while Gemini is still making the audio.
  events.length = 0; asked.length = 0; mode = 'slow';
  const edgeBefore = edgeSaid().length;
  orchestrator.speak('This is stopped before it is spoken.');
  await until(() => asked.length === 1, 5_000);
  nodeBridge.sendToRole('tts', { type: 'command', payload: { action: 'stop' } });
  await sleep(4_000);   // longer than the stand-in's 3 s
  ok('5. the Gemini request was cancelled, not left running (and paid for)', cancelled === 1, `cancelled ${cancelled}`);
  ok('5. nothing was played', !events.some((e) => e.type === 'speaking_start'), events.map((e) => e.type).join(' → '));
  ok('5. nothing was handed to edge-tts', edgeSaid().length === edgeBefore, JSON.stringify(edgeSaid()));
  ok('5. no reply is left in flight', !nodeBridge.speechInFlight);
  ok('5. no audio file is left behind', audioFiles().length === 0, JSON.stringify(audioFiles()));
  ok('5. JARVIS is IDLE again', await settled(), agentStateMachine.currentState);

  // 6. Gemini off (the default): edge-tts, and OpenRouter is not asked.
  events.length = 0; asked.length = 0; mode = 'ok';
  delete process.env['JARVIS_TTS_GEMINI'];
  const D = 'Gemini is off for this one.';
  orchestrator.speak(D);
  await until(() => events.some((e) => e.type === 'speaking_end') && !nodeBridge.speechInFlight, 20_000);
  end = events.filter((e) => e.type === 'speaking_end').pop()?.payload ?? {};
  ok('6. Gemini off: OpenRouter was not asked', asked.length === 0, JSON.stringify(asked));
  ok('6. edge-tts spoke it', edgeSaid().slice(-1)[0] === D && end.engine === 'edge-tts', JSON.stringify(end));
  ok('6. JARVIS is IDLE again', await settled(), agentStateMachine.currentState);

  // 7. tts.py plays and removes only audio in JARVIS's own Gemini folder.
  const outside = path.join(root, 'tts-99.wav');
  fs.copyFileSync(path.join(repo, 'package.json'), outside);
  // Sent straight to tts.py (not a reply the bridge tracks, so its speaking_end is ignored): judged by tts.py's own actions.
  const E = 'A file from elsewhere is not played.';
  nodeBridge.sendToRole('tts', { type: 'tts', payload: { text: E, id: 'tts-outside', audio: outside, engine: 'gemini-lite' } });
  const edgeSpoke = await until(() => edgeSaid().slice(-1)[0] === E, 20_000);
  ok('7. a file outside the Gemini folder is not played: edge-tts speaks the text', edgeSpoke && /not one of JARVIS's files/.test(ttsLog), JSON.stringify(edgeSaid().slice(-1)));
  await sleep(1_500);
  ok('7. …and the file is not removed', fs.existsSync(outside));
}

if (process.env['JARVIS_TEST_SHOW_TTS_LOG']) console.log(ttsLog);
tts.kill();
nodeBridge.stop();
openRouter.close();
await sleep(200);
try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
