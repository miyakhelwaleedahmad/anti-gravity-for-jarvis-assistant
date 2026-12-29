/** The door for the window and the self-aware layer, port 7790: every answer to a set of calls, the good ones and the ones that try something (system/controlCenter.ts, interfaceFeed.ts, mindFeed.ts): tests/record/recorder.ts. */

import * as http from 'http';
import type { Case, Recording } from './recorder.js';

/** method, path, body, and what is other than usual. `as`: who calls ("owner" has logged in, "layer" has the layer's key). */
interface Call { m?: string; p: string; body?: unknown; raw?: string; as?: 'owner' | 'layer' | 'nobody'; h?: Record<string, string>; host?: string; wait?: number }
type Step = Call | { do: string; [more: string]: unknown };

const TOKEN = 'the-owners-token';
const KEY = 'the-layers-key';
const get = (p: string, more: Partial<Call> = {}): Call => ({ p, ...more });
const post = (p: string, body: unknown = {}, more: Partial<Call> = {}): Call => ({ m: 'POST', p, body, ...more });
const action = (name: string, more: object = {}) => post('/api/action', { action: name, ...more });
const layer = (c: Call): Call => ({ ...c, as: 'layer' });
const picture = (more: object = {}) => ({ v: 1, boot: '<boot>', parts: [{ id: 'voice', standing: 'fails' }], tools: [{ name: 'files', standing: 'works', ok: 3, failed: 0, failuresInRow: 0, proof: 'little' }], ...more });
const scene = (more: object = {}) => ({ v: 1, app: 'Code', private: false, owner: 'here', fullScreen: false, ...more });

export const STORIES: Array<[string, Step[]]> = [
  ['the page', [get('/', { as: 'nobody' }), get('/app.js', { as: 'nobody' }), get('/app.css', { as: 'nobody' }), get('/index.html', { as: 'nobody' }), get('/../package.json', { as: 'nobody' }), { m: 'HEAD', p: '/', as: 'nobody' }, { m: 'POST', p: '/', body: {}, as: 'nobody' }, { m: 'PUT', p: '/api/status' }, { m: 'DELETE', p: '/api/view?name=voice' }]],
  ['who may in', [get('/api/status', { as: 'nobody' }), post('/api/login', { token: 'wrong' }, { as: 'nobody' }), post('/api/login', {}, { as: 'nobody' }), post('/api/login', { token: 5 }, { as: 'nobody' }), post('/api/login', { token: TOKEN }, { as: 'nobody' }), get('/api/status', { as: 'nobody', h: { cookie: 'jcc_session=abcdefghijklmnopqrstuvwxyz' } }), get('/api/status')]],
  ['five wrong tokens', [...Array.from({ length: 5 }, () => post('/api/login', { token: 'x' }, { as: 'nobody' })), post('/api/login', { token: TOKEN }, { as: 'nobody' }), get('/api/status')]],
  ['from somewhere else', [
    get('/', { as: 'nobody', host: 'evil.example:<port>' }), get('/', { as: 'nobody', host: '127.0.0.1' }), get('/', { as: 'nobody', host: 'localhost:<port>' }), get('/api/status', { host: '[::1]:<port>' }), post('/api/login', { token: TOKEN }, { as: 'nobody', h: { origin: 'http://evil.example' } }), post('/api/login', { token: TOKEN }, { as: 'nobody', h: { origin: 'null' } }),
    post('/api/login', { token: TOKEN }, { as: 'nobody', h: { origin: 'http://127.0.0.1:<port>' } }), post('/api/login', { token: TOKEN }, { as: 'nobody', h: { 'content-type': 'text/plain' } }), post('/api/stop', {}, { h: { origin: 'https://127.0.0.1:<port>' } }), get('/api/status', { h: { origin: 'http://evil.example' } })]],
  ['no second proof', [post('/api/stop', {}, { h: { 'x-csrf-token': '' } }), post('/api/stop', {}, { h: { 'x-csrf-token': 'wrong' } }), post('/api/logout'), get('/api/status'), post('/api/stop')]],
  ['a body that is none', [post('/api/action', undefined, { raw: '{"action":' }), post('/api/action', undefined, { raw: '[1]' }), post('/api/action', undefined, { raw: '' }), post('/api/action', undefined, { raw: '"stop"' }), post('/api/login', undefined, { raw: '{"token":', as: 'nobody' })]],
  ['what a button may do', [action('pause_goal', { goal: 'g1' }), action('resume_goal'), action('cancel_goal', { goal: 'x'.repeat(200) }), action('stop_agents', { which: 'one' }), action('disable_full_control'), action('speak_first', { to: 'off' }), action('speak_first', { to: 'useful', id: 'fw_1' }), action('improve', {}), action('improve', { to: 'done', id: 'iss-1' }), action('enable_full_control', { minutes: 30 }), action('enable_full_control', {}), action('enable_full_control', { minutes: 'many' }), action('delete_everything'), action('toString'), action('constructor'), post('/api/action', { action: 5 }), action('stop_agents', { tool: 'run_command' }), { do: 'tools fail' }, action('pause_goal'), get('/api/status'), { do: 'a key' }, get('/api/status')]],
  ['a message', [post('/api/message', { text: ' hello JARVIS ' }), post('/api/message', { text: '' }), post('/api/message', { text: ' ?! ' }), post('/api/message', {}), post('/api/message', { text: 'x'.repeat(4001) }), post('/api/message', { text: 'é'.repeat(4000) }), post('/api/message', { text: 'Exit' }), post('/api/message', { text: 'exit the room' }), { do: 'asks' }, post('/api/message', { text: 'yes' }), post('/api/stop'), { do: 'said' }]],
  ['the end', [post('/api/shutdown', {}), post('/api/shutdown', { sure: 'yes' }), post('/api/shutdown', { sure: true }), { do: 'said' }]],
  ['the screens', [get('/api/view?name=voice'), get('/api/view?name=broken'), get('/api/view?name=nothing'), get('/api/view'), get('/api/view?name=toString'), get('/api/view?name=slow%20one'), get('/api/view?name=voice', { as: 'nobody' }), get('/api/nothing'), post('/api/nothing')]],
  ['what is going on', [get('/api/live'), { do: 'state', state: 'EXECUTING', speaking: true }, get('/api/live?after=1&wait=0'), { do: 'asks' }, get('/api/live'), { do: 'outcome', status: 'completed' }, { do: 'alert', severity: 'warning', message: `it broke ${'x'.repeat(400)}` }, get('/api/live?after=-5&wait=x'), get('/api/live?after=abc'), get('/api/live', { as: 'nobody' })]],
  ['the layer asks', [layer(get('/api/mind/facts')), { do: 'call', tool: 'files', success: true }, { do: 'call', tool: 'files', success: false, error: 'it crashed' }, { do: 'call', tool: 'files', success: false, error: 'not found' }, { do: 'check', tool: 'files', status: 'verified' }, { do: 'check', tool: 'files', status: 'failed' }, { do: 'call', tool: 'unheard', success: true }, layer(get('/api/mind/facts?after=1&wait=0')), { do: 'part', state: 'failing', blockedBy: 'tts not connected' }, layer(get('/api/mind/facts'))]],
  ['who is not the layer', [get('/api/mind/facts'), get('/api/mind/facts', { as: 'nobody', h: { authorization: 'Bearer wrong' } }), get('/api/mind/facts', { as: 'nobody', h: { authorization: KEY } }), { ...layer(get('/api/mind/facts')), h: { origin: 'http://127.0.0.1:<port>' } }, layer(get('/api/status')), layer(post('/api/stop')), layer(get('/api/mind/nothing')), layer(post('/api/mind/facts'))]],
  ['a picture', [layer(post('/api/mind/picture', picture())), ...[{ v: 2 }, { boot: 'other' }, { parts: 5 }, { tools: null }, { parts: [{ id: 'voice', standing: 'sings' }] }, { parts: [{ id: 'nose', standing: 'works' }] }, { parts: [{ id: 'voice', standing: 'works' }, { id: 'voice', standing: 'works' }] }, { tools: [{ name: 'other', standing: 'works', ok: 1, failed: 0 }] }, { tools: [{ name: 'files', standing: 'works', ok: -1, failed: 0 }] }, { tools: [{ name: 'files', standing: 'works', ok: 1.5, failed: 0 }] }, { tools: [{ name: 'files', standing: 'works', ok: 1, failed: 0, proof: 'much' }] }, { tools: [{ name: 'files', standing: 'works', ok: 1, failed: 0 }] }, { tools: Array.from({ length: 401 }, () => ({})) }].map((more) => layer(post('/api/mind/picture', picture(more)))), layer(post('/api/mind/picture', undefined, { raw: 'no' })), { do: 'known' }]],
  ['a scene', [layer(post('/api/mind/scene', scene())), { do: 'known' }, ...[{ v: 0 }, { app: 'Mail - my secret <x>' }, { app: 'x'.repeat(41) }, { app: '' }, { app: 'Übung 2.0+' }, { app: null, private: true }, { owner: 'asleep' }, { private: 'no' }, { fullScreen: 1 }, { appSeconds: 60, ownerSeconds: 3600 }, { appSeconds: -1, ownerSeconds: 1e9 }].map((more) => layer(post('/api/mind/scene', scene(more)))), { do: 'known' }]],
  ['a subject', [...[{ kind: 'goal_due', about: 'g1' }, { kind: 'goal_due', about: 'g9' }, { kind: 'tool_stopped', about: 'files' }, { kind: 'tool_stopped', about: 'g1' }, { kind: 'while_away', about: '' , since: 5 }, { kind: 'while_away', about: 'x' }, { kind: 'song', about: '' }, { kind: 'goal_due', about: 5 }, { kind: 'goal_due', about: 'g1', since: 'now' }, { kind: 'goal_due', about: 'g1', boot: 'other' }, { kind: 'goal_due', about: 'g1', v: 2 }].map((more) => layer(post('/api/mind/suggest', { v: 1, boot: '<boot>', ...more }))), { do: 'offered' }]],
  ['repairs', [layer(post('/api/mind/improve', { v: 1, boot: '<boot>', propose: [], judged: [] })), layer(post('/api/mind/improve', { v: 1, boot: '<boot>', propose: 'x', judged: [] })), layer(post('/api/mind/improve', { v: 1, boot: 'other', propose: [], judged: [] }))]],
];

export const door = (): Recording => ({
  name: 'door',
  about: 'The door for the window and the self-aware layer: every answer to good calls and to those that try something',
  async cases() {
    const { startControlCenter } = await import('../../system/controlCenter.js');
    const { InterfaceFeed } = await import('../../system/interfaceFeed.js');
    const { MindFeed } = await import('../../system/mindFeed.js');
    const { scene: seen } = await import('../../core/scene.js');
    const { selfPicture } = await import('../../core/selfPicture.js');
    const cases: Case[] = [];
    for (const [about, steps] of STORIES) {
      let fails = false; let secret = ''; let approval: any; let state = 'IDLE'; let speaking = false;
      let part: any = { state: 'unknown', failuresInRow: 0 };
      const said: string[] = []; const offered: unknown[] = [];
      let change: (c: any) => void = () => {}; let on: any;
      const goals = [{ id: 'g1', dueAt: 5, needsYou: true, at: 6, ended: false }];
      const center = await startControlCenter({
        port: 0, token: TOKEN, mindKey: KEY, log: () => {}, openWindow: () => {}, shutDown: () => said.push('shut down'),
        extraStatus: () => ({ provider: 'groq', note: secret }),
        tools: { execute: async (tool, args) => (fails ? { success: false, error: `${tool} is not allowed` } : { success: true, output: `${tool} ${JSON.stringify(args)}` }) },
        feed: async () => new InterfaceFeed({ agentState: () => state, speaking: () => speaking, approval: () => approval, subscribe: (f) => { change = f; return () => {}; } }),
        views: async () => ({ views: { voice: () => ({ state: 'IDLE', key: `gsk_${'x'.repeat(30)}` }), broken: () => { throw new Error('goals are still loading'); }, 'slow one': async () => [1, null] }, close: () => {} }),
        message: { send: async (text) => { said.push(text); }, approvalWaits: async () => !!approval },
        mind: async () => new MindFeed({
          part: () => part, hasModelKey: () => false, tools: () => [{ name: 'files', off: false }, { name: 'dev', off: true }], goals: () => goals,
          suggest: async (kind, what, since) => { offered.push([kind, what, since]); return { taken: false, again: 'later', why: 'quiet hours' }; },
          improvements: { facts: () => ({ issues: [{ id: 'iss-1', kind: 'runtime', cameBack: 1, lately: [7] }], changes: [] }), accept: async (p: any) => (Array.isArray(p) ? undefined : 'not a list') } as never,
          subscribe: (f) => { on = f; return () => {}; },
        }),
      });
      const port = center.port;
      let boot = '';
      const put = (t: string) => t.replace(/<port>/g, String(port)).replace(/<boot>/g, boot);
      const send = (c: Call, cookie: string, csrf: string) => new Promise<Record<string, any>>((resolve, reject) => {
        const headers: Record<string, string> = { host: put(c.host ?? '127.0.0.1:<port>') };
        const text = c.raw ?? (c.body === undefined ? undefined : put(JSON.stringify(c.body)));
        if (c.as === undefined) { headers['cookie'] = cookie; if (c.m === 'POST') headers['x-csrf-token'] = csrf; }
        if (c.as === 'layer') headers['authorization'] = `Bearer ${KEY}`;
        if (text !== undefined) headers['content-type'] = 'application/json';
        for (const [k, v] of Object.entries(c.h ?? {})) headers[k] = put(v);
        const q = http.request({ host: '127.0.0.1', port, method: c.m ?? 'GET', path: c.p, headers }, (r) => {
          const parts: Buffer[] = [];
          r.on('data', (d) => parts.push(d)); r.on('end', () => resolve({ status: r.statusCode, headers: r.headers, body: Buffer.concat(parts).toString('utf8') }));
        });
        q.on('error', reject); q.end(text);
      });
      const login = await send(post('/api/login', { token: TOKEN }, { as: 'nobody' }), '', '');
      const cookie = String(login['headers']['set-cookie']).split(';')[0]!; const csrf = JSON.parse(login['body'])['csrf'];
      if (steps.some((s) => 'as' in s && s.as === 'layer')) boot = JSON.parse((await send(layer(get('/api/mind/facts')), '', ''))['body'])['boot'];
      const out: unknown[] = [];
      for (const s of steps) {
        if ('do' in s) {
          const m = s as any;
          if (s.do === 'tools fail') fails = true;
          else if (s.do === 'a key') { fails = false; secret = `gsk_${'x'.repeat(30)}`; }
          else if (s.do === 'asks') { approval = { id: 'apr_1', action: 'files.delete', target: 'a.txt', why: 'you asked', expectedEffect: 'it is gone', risk: 3, reversibility: 'yes', source: 'cli', strong: false, code: '1234', createdAt: Date.now() }; }
          else if (s.do === 'state') { state = m.state; speaking = m.speaking; change({ kind: 'state' }); }
          else if (s.do === 'outcome') change({ kind: 'outcome', status: m.status });
          else if (s.do === 'alert') change({ kind: 'alert', severity: m.severity, message: m.message });
          else if (s.do === 'call') on.call({ tool: m.tool, success: m.success, error: m.error, timestamp: 9 });
          else if (s.do === 'check') on.check({ tool: m.tool, status: m.status });
          else if (s.do === 'part') { part = { state: m.state, blockedBy: m.blockedBy, failuresInRow: 2, last: { at: 8, ok: false } }; }
          else if (s.do === 'said') { await new Promise((r) => setTimeout(r, 260)); out.push(said); }
          else if (s.do === 'offered') out.push(offered);
          else if (s.do === 'known') { const { at: _a, ...p } = (selfPicture() ?? {}) as any; const { at, ...c } = (seen() ?? {}) as any; const ago = (t: number | null) => (typeof t === 'number' ? Math.round((at - t) / 1000) : t); out.push({ picture: p, scene: { ...c, appSince: ago(c.appSince), ownerSince: ago(c.ownerSince) } }); }
          else throw new Error(`an unknown step ${s.do}`);
          continue;
        }
        const r = await send(s, cookie, csrf);
        const h = r['headers'];
        const kept = Object.fromEntries(['content-type', 'cache-control', 'x-content-type-options', 'x-frame-options', 'referrer-policy', 'content-security-policy', 'set-cookie'].flatMap((n) => (h[n] === undefined ? [] : [[n, String(h[n]).replace(/jcc_session=[\w-]{20,}/, 'jcc_session=<id>')]])));
        const isPage = /html|javascript|css/.test(kept['content-type'] ?? '');
        let body: any = r['body'];
        if (isPage) body = '<the file>';
        else if (body) {
          body = JSON.parse(body.split(boot || '\u0000').join('<boot>'));
          if (typeof body.csrf === 'string') body.csrf = '<csrf>';
          for (const name of ['now', 'since']) if (typeof body[name] === 'number') body[name] = 0;
          if (typeof body.boot === 'string') body.boot = '<boot>';
          for (const x of [body.outcome, body.alert, body.approval]) if (x && typeof x === 'object') for (const n of ['agoMs', 'ageMs']) if (n in x) x[n] = 0;
        }
        out.push({ status: r['status'], ...(out.length === 0 ? { headers: kept } : kept['set-cookie'] ? { cookie: kept['set-cookie'] } : {}), body });
      }
      await center.close();
      cases.push({ in: { about, steps: steps.map((s) => ({ ...s })) }, out });
    }
    return cases;
  },
});
