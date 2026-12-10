/**
 * tests/navigateStartsChromeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "Open your Chrome and open YouTube" (owner's PC, 2026-12-10): browser_navigate
 * answered "JARVIS's own Chrome is not running, so no tab was changed (it
 * starts when JARVIS opens a page)" and opened nothing. It looked for a tab
 * with checkedChromePort(), which never starts Chrome; browser_tab "new" and
 * open_app start it (jarvisChrome.ensure()). Opening an address now starts
 * JARVIS's own Chrome the same way (control/browserAgent.ts).
 *
 *   1. Chrome not running, browser_navigate go with no tab named: JARVIS's
 *      Chrome is started once and the page is opened and checked
 *   2. Chrome already running: nothing is started again
 *   3. JARVIS_CHROME_AUTOSTART=off: nothing is started, and the reply says
 *      that setting is why
 *   4. unchanged: back, forward, reload, or go into a named tab, start
 *      nothing (there is no such page or tab in a Chrome that is not running)
 *
 * Chrome is a fake DevTools server started by a fake launcher; nothing is
 * started or opened on this machine.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { randomUUID } from 'crypto';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-navigate-starts-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
const profile = path.join(workspace, 'jarvis-chrome-profile');
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_PROFILE'] = profile;
delete process.env['JARVIS_CHROME_AUTOSTART'];
delete process.env['JARVIS_CDP_PORT'];
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const { VISIBILITY_SCRIPT, PAGE_STATE_SCRIPT } = await import('../perception/cdpScripts.js');
const { WebSocketServer } = await import('ws');

// ── A fake Chrome: DevTools HTTP endpoints, browser and page WebSockets ─────
interface FakePage { id: string; type: 'page'; title: string; url: string; webSocketDebuggerUrl: string; visible: boolean; timeOrigin: number }
interface FakeChrome { port: number; socketPath: string; pages: FakePage[]; navigated: string[]; stop(): Promise<void> }
const fakes: FakeChrome[] = [];

async function fakeChrome(): Promise<FakeChrome> {
  const chrome: FakeChrome = { port: 0, socketPath: `/devtools/browser/${randomUUID()}`, pages: [], navigated: [], stop: async () => undefined };
  const page = (url: string, title: string): FakePage => {
    const id = randomUUID().replace(/-/g, '').slice(0, 16).toUpperCase();
    return { id, type: 'page', title, url, visible: true, timeOrigin: Date.now(), webSocketDebuggerUrl: `ws://127.0.0.1:${chrome.port}/devtools/page/${id}` };
  };
  const server = http.createServer((req, res) => {
    const u = new URL(req.url ?? '/', 'http://x');
    const json = (body: unknown) => { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify(body)); };
    if (u.pathname === '/json/version') return json({ Browser: 'FakeChrome/1', 'Protocol-Version': '1.3', webSocketDebuggerUrl: `ws://127.0.0.1:${chrome.port}${chrome.socketPath}` });
    if (u.pathname === '/json/list' || u.pathname === '/json') return json(chrome.pages.map(({ visible: _v, timeOrigin: _t, ...p }) => p));
    const m = /^\/json\/activate\/(.+)$/.exec(u.pathname);
    if (m) return res.end('Target activated');
    res.statusCode = 404; res.end();
  });
  const wss = new WebSocketServer({ noServer: true });
  const sockets = new Set<net.Socket>();
  server.on('connection', (s) => { sockets.add(s); s.on('close', () => sockets.delete(s)); });
  server.on('upgrade', (req, socket, head) => {
    const pageId = /^\/devtools\/page\/(.+)$/.exec(req.url ?? '')?.[1];
    if (req.url !== chrome.socketPath && !pageId) { socket.destroy(); return; }
    wss.handleUpgrade(req, socket, head, (ws) => {
      ws.on('message', (data) => {
        const msg = JSON.parse(String(data));
        const p = chrome.pages.find((q) => q.id === pageId);
        let result: unknown = {};
        if (msg.method === 'Page.getFrameTree') result = { frameTree: { frame: { id: `frame-${pageId}` } } };
        else if (msg.method === 'Page.createIsolatedWorld') result = { executionContextId: 1 };
        else if (msg.method === 'Page.navigate' && p) {
          p.url = String(msg.params?.url ?? '');
          p.title = 'YouTube';
          p.timeOrigin = Date.now() + 1;
          chrome.navigated.push(p.url);
        } else if (msg.method === 'Runtime.evaluate') {
          const expr = String(msg.params?.expression ?? '');
          result = { result: { value: expr === VISIBILITY_SCRIPT ? 'visible'
            : expr === PAGE_STATE_SCRIPT ? { url: p?.url ?? '', title: p?.title ?? '', readyState: 'complete', timeOrigin: p?.timeOrigin ?? 0, visibility: 'visible', scrollY: 0 }
              : {} } };
        }
        ws.send(JSON.stringify({ id: msg.id, result }));
      });
    });
  });
  chrome.stop = async () => {
    for (const c of wss.clients) c.terminate();
    for (const s of sockets) s.destroy();
    await new Promise<void>((r) => server.close(() => r()));
  };
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
  chrome.port = (server.address() as net.AddressInfo).port;
  chrome.pages.push(page('about:blank', 'New Tab'));
  fakes.push(chrome);
  return chrome;
}

// ── The launcher: records each start, and "starts" a fake Chrome ────────────
const launches: string[][] = [];
const { jarvisChrome } = await import('../control/jarvisChrome.js');
Object.assign((jarvisChrome as unknown as { deps: Record<string, unknown> }).deps, {
  findBinary: () => '/fake/chrome',
  startTimeoutMs: 5_000,
  launch: (_binary: string, args: string[]) => {
    launches.push(args);
    void fakeChrome().then((c) => {
      fs.mkdirSync(profile, { recursive: true });
      fs.writeFileSync(path.join(profile, 'DevToolsActivePort'), `${c.port}\n${c.socketPath}`);
    });
    return { exitCode: () => null };
  },
});

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
registerAllTools();
async function run(args: Record<string, unknown>) {
  const r = await toolRegistryV2.execute('browser_navigate', args);
  return { success: r.success, text: `${r.output ?? ''} ${r.error ?? ''}` };
}

console.log('\n=== Opening an address starts JARVIS\'s own Chrome ===\n');

try {
  // 4. Unchanged: these need a page or tab that a Chrome that is not running cannot have.
  for (const args of [{ action: 'back' }, { action: 'reload' }, { action: 'go', url: 'https://www.youtube.com/', tab: 'gmail' }]) {
    const r = await run(args);
    ok(`4. ${JSON.stringify(args)} with Chrome not running: nothing is started`, launches.length === 0 && !r.success, r.text.slice(0, 120));
  }

  // 3. The owner turned starting off.
  process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
  {
    const r = await run({ action: 'go', url: 'https://www.youtube.com/' });
    ok('3. JARVIS_CHROME_AUTOSTART=off: nothing is started', launches.length === 0 && !r.success, r.text.slice(0, 120));
    ok('3. …and the reply says that setting is why', /JARVIS_CHROME_AUTOSTART is off/.test(r.text), r.text.slice(0, 200));
  }
  delete process.env['JARVIS_CHROME_AUTOSTART'];

  // 1. The owner's case: open YouTube while JARVIS's Chrome is not running.
  {
    const r = await run({ action: 'go', url: 'https://www.youtube.com/' });
    ok('1. Chrome not running: JARVIS\'s own Chrome is started, once', launches.length === 1 && launches[0]!.some((a) => a === `--user-data-dir=${profile}`), JSON.stringify(launches));
    ok('1. …the address is opened in it', fakes[0]?.navigated.includes('https://www.youtube.com/') === true, JSON.stringify(fakes[0]?.navigated));
    ok("1. …and the result is a success, checked on the page", r.success && /"status": "verified"/.test(r.text), r.text.replace(/\s+/g, " ").slice(0, 300));
  }

  // 2. Already running: used as it is.
  {
    const r = await run({ action: 'go', url: 'https://www.youtube.com/results?search_query=sanam+re' });
    ok('2. Chrome already running: nothing is started again', launches.length === 1, String(launches.length));
    ok('2. …and the address is opened in it', r.success && fakes[0]?.navigated.at(-1) === 'https://www.youtube.com/results?search_query=sanam+re', r.text.slice(0, 200));
  }
} finally {
  for (const f of fakes) await f.stop().catch(() => undefined);
  try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
