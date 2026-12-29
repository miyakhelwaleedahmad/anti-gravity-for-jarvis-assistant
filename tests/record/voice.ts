/** The small rules of the voice: JARVIS's own voice coming back (core/voiceEchoFilter.ts), how long a text takes to be said (core/agentStateMachine.ts), and the voice from the internet (config/ttsConfig.ts, core/tts/): tests/record/recorder.ts. */

import type { Case, Recording } from './recorder.js';

const SAID = [
  'Opening chrome, sir.', 'The sky is blue because blue light is scattered more than red light, sir.', 'Shall I open the first one or the second one?', 'I am opening google for you.',
  'One moment, sir. I will get to that right after this.', 'Stopped, sir.', 'Would you like me to search YouTube for it?', 'Your notes are in the vault, sir. Three of them are new.', '',
];
const HEARD = [
  'opening chrome sir', 'open chrome', 'chrome', 'the sky is blue', 'blue light is scattered more', 'blue light', 'light', 'the second one', 'second one', 'the first one or the second one', 'opening google', 'google for you', 'google',
  'one moment sir', 'moment sir', 'right after this', 'get to that right after', 'stopped sir', 'stop', 'no', 'yes please', 'let me know', 'here are', 'here', 'would you like me to', 'search youtube for it', 'youtube', 'three of them are new', 'notes are in the vault three are new sir',
  'your notes in the vault are three new ones', 'what time is it', 'the sky is not blue because red light is scattered', 'Opening Chrome, sir!', '', 'jarvis version 2 is online', 'sir',
];
const TEXTS = ['', 'Yes.', 'Opening chrome, sir.', 'https://www.youtube.com/', 'It is 12:45, sir.', '(see 123 and 1234)', "don't well-known", 'a@b.c', 'Rindfleischetikettierung', 'ہاں جی بالکل', '"quoted," [text]; end:', 'one two  three\nfour', '+49 170 1234567', '😀 ok'];
const KEY = 'k-1';
const ENVS: Array<Record<string, string>> = [
  {}, { JARVIS_TTS_GEMINI: 'on' }, { JARVIS_TTS_GEMINI: 'yes', OPENROUTER_API_KEY: KEY }, { JARVIS_TTS_GEMINI: 'ON ', JARVIS_TTS_API_KEY: KEY, OPENROUTER_API_KEY: 'k-2', JARVIS_TTS_MODE: 'Quality' }, { JARVIS_TTS_GEMINI: '1', JARVIS_JEV_API_KEY: KEY, JARVIS_TTS_FAILOVER: 'off' },
  { JARVIS_TTS_GEMINI: 'on', JARVIS_TTS_API_KEY: KEY, JARVIS_TTS_GEMINI_FLASH: 'no', JARVIS_TTS_ZDR: 'false', JARVIS_TTS_GEMINI_VOICE: 'kore' }, { JARVIS_TTS_GEMINI: 'on', JARVIS_TTS_API_KEY: KEY, JARVIS_TTS_GEMINI_FLASH: '0', JARVIS_TTS_GEMINI_FLASH_LITE: 'off' },
  { JARVIS_TTS_GEMINI: 'on', JARVIS_TTS_API_KEY: KEY, JARVIS_TTS_GEMINI_VOICE: 'Elvis', JARVIS_TTS_GEMINI_TIMEOUT_MS: '500', JARVIS_TTS_RECOVERY_S: '0' }, { JARVIS_TTS_GEMINI: 'on', JARVIS_TTS_API_KEY: KEY, JARVIS_TTS_GEMINI_TIMEOUT_MS: '9000.7', JARVIS_TTS_RECOVERY_S: '60', JARVIS_TTS_FLASH_MODEL: ' own/model ' }, { JARVIS_TTS_GEMINI: 'maybe', JARVIS_TTS_API_KEY: KEY },
];
/** One second of silence, as a file, with its sizes left open, without a head, and broken. */
type Sound = 'wav' | 'open' | 'pcm' | 'empty' | 'text' | 'no format' | 'odd piece';
const CHAINS: Array<{ about: string; env?: Record<string, string>; steps: Array<Sound | number | 'gone' | { wait: number }> }> = [
  { about: 'it speaks', steps: ['wav', 'open', 'pcm', 'odd piece'] },
  { about: 'the first one fails, and is left alone for a while', steps: [500, 'wav', 'wav', { wait: 299 }, 'wav', { wait: 2 }, 'wav'] },
  { about: 'both fail', steps: [503, 'gone', { wait: 10 }, { wait: 300 }, 'wav'] },
  { about: 'no credit', steps: [402, { wait: 1000 }, 'wav'] },
  { about: 'the key is refused', steps: ['wav', 401, 'wav'] },
  { about: 'no sound in it', steps: ['text', 'empty', { wait: 301 }, 'no format', 'wav'] },
  { about: 'too many requests', env: { JARVIS_TTS_RECOVERY_S: '0' }, steps: [429, 'wav', 429, 'wav', 'wav', { wait: 61 }, 'wav'] },
  { about: 'only one, and it fails', env: { JARVIS_TTS_FAILOVER: 'off' }, steps: [404, { wait: 1 }, { wait: 300 }, 413, { wait: 301 }, 400] },
];

export function sound(kind: Sound): { type: string; bytes: Buffer } {
  const data = Buffer.alloc(48_000);
  const head = (size: number, format = true) => {
    const h = Buffer.alloc(44);
    h.write('RIFF', 0, 'ascii'); h.writeUInt32LE(36 + size, 4); h.write('WAVE', 8, 'ascii'); h.write(format ? 'fmt ' : 'junk', 12, 'ascii'); h.writeUInt32LE(16, 16);
    h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22); h.writeUInt32LE(24_000, 24); h.writeUInt32LE(48_000, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write('data', 36, 'ascii'); h.writeUInt32LE(size, 40);
    return h;
  };
  if (kind === 'wav') return { type: 'audio/wav', bytes: Buffer.concat([head(data.length), data]) };
  if (kind === 'open') return { type: 'audio/wav', bytes: Buffer.concat([head(0xFFFFFFFF - 36), data]).fill(0xFF, 40, 44) };
  if (kind === 'pcm') return { type: 'audio/pcm;rate=24000', bytes: data };
  if (kind === 'empty') return { type: 'audio/wav', bytes: head(0) };
  if (kind === 'text') return { type: 'text/html', bytes: Buffer.from('<html>not a sound</html>'.repeat(4)) };
  if (kind === 'no format') return { type: '', bytes: Buffer.concat([head(data.length, false), data]) };
  const whole = Buffer.concat([head(data.length), data]);
  const piece = Buffer.from([0x4C, 0x49, 0x53, 0x54, 3, 0, 0, 0, 1, 2, 3, 0]); // a piece of an odd length, before the sound
  return { type: 'audio/x-wav', bytes: Buffer.concat([whole.subarray(0, 36), piece, whole.subarray(36)]) };
}

export const voice = (): Recording => ({
  name: 'voice',
  about: 'JARVIS\'s own voice coming back, how long a text takes to be said, and the voice from the internet',
  async cases(): Promise<Case[]> {
    const { evaluateEcho } = await import('../../core/voiceEchoFilter.js');
    const { estimateSpeechMs } = await import('../../core/agentStateMachine.js');
    const { ttsConfig, describeTtsConfig } = await import('../../config/ttsConfig.js');
    const { GeminiTtsChain, describeTtsStatus, geminiEngineName } = await import('../../core/tts/ttsChain.js');
    const { resetTtsGuards } = await import('../../core/tts/openRouterTts.js');
    const cases: Case[] = [];
    const realNow = Date.now;
    const realFetch = globalThis.fetch;
    const realRandom = Math.random;
    const warn = console.warn;
    let clock = Date.UTC(2026, 11, 28, 12);
    try {
      Date.now = () => clock;
      const echo = (heard: string, said: string, more: { ago?: number; began?: number; ended?: number; fixed?: boolean } = {}) => {
        const { ago = 1_500, began, ended, fixed = false } = more;
        const r = evaluateEcho(heard, said, { matchDeterministicCommand: () => (fixed ? {} : null) } as never, clock - ago, began === undefined ? undefined : clock - began, ended === undefined ? undefined : clock - ended);
        cases.push({ in: { heard, said, ago, ...(began === undefined ? {} : { began }), ...(ended === undefined ? {} : { ended }), ...(fixed ? { fixed } : {}) }, out: { echo: r.isEcho } });
      };
      for (const said of SAID) for (const heard of HEARD) echo(heard, said);
      for (const heard of ['opening chrome sir', 'purple', 'open notepad', 'chrome']) {
        for (const more of [{ ago: 4_000 }, { ago: 4_001 }, { ago: 9_000, ended: 3_000 }, { ago: 2_000, ended: 9_000 }, { began: 499 }, { began: 500 }, { fixed: true }, { fixed: true, began: 100 }]) echo(heard, 'Opening chrome, sir.', more);
      }
      for (const text of TEXTS) cases.push({ in: { say: text }, out: { ms: estimateSpeechMs(text) } });
      for (const env of ENVS) {
        const c = ttsConfig(env);
        cases.push({ in: { env }, out: { off: c.offReason ?? null, order: c.order, voice: c.voice, limit: c.timeoutMs, pause: c.recoveryMs, zdr: c.zdr, key: c.keySource, models: c.models, told: describeTtsConfig(c) } });
      }
      console.warn = () => {};
      for (const { about, env = {}, steps } of CHAINS) {
        resetTtsGuards();
        const all = { JARVIS_TTS_GEMINI: 'on', JARVIS_TTS_API_KEY: KEY, ...env };
        const asked: unknown[] = [];
        const answers = steps.filter((s) => typeof s !== 'object');
        globalThis.fetch = (async (url: string, init: { headers: Record<string, string>; body: string }) => {
          asked.push({ url, key: init.headers['Authorization'], body: JSON.parse(init.body) });
          const step = answers.shift();
          if (step === undefined || step === 'gone') throw new Error('gone');
          if (typeof step === 'number') return new Response(JSON.stringify({ error: { message: 'scripted' } }), { status: step });
          const s = sound(step as Sound);
          return new Response(new Uint8Array(s.bytes), { status: 200, headers: s.type ? { 'Content-Type': s.type } : {} });
        }) as never;
        const chain = new GeminiTtsChain({ env: all, now: () => clock });
        const out: unknown[] = [];
        // A sentence for every wait, and until nothing is left in the script.
        const speak = async () => { const n = asked.length; const r = await chain.speak('Good morning, sir.'); out.push({ by: r.ok ? geminiEngineName(r.tier) : null, ...(r.ok ? { seconds: r.seconds, bytes: r.wav.length } : {}), asked: asked.length - n, next: chain.willTry() }); };
        for (const s of steps) {
          if (typeof s === 'object') { clock += s.wait * 1_000; await speak(); } else if (answers.length) await speak();
        }
        cases.push({ in: { about, env: all, steps }, out: { first: asked[0], spoke: out, told: describeTtsStatus(chain.status()).replace(/ \(\d+ ms avg\)/g, '') } });
      }
    } finally { Date.now = realNow; globalThis.fetch = realFetch; Math.random = realRandom; console.warn = warn; }
    return cases;
  },
});
