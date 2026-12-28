/** What happens to JARVIS from outside, scene by scene (tests/record/outside.ts), and what comes out of its two ports. */

import * as http from 'http';
import * as path from 'path';
import { plain, type Case, type Recording } from './recorder.js';
import { Outside, WINDOW_TOKEN, type Scene } from './outside.js';

const REMEMBER = (what: string): NonNullable<Scene['model']> => [{ tools: [['save_relation', { entity1: 'User', relation: 'LIKES', entity2: what }]] }];
const LONG = 'The sky is blue because blue light is scattered more than red light, sir.';

const SCENES: Scene[] = [
  { about: '"Jarvis" alone, then a question', steps: [['wake'], ['until', 'stt', 'listen_start'], ['heard', 'who are you', { from: 'stt' }], ['until said', 'JARVIS']] },
  { about: '"Jarvis" alone, then silence', steps: [['wake'], ['until', 'stt', 'listen_start'], ['nothing heard', 'timeout']] },
  { about: '"Jarvis" twice', steps: [['wake'], ['until', 'stt', 'listen_start'], ['wake'], ['wait', 100], ['nothing heard']] },
  { about: '"Jarvis, hello" in one breath', steps: [['wake', { has_command: true }], ['heard', 'hello']] },
  { about: 'a question for the model', model: [LONG], steps: [['wake', { has_command: true }], ['heard', 'why is the sky blue'], ['until said', 'sky']] },
  { about: 'a second question without "Jarvis"', model: ['Then the light travels further, sir.'], steps: [['heard', 'and why is it red at sunset', { via: 'follow_up' }], ['until said', 'further']] },
  { about: 'somebody else in the room', steps: [['heard', 'ہاں جی بالکل', { via: 'follow_up' }], ['wait', 100], ['heard', 'mhm', { via: 'follow_up' }]] },
  { about: 'JARVIS hears itself', model: ['Bananas grow in warm places, sir.'], steps: [['heard', 'where do bananas grow'], ['until said', 'Bananas'], ['wait', 150], ['heard', 'bananas grow in warm places sir']] },
  { about: 'words that are no command', steps: [['heard', 'hmm'], ['wait', 50], ['heard', 'purple'], ['wait', 50], ['heard', '...'], ['wait', 50], ['heard', '']] },
  { about: 'a sentence in two parts', model: ['Once upon a time there was a fox, sir.'], steps: [['wake', { partial_command: 'tell' }], ['until', 'stt', 'listen_start'], ['heard', 'me something about a fox', { from: 'stt' }], ['until said', 'fox']] },
  { about: 'a second question while the model thinks', thinks: 700, model: ['The first answer, sir.', 'The second answer, sir.'], steps: [['heard', 'why is water wet'], ['until asked model', 1], ['heard', 'why is snow white'], ['until said', 'second answer']] },
  { about: 'thanks while the model thinks', thinks: 700, model: ['It took a while, sir.'], steps: [['heard', 'why is grass green'], ['until asked model', 1], ['heard', 'ok thanks'], ['until said', 'a while']] },
  { about: 'stop while the model thinks', thinks: 1500, model: ['Too late, sir.'], steps: [['heard', 'why is coal black'], ['until asked model', 1], ['wake', { has_command: true }], ['wait', 250], ['heard', 'stop'], ['wait', 1800]] },
  { about: '"Jarvis" while the model thinks', thinks: 1500, model: ['Too late, sir.'], steps: [['heard', 'why is iron heavy'], ['until asked model', 1], ['wake'], ['until', 'stt', 'listen_start'], ['nothing heard'], ['wait', 1600]] },
  { about: '"Jarvis" while JARVIS speaks', speaks: 1500, model: ['A long answer that takes time, sir.'], steps: [['heard', 'why do cats purr'], ['until said', 'long answer'], ['wait', 700], ['wake'], ['until', 'stt', 'listen_start'], ['nothing heard']] },
  { about: 'a new question while JARVIS speaks', speaks: 1500, model: ['A long answer that takes time, sir.', 'Birds sing to be heard, sir.'], steps: [['heard', 'why do dogs bark'], ['until said', 'long answer'], ['wait', 700], ['heard', 'why do birds sing'], ['until said', 'Birds']] },
  { about: 'speech over the voice', speaks: 1500, model: ['A long answer that takes time, sir.'], steps: [['heard', 'why do bees fly'], ['until said', 'long answer'], ['wait', 700], ['speech over the voice']] },
  { about: 'a yes by voice', model: REMEMBER('tea'), steps: [['heard', 'remember that I like tea'], ['until said', 'approve or cancel'], ['until', 'wakeword', 'context_active'], ['wait', 600], ['heard', 'approve', { via: 'follow_up' }], ['until said', 'remember']] },
  { about: 'a no by voice', model: REMEMBER('coffee'), steps: [['heard', 'remember that I like coffee'], ['until said', 'approve or cancel'], ['until', 'wakeword', 'context_active'], ['wait', 600], ['heard', 'cancel']] },
  { about: 'a yes too early, then the real one', speaks: 900, model: REMEMBER('milk'), steps: [['heard', 'remember that I like milk'], ['until said', 'approve or cancel'], ['wait', 200], ['wake', { has_command: true }], ['heard', 'approve'], ['until', 'wakeword', 'context_active'], ['wait', 900], ['heard', 'approve'], ['wait', 300]] },
  { about: 'a yes on the console', model: REMEMBER('water'), steps: [['heard', 'remember that I like water'], ['until said', 'approve or cancel'], ['wait', 900], ['type', 'yes'], ['wait', 300]] },
  { about: 'something only the console may approve', steps: [['heard', 'enable full control mode'], ['until said', 'Voice cannot approve'], ['wait', 900], ['heard', 'approve'], ['wait', 300], ['type', 'no'], ['wait', 300]] },
  { about: 'a wish for self-healing by voice', steps: [['heard', 'self heal idle off']] },
  { about: 'typed, not spoken', model: ['Typed and answered, sir.'], steps: [['type', 'why is glass clear'], ['until said', 'Typed']] },
  { about: 'typed signs only', steps: [['type', '\\'], ['wait', 100], ['type', ''], ['wait', 100]] },
  { about: 'the model is down', model: [{ fails: 401 }, { fails: 401 }], steps: [['heard', 'why is gold yellow'], ['until said', 'sir']] },
  { about: 'the voice is away for a moment', steps: [['leaves', 'tts'], ['type', 'hello'], ['wait', 600], ['comes', 'tts'], ['until said', 'sir']] },
  { about: 'the hearing is away', steps: [['leaves', 'stt'], ['wake'], ['wait', 300], ['comes', 'stt'], ['until', 'stt', 'listen_start'], ['nothing heard']] },
];

interface Answer { status: number; headers: http.IncomingHttpHeaders; body: string }
function ask(port: number, method: string, where: string, headers: Record<string, string> = {}, body?: unknown): Promise<Answer> {
  return new Promise((resolve, reject) => {
    const data = body === undefined ? undefined : typeof body === 'string' ? body : JSON.stringify(body);
    const req = http.request({ host: '127.0.0.1', port, method, path: where, headers: { ...(data ? { 'Content-Type': 'application/json' } : {}), ...headers } }, (res) => {
      let text = '';
      res.on('data', (c) => { text += c; });
      res.on('end', () => resolve({ status: res.statusCode!, headers: res.headers, body: text }));
    });
    req.on('error', reject);
    req.end(data);
  });
}
/** The names in an answer, not the values: those change from minute to minute and from PC to PC. */
const names = (v: unknown): unknown => {
  const o = v && typeof v === 'object' && 'data' in v ? (v as { data: unknown }).data : v;
  return o && typeof o === 'object' && !Array.isArray(o) ? Object.keys(o).sort() : typeof o;
};
const read = (body: string): unknown => { try { return JSON.parse(body); } catch { return body.slice(0, 120); } };

async function window(o: Outside, add: (about: unknown, out: unknown) => void): Promise<void> {
  const { window: port } = o.ports;
  const get = async (about: string, method: string, where: string, headers = {}, body?: unknown, full = true) => {
    const a = await ask(port, method, where, headers, body);
    add({ window: about, method, where, ...(body === undefined ? {} : { body }) }, { status: a.status, ...(full ? { answer: read(a.body) } : { names: names(read(a.body)) }) });
    return a;
  };
  await get('without logging in', 'GET', '/api/status');
  await get('a wrong token', 'POST', '/api/login', {}, { token: 'nonsense' });
  await get('no token', 'POST', '/api/login', {}, {});
  await get('not JSON', 'POST', '/api/login', { 'Content-Type': 'text/plain' }, 'x');
  await get('from another site', 'POST', '/api/login', { Origin: 'https://example.com' }, { token: WINDOW_TOKEN });
  await get('another name for this PC', 'GET', '/api/status', { Host: 'jarvis.example.com' });
  const login = await ask(port, 'POST', '/api/login', {}, { token: WINDOW_TOKEN });
  const cookie = String(login.headers['set-cookie']).split(';')[0]!;
  const csrf = String((read(login.body) as { csrf: string }).csrf);
  add({ window: 'the right token' }, { status: login.status, cookie: String(login.headers['set-cookie']).replace(/=[A-Za-z0-9_-]{20,}/, '=<secret>'), names: names(read(login.body)), headers: Object.fromEntries(['cache-control', 'content-security-policy', 'x-frame-options', 'x-content-type-options', 'referrer-policy'].map((h) => [h, login.headers[h]])) });
  const mine = { Cookie: cookie }; const may = { ...mine, 'X-CSRF-Token': csrf };
  await get('the state', 'GET', '/api/status', mine, undefined, false);
  await get('what JARVIS does now', 'GET', '/api/live', mine, undefined, false);
  await get('a screen nobody knows', 'GET', '/api/view?name=nonsense', mine);
  for (const name of ['overview', 'conversation', 'voice', 'tasks', 'agents', 'tools', 'browser', 'pc', 'memory', 'goals', 'health', 'approvals', 'notifications', 'activity', 'models']) await get(`the screen "${name}"`, 'GET', `/api/view?name=${name}`, mine, undefined, false);
  await get('a message without the second secret', 'POST', '/api/message', mine, { text: 'hello' });
  await get('an empty message', 'POST', '/api/message', may, { text: ' ' });
  await get('a message too long', 'POST', '/api/message', may, { text: 'a '.repeat(5000) }, true);
  await get('exit from the window', 'POST', '/api/message', may, { text: 'exit' });
  o.told.tts = [];
  await get('a message', 'POST', '/api/message', may, { text: 'thank you' });
  await o.until('the message answered', () => o.told.tts.length > 0);
  await o.quiet();
  add({ window: 'what the message did' }, { said: o.told.tts });
  await get('stop', 'POST', '/api/stop', may, {});
  await o.quiet();
  await get('an action nobody offers', 'POST', '/api/action', may, { action: 'format_disk' });
  await get('shutting down without being sure', 'POST', '/api/shutdown', may, {});
  await get('another way in', 'PUT', '/api/status', mine);
  await get('no such page', 'GET', '/etc/passwd', mine);
  await get('the mind, without its key', 'GET', '/api/mind/facts', mine);
  await get('logging out', 'POST', '/api/logout', may, {});
  await get('after logging out', 'GET', '/api/status', mine);
}

async function bridge(o: Outside, add: (about: unknown, out: unknown) => void): Promise<void> {
  const try_ = (about: string, first: unknown, options = {}) => new Promise<void>((resolve) => {
    const heard: unknown[] = [];
    const ws = o.connect(options);
    const done = (end: unknown) => { add({ bridge: about, ...(first === undefined ? {} : { sends: first }), ...options }, { heard, end }); resolve(); };
    ws.on('message', (raw) => heard.push(JSON.parse(String(raw))));
    ws.on('open', () => { if (first !== undefined) ws.send(typeof first === 'string' ? first : JSON.stringify(first)); });
    ws.on('close', (code, reason) => done({ code, reason: String(reason) }));
    ws.on('error', (e) => { heard.push(e.message); });
  });
  await try_('no token', { type: 'client_ready', payload: { role: 'stt' } });
  await try_('a wrong token', { type: 'client_ready', payload: { role: 'stt', token: 'nonsense' } });
  await try_('a command before the token', { type: 'stt_result', payload: { text: 'hello' } });
  await try_('a web page', undefined, { origin: 'https://example.com' });
  const health = await ask(o.ports.health, 'GET', '/health');
  add({ health: '/health' }, { status: health.status, names: names(read(health.body)) });
  add({ health: '/else' }, { status: (await ask(o.ports.health, 'GET', '/else')).status });
}

export const outside = (work: string): Recording => ({
  name: 'outside',
  about: 'The whole program from outside: every situation of hearing and speaking, the window\'s port, a stranger at the door, start and end',
  async cases() {
    const cases: Case[] = [];
    const o = new Outside(path.join(work, 'outside'));
    const add = (input: unknown, out: unknown) => { cases.push({ in: input, out: plain(out, work) }); };
    try {
      await o.start();
      if (process.env['JARVIS_BRAIN_UNDER_TEST']) console.log(`  (the program under test: ${process.env['JARVIS_BRAIN_UNDER_TEST']})`);
      for (const role of ['tts', 'stt', 'wakeword'] as const) await o.comes(role);
      await o.quiet(1500);
      add({ about: 'the start' }, { said: o.told.tts, hearing: o.told.stt });
      await bridge(o, add);
      for (const scene of SCENES) add(scene, await o.play(scene));
      await window(o, add);
      o.type('exit');
      add({ about: '"exit" on the console' }, { ends: await o.ended() });
    } catch (e) {
      throw new Error(`${(e as Error).message}\nafter ${JSON.stringify(cases.at(-1)?.in)?.slice(0, 200)}\nthe program's last lines:\n${o.output.slice(-2500)}`);
    } finally { await o.stop(); }
    return cases;
  },
});
