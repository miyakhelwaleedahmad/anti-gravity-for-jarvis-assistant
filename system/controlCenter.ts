/**
 * system/controlCenter.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A small local Control Center (OPS-01): a page on this PC that shows what
 * JARVIS is doing and offers a few actions. Off unless JARVIS_CONTROL_CENTER=1.
 *
 * What it does not do, on purpose:
 *   - listen anywhere but loopback (127.0.0.1 / ::1); any other host throws
 *   - show secrets: every answer passes the redactor, and the page never
 *     receives a key or token (the login token is typed by the owner)
 *   - run commands: there is no terminal and no free tool call; the actions
 *     are a fixed list. A message typed in the native window (/api/message)
 *     goes to JARVIS like a line typed in its own window, with all its checks
 *   - decide anything itself: each action runs through toolRegistryV2.execute,
 *     so the permission level, the risk engine and the approval gate apply as
 *     for a spoken request. A dangerous action (turning on full control) still
 *     asks for approval in the JARVIS console; a click does not approve it.
 *
 * Access:
 *   - the token in data/security/control_center_token (owner-only file, made
 *     at first start), or JARVIS_CONTROL_CENTER_TOKEN; typed on the login page
 *   - login gives an HttpOnly, SameSite=Strict session cookie (30 min idle)
 *     and a CSRF token; every POST needs both, a JSON body, and no foreign
 *     Origin. The Host header must name this loopback port (DNS rebinding).
 *   - five wrong tokens a minute, then logins are refused for that minute
 *   - the self-aware layer (system/mindFeed.ts) has a key of its own, in
 *     data/security/mind_key: it opens /api/mind/ and nothing else
 */

import * as crypto from 'crypto';
import * as fs from 'fs';
import * as http from 'http';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { knowScene } from '../core/scene.js';
import { knowSelfPicture } from '../core/selfPicture.js';
import { dataRoot } from '../core/workspaceRoot.js';
import { redact, redactDeep } from '../security/redactor.js';
import { assertLoopbackBind } from '../security/remoteAccess.js';
import { FEED_MAX_WAIT_MS, InterfaceFeed, jarvisSources } from './interfaceFeed.js';
import { approvalWaits, jarvisViews, readView, sendToJarvis, type ViewSet } from './interfaceViews.js';
import { jarvisMindSources, MIND_MAX_WAIT_MS, MindFeed } from './mindFeed.js';
import { hasNoWords } from '../core/cliInput.js';
import { openInterfaceWindow } from './interfaceWindow.js';
import { startMind } from './mindProgram.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

export const CONTROL_CENTER_DEFAULT_PORT = 7790;
const LOOPBACK_HOSTS = new Set(['127.0.0.1', '::1']);
const SESSION_IDLE_MS = 30 * 60_000;
const MAX_BODY_BYTES = 16 * 1024;
/** A picture names every tool. */
const MAX_PICTURE_BYTES = 64 * 1024;
const MAX_MESSAGE = 4000;
const LOGIN_LIMIT = 5;
const LOGIN_WINDOW_MS = 60_000;

/** The actions the page may ask for, and how each maps to a registry tool. */
export const CONTROL_CENTER_ACTIONS: Record<string, { tool: string; args: (body: Record<string, unknown>) => Record<string, unknown> }> = {
  pause_goal: { tool: 'goal_control', args: (b) => ({ action: 'pause', goal: String(b['goal'] ?? 'latest').slice(0, 120) }) },
  resume_goal: { tool: 'goal_control', args: (b) => ({ action: 'resume', goal: String(b['goal'] ?? 'latest').slice(0, 120) }) },
  cancel_goal: { tool: 'goal_control', args: (b) => ({ action: 'cancel', goal: String(b['goal'] ?? 'latest').slice(0, 120) }) },
  stop_agents: { tool: 'cancel_agent_task', args: () => ({ which: 'all' }) },
  disable_full_control: { tool: 'disable_full_control_session', args: () => ({}) },
  speak_first: { tool: 'speak_first', args: (b) => ({ action: String(b['to'] ?? 'status').slice(0, 20), ...(b['id'] ? { id: String(b['id']).slice(0, 60) } : {}) }) },
  improve: { tool: 'improvements', args: (b) => ({ action: String(b['to'] ?? 'list').slice(0, 20), ...(b['id'] ? { id: String(b['id']).slice(0, 80) } : {}) }) },
  enable_full_control: { tool: 'enable_full_control_session', args: (b) => ({ action: 'enable', durationMinutes: Number(b['minutes'] ?? 10) }) },
};

export interface ToolRunner {
  execute(tool: string, args: Record<string, unknown>): Promise<{ success: boolean; output?: string; error?: string }>;
}

export interface ControlCenterOptions {
  host?: string;
  port?: number;
  token?: string;
  tools?: ToolRunner;
  /** Extra read-only status (LLM provider state). Redacted before it is sent. */
  extraStatus?: () => Promise<Record<string, unknown>> | Record<string, unknown>;
  /** The live feed of the native window; JARVIS's own by default, made at the first request. */
  feed?: () => Promise<InterfaceFeed>;
  /** The native window's screens; JARVIS's own by default, made at the first request. */
  views?: () => Promise<ViewSet>;
  /** Where a message typed in the window goes; JARVIS by default. */
  message?: { send(text: string): Promise<void>; approvalWaits(): Promise<boolean> };
  /** The self-aware layer's key; its own kept one by default. */
  mindKey?: string;
  /** The self-aware layer's feed; JARVIS's own by default, made at the first request. */
  mind?: () => Promise<MindFeed>;
  /** Opens JARVIS's own programs once this listens (system/interfaceWindow.ts and mindProgram.ts by default). */
  openWindow?: (port: number) => void;
  /** Shuts JARVIS down; by default the same as Ctrl+C in its own window. */
  shutDown?: () => void;
  log?: (message: string) => void;
}

function securityFile(name: string): string {
  return path.join(dataRoot(path.resolve(__dirname, '..')), 'data', 'security', name);
}

export function controlCenterTokenFile(): string {
  return securityFile('control_center_token');
}

export function mindKeyFile(): string {
  return securityFile('mind_key');
}

/** The secret kept in `file`; a random one is made the first time. Never logged. */
function keptSecret(file: string): string {
  let secret = '';
  try { secret = fs.readFileSync(file, 'utf8').trim(); } catch { /* not made yet */ }
  if (!secret) {
    secret = crypto.randomBytes(24).toString('base64url');
    fs.mkdirSync(path.dirname(file), { recursive: true });
    try {
      fs.writeFileSync(file, secret, { encoding: 'utf8', mode: 0o600, flag: 'wx' });
    } catch {
      secret = fs.readFileSync(file, 'utf8').trim();
    }
  }
  return secret;
}

/** The login token: JARVIS_CONTROL_CENTER_TOKEN, else a kept random one. Never logged. */
export function getControlCenterToken(env: NodeJS.ProcessEnv = process.env): string {
  return env['JARVIS_CONTROL_CENTER_TOKEN']?.trim() || keptSecret(controlCenterTokenFile());
}

/** The self-aware layer's key: only from its file. */
export function getMindKey(): string {
  return keptSecret(mindKeyFile());
}

function sameSecret(a: string, b: string): boolean {
  const ha = crypto.createHash('sha256').update(a).digest();
  const hb = crypto.createHash('sha256').update(b).digest();
  return crypto.timingSafeEqual(ha, hb) && a.length === b.length;
}

interface Session { id: string; csrf: string; lastSeen: number }

export interface ControlCenter {
  server: http.Server;
  port: number;
  close(): Promise<void>;
}

export async function startControlCenter(opts: ControlCenterOptions = {}): Promise<ControlCenter> {
  const host = opts.host ?? '127.0.0.1';
  if (!LOOPBACK_HOSTS.has(host)) {
    throw new Error(`The Control Center listens only on 127.0.0.1 or ::1, not "${host}".`);
  }
  assertLoopbackBind(host, 'The Control Center');
  const token = opts.token ?? getControlCenterToken();
  // Port 0 is "any free port": a test, which names its own key.
  const mindKey = opts.mindKey ?? (opts.port === 0 ? undefined : getMindKey());
  const log = opts.log ?? ((m: string) => console.log(m));
  const tools: ToolRunner = opts.tools ?? (await import('../core/toolRegistryV2.js')).toolRegistryV2 as unknown as ToolRunner;
  const sessions = new Map<string, Session>();
  let loginFailures: number[] = [];
  let port = opts.port ?? CONTROL_CENTER_DEFAULT_PORT;
  let feed: Promise<InterfaceFeed> | undefined;
  let views: Promise<ViewSet> | undefined;
  let mind: Promise<MindFeed> | undefined;
  const makeFeed = opts.feed ?? (async () => new InterfaceFeed(await jarvisSources()));

  const send = (res: http.ServerResponse, status: number, body: unknown, headers: Record<string, string> = {}) => {
    const isText = typeof body === 'string';
    res.writeHead(status, {
      'Content-Type': isText ? headers['Content-Type'] ?? 'text/plain; charset=utf-8' : 'application/json; charset=utf-8',
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
      'X-Frame-Options': 'DENY',
      'Referrer-Policy': 'no-referrer',
      'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'",
      ...headers,
    });
    res.end(isText ? body : JSON.stringify(redactDeep(body)));
  };

  const sessionOf = (req: http.IncomingMessage): Session | undefined => {
    const cookie = String(req.headers.cookie ?? '');
    const id = /(?:^|;\s*)jcc_session=([A-Za-z0-9_-]{20,})/.exec(cookie)?.[1];
    if (!id) return undefined;
    const s = sessions.get(id);
    if (!s) return undefined;
    if (Date.now() - s.lastSeen > SESSION_IDLE_MS) { sessions.delete(id); return undefined; }
    s.lastSeen = Date.now();
    return s;
  };

  const hostAllowed = (req: http.IncomingMessage) => {
    const h = String(req.headers.host ?? '');
    return h === `127.0.0.1:${port}` || h === `localhost:${port}` || h === `[::1]:${port}`;
  };
  const originAllowed = (req: http.IncomingMessage) => {
    const o = req.headers.origin;
    if (o === undefined) return true;
    return o === `http://127.0.0.1:${port}` || o === `http://localhost:${port}` || o === `http://[::1]:${port}`;
  };

  const readJson = (req: http.IncomingMessage, most = MAX_BODY_BYTES): Promise<Record<string, unknown> | null> => new Promise((resolve) => {
    let size = 0;
    const chunks: Buffer[] = [];
    req.on('data', (c: Buffer) => {
      size += c.length;
      if (size > most) { resolve(null); req.destroy(); return; }
      chunks.push(c);
    });
    req.on('end', () => {
      try {
        const v = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
        resolve(v && typeof v === 'object' && !Array.isArray(v) ? v : null);
      } catch { resolve(null); }
    });
    req.on('error', () => resolve(null));
  });

  const status = async () => {
    const run = async (tool: string, args: Record<string, unknown>) => {
      try {
        const r = await tools.execute(tool, args);
        return r.success ? String(r.output ?? '') : `unavailable: ${String(r.error ?? 'failed').slice(0, 120)}`;
      } catch (err) {
        return `unavailable: ${redact(err instanceof Error ? err.message : String(err)).slice(0, 120)}`;
      }
    };
    return {
      permissions: await run('get_permission_status', {}),
      goals: await run('goal_status', {}),
      agents: await run('agent_status', { question: 'summary' }),
      ...(opts.extraStatus ? { model: await opts.extraStatus() } : {}),
      actions: Object.keys(CONTROL_CENTER_ACTIONS),
    };
  };

  /** `after` and `wait` of a question that may be held open, and whether its caller left. */
  const held = (url: URL, res: http.ServerResponse, maxWait: number) => {
    const number = (name: string, max: number) => {
      const n = Number(url.searchParams.get(name) ?? 0);
      return Number.isFinite(n) ? Math.min(Math.max(Math.trunc(n), 0), max) : 0;
    };
    const gone = new AbortController();
    res.on('close', () => gone.abort());
    return { after: number('after', Number.MAX_SAFE_INTEGER), wait: number('wait', maxWait), gone: gone.signal };
  };

  /** The self-aware layer: its own key, four addresses, nothing else. */
  const answerMind = async (req: http.IncomingMessage, res: http.ServerResponse, url: URL) => {
    // A program on this PC names no origin; a web page always does.
    if (req.headers.origin !== undefined) return send(res, 403, { error: 'Not for web pages.' });
    const given = /^Bearer (.+)$/.exec(String(req.headers.authorization ?? ''))?.[1] ?? '';
    if (!mindKey || !given || !sameSecret(given, mindKey)) return send(res, 401, { error: 'Wrong key.' });
    const feedOf = async () => {
      mind ??= (opts.mind ?? (async () => new MindFeed(await jarvisMindSources())))()
        .then((m) => { knowSelfPicture(() => m.picture()); knowScene(() => m.scene()); return m; })
        .catch((err) => { mind = undefined; throw err; });
      return mind;
    };
    if (req.method === 'GET' && url.pathname === '/api/mind/facts') {
      const { after, wait, gone } = held(url, res, MIND_MAX_WAIT_MS);
      const facts = await (await feedOf()).facts(after, wait, gone);
      return gone.aborted ? undefined : send(res, 200, facts);
    }
    if (req.method === 'POST' && (url.pathname === '/api/mind/picture' || url.pathname === '/api/mind/scene')) {
      const to = await feedOf();
      const body = await readJson(req, MAX_PICTURE_BYTES);
      const problem = url.pathname === '/api/mind/scene' ? to.acceptScene(body) : to.accept(body);
      return problem ? send(res, 400, { error: `Not taken: ${problem}.` }) : send(res, 200, { ok: true });
    }
    if (req.method === 'POST' && url.pathname === '/api/mind/suggest') {
      const answer = await (await feedOf()).suggest(await readJson(req));
      return answer ? send(res, 200, answer) : send(res, 400, { error: 'Not taken: not a subject.' });
    }
    if (req.method === 'POST' && url.pathname === '/api/mind/improve') {
      const problem = await (await feedOf()).improve(await readJson(req, MAX_PICTURE_BYTES));
      return problem ? send(res, 400, { error: `Not taken: ${problem}.` }) : send(res, 200, { ok: true });
    }
    return send(res, 404, { error: 'Not found.' });
  };

  const server = http.createServer(async (req, res) => {
    try {
      if (!hostAllowed(req)) return send(res, 421, { error: 'Wrong host.' });
      const url = new URL(req.url ?? '/', `http://127.0.0.1:${port}`);
      const method = req.method ?? 'GET';

      if (method === 'GET' && url.pathname === '/') {
        return send(res, 200, fs.readFileSync(path.join(__dirname, 'controlCenter', 'index.html'), 'utf8'), { 'Content-Type': 'text/html; charset=utf-8' });
      }
      if (method === 'GET' && (url.pathname === '/app.js' || url.pathname === '/app.css')) {
        const file = url.pathname.slice(1);
        const type = file.endsWith('.js') ? 'text/javascript; charset=utf-8' : 'text/css; charset=utf-8';
        return send(res, 200, fs.readFileSync(path.join(__dirname, 'controlCenter', file), 'utf8'), { 'Content-Type': type });
      }

      if (method === 'POST') {
        if (!originAllowed(req)) return send(res, 403, { error: 'Requests from other sites are refused.' });
        if (!String(req.headers['content-type'] ?? '').toLowerCase().startsWith('application/json')) {
          return send(res, 415, { error: 'Send JSON.' });
        }
      }

      if (method === 'POST' && url.pathname === '/api/login') {
        const now = Date.now();
        loginFailures = loginFailures.filter((t) => now - t < LOGIN_WINDOW_MS);
        if (loginFailures.length >= LOGIN_LIMIT) return send(res, 429, { error: 'Too many wrong tokens. Wait a minute.' });
        const body = await readJson(req);
        const given = typeof body?.['token'] === 'string' ? body['token'] : '';
        if (!given || !sameSecret(given, token)) {
          loginFailures.push(now);
          log('[ControlCenter] Refused a login with a wrong token.');
          return send(res, 401, { error: 'Wrong token.' });
        }
        const s: Session = { id: crypto.randomBytes(24).toString('base64url'), csrf: crypto.randomBytes(24).toString('base64url'), lastSeen: now };
        sessions.set(s.id, s);
        log('[ControlCenter] Owner logged in.');
        return send(res, 200, { csrf: s.csrf }, { 'Set-Cookie': `jcc_session=${s.id}; HttpOnly; SameSite=Strict; Path=/; Max-Age=${SESSION_IDLE_MS / 1000}` });
      }

      if (!url.pathname.startsWith('/api/')) return send(res, 404, { error: 'Not found.' });
      if (url.pathname.startsWith('/api/mind/')) return await answerMind(req, res, url);
      const session = sessionOf(req);
      if (!session) return send(res, 401, { error: 'Log in first.' });

      if (method === 'GET' && url.pathname === '/api/status') return send(res, 200, await status());

      // What JARVIS is doing now, for the native window (system/interfaceFeed.ts). Reading only.
      if (method === 'GET' && url.pathname === '/api/live') {
        const { after, wait, gone } = held(url, res, FEED_MAX_WAIT_MS);
        // A start that failed is tried again at the next request.
        feed ??= makeFeed().catch((err) => { feed = undefined; throw err; });
        const live = await (await feed).live(after, wait, gone);
        if (gone.aborted) return;
        return live ? send(res, 200, live) : send(res, 429, { error: 'Too many windows are waiting.' });
      }

      if (method === 'GET' && url.pathname === '/api/view') {
        views ??= (opts.views ?? jarvisViews)().catch((err) => { views = undefined; throw err; });
        const view = await readView((await views).views, url.searchParams.get('name') ?? '');
        return view ? send(res, 200, view) : send(res, 404, { error: 'There is no such screen.' });
      }

      if (method !== 'POST') return send(res, 405, { error: 'Not allowed.' });
      const csrf = String(req.headers['x-csrf-token'] ?? '');
      if (!csrf || !sameSecret(csrf, session.csrf)) return send(res, 403, { error: 'Missing or wrong CSRF token.' });

      if (url.pathname === '/api/logout') {
        sessions.delete(session.id);
        return send(res, 200, { ok: true }, { 'Set-Cookie': 'jcc_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0' });
      }
      // A message typed in the window: the same as a line typed in JARVIS's own
      // window, with the same risk checks. It is never the answer to an approval.
      if (url.pathname === '/api/message') {
        const body = await readJson(req);
        const text = typeof body?.['text'] === 'string' ? body['text'].trim() : '';
        if (!text || hasNoWords(text)) return send(res, 400, { error: 'Type a message first.' });
        if (text.length > MAX_MESSAGE) return send(res, 400, { error: `A message can have at most ${MAX_MESSAGE} characters.` });
        if (/^(?:exit|quit)$/i.test(text)) return send(res, 409, { error: 'JARVIS is not stopped from here. Type exit in its own window.' });
        const message = opts.message ?? { send: sendToJarvis, approvalWaits };
        if (await message.approvalWaits()) return send(res, 409, { error: 'JARVIS is waiting for your approval. Answer that first.' });
        log(`[ControlCenter] Message from the window (${text.length} characters).`);
        message.send(text).catch((err) => log(`[ControlCenter] The message failed: ${redact(err instanceof Error ? err.message : String(err)).slice(0, 200)}`));
        return send(res, 202, { accepted: true });
      }
      // The same as saying or typing "stop". Allowed while an approval waits:
      // the request is then withdrawn, which counts as not approved.
      if (url.pathname === '/api/stop') {
        log('[ControlCenter] Stop, from the window.');
        (opts.message?.send ?? sendToJarvis)('stop').catch((err) => log(`[ControlCenter] Stop failed: ${redact(err instanceof Error ? err.message : String(err)).slice(0, 200)}`));
        return send(res, 202, { accepted: true });
      }
      if (url.pathname === '/api/shutdown') {
        const body = await readJson(req);
        if (body?.['sure'] !== true) return send(res, 400, { error: 'Not confirmed.' });
        log('[ControlCenter] Shut down, from the window.');
        send(res, 202, { accepted: true });
        // After the answer is out: shutting down closes this server.
        setTimeout(opts.shutDown ?? (() => { process.emit('SIGINT'); }), 200);
        return;
      }
      if (url.pathname === '/api/action') {
        const body = await readJson(req);
        const name = typeof body?.['action'] === 'string' ? body['action'] : '';
        const action = Object.prototype.hasOwnProperty.call(CONTROL_CENTER_ACTIONS, name) ? CONTROL_CENTER_ACTIONS[name] : undefined;
        if (!body || !action) return send(res, 403, { error: 'That action is not offered here.' });
        log(`[ControlCenter] Action "${name}" → ${action.tool} (through the registry).`);
        const result = await tools.execute(action.tool, action.args(body));
        return send(res, result.success ? 200 : 409, { success: result.success, output: String(result.output ?? '').slice(0, 2000), error: result.error });
      }
      return send(res, 404, { error: 'Not found.' });
    } catch (err) {
      log(`[ControlCenter] Request failed: ${redact(err instanceof Error ? err.message : String(err)).slice(0, 200)}`);
      if (!res.headersSent) send(res, 500, { error: 'The Control Center could not answer.' });
    }
  });

  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, host, () => { server.off('error', reject); resolve(); });
  });
  const address = server.address();
  if (address && typeof address === 'object') port = address.port;
  log(`[ControlCenter] Listening on http://${host === '::1' ? '[::1]' : host}:${port} (this PC only).`);
  // Port 0 is "any free port": a test, not the owner's JARVIS.
  if (opts.openWindow) opts.openWindow(port);
  else if (opts.port !== 0) {
    openInterfaceWindow({ port, log });
    startMind({ port, log });
  }
  return {
    server,
    port,
    close: async () => {
      sessions.clear();
      if (mind) { knowSelfPicture(undefined); knowScene(undefined); }
      const closed = new Promise<void>((resolve) => server.close(() => resolve()));
      for (const part of [feed, views, mind]) if (part) await part.then((p) => p.close(), () => { /* it never started */ });
      server.closeAllConnections?.();
      await closed;
    },
  };
}
