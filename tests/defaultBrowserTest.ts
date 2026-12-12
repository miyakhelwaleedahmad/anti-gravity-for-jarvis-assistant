/**
 * tests/defaultBrowserTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase B (owner's decision, 2026-12-11): a default browser, chosen by voice.
 *
 *   1. With nothing saved, the default is the owner's everyday Chrome.
 *   2. "Open YouTube" opens it in the everyday Chrome: Chrome's own program
 *      with the address only (no JARVIS profile, no debugging port); JARVIS's
 *      Chrome is not started.
 *   3. "… in JARVIS Chrome" uses JARVIS's Chrome; "… in my Chrome" the
 *      everyday one, whatever the default.
 *   4. Never a silent switch: while the everyday Chrome is the browser of the
 *      task, a tool that works only in JARVIS's Chrome (YouTube search, open
 *      a tab, go to an address, list or read tabs) does nothing there and says
 *      so honestly; "… in JARVIS Chrome" still works. Outside a request
 *      (background readers) nothing changes.
 *   5. browser_settings: which browser is the default; set it by voice. The
 *      choice is saved in the existing settings file (data/models/
 *      model-selection.json), survives a restart, and the model choices in
 *      that file are kept, and kept again when a model is changed.
 *   6. An agent cannot change the default.
 *   7. The planner is offered browser_settings for those requests.
 *
 * Every dependency is a stand-in: JARVIS's Chrome is a fake DevTools server
 * started by a fake launcher; the everyday Chrome's launch is recorded, not run.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { randomUUID } from 'crypto';
import { fileURLToPath } from 'url';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-default-browser-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
const profile = path.join(workspace, 'jarvis-chrome-profile');
const chromeExe = path.join(workspace, 'chrome.exe');
fs.writeFileSync(chromeExe, '');
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_PROFILE'] = profile;
process.env['JARVIS_CHROME_PATH'] = chromeExe;
delete process.env['JARVIS_CHROME_AUTOSTART'];
delete process.env['JARVIS_CDP_PORT'];
process.chdir(workspace);
const settingsFile = path.join(workspace, 'data', 'models', 'model-selection.json');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
async function load<T>(spec: string): Promise<T | undefined> {
  try { return (await import(spec)) as T; } catch (err) { console.error(`  (cannot load ${spec}: ${(err as Error).message.split('\n')[0]})`); return undefined; }
}

(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';
const { VISIBILITY_SCRIPT, PAGE_STATE_SCRIPT } = await import('../perception/cdpScripts.js');
const { WebSocketServer } = await import('ws');

// ── JARVIS's Chrome: a fake DevTools server, started by a fake launcher ─────
interface FakePage { id: string; type: 'page'; title: string; url: string; webSocketDebuggerUrl: string }
const fakes: Array<{ stop(): Promise<void>; pages: FakePage[] }> = [];
async function fakeChrome() {
  const socketPath = `/devtools/browser/${randomUUID()}`;
  const chrome = { port: 0, socketPath, pages: [] as FakePage[], stop: async () => undefined as void };
  const page = (url: string): FakePage => {
    const id = randomUUID().replace(/-/g, '').slice(0, 16).toUpperCase();
    return { id, type: 'page', title: url, url, webSocketDebuggerUrl: `ws://127.0.0.1:${chrome.port}/devtools/page/${id}` };
  };
  const server = http.createServer((req, res) => {
    const u = new URL(req.url ?? '/', 'http://x');
    const json = (body: unknown) => { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify(body)); };
    if (u.pathname === '/json/version') return json({ Browser: 'FakeChrome/1', 'Protocol-Version': '1.3', webSocketDebuggerUrl: `ws://127.0.0.1:${chrome.port}${socketPath}` });
    if (u.pathname === '/json/list' || u.pathname === '/json') return json(chrome.pages);
    if (u.pathname === '/json/new') { const p = page(decodeURIComponent(u.search.slice(1)) || 'about:blank'); chrome.pages.unshift(p); return json(p); }
    const m = /^\/json\/(activate|close)\/(.+)$/.exec(u.pathname);
    if (m) { if (m[1] === 'close') chrome.pages = chrome.pages.filter((p) => p.id !== m[2]); return res.end('ok'); }
    res.statusCode = 404; res.end();
  });
  const wss = new WebSocketServer({ noServer: true });
  const sockets = new Set<net.Socket>();
  server.on('connection', (s) => { sockets.add(s); s.on('close', () => sockets.delete(s)); });
  server.on('upgrade', (req, socket, head) => {
    const pageId = /^\/devtools\/page\/(.+)$/.exec(req.url ?? '')?.[1];
    if (req.url !== socketPath && !pageId) { socket.destroy(); return; }
    wss.handleUpgrade(req, socket, head, (ws) => {
      ws.on('message', (data) => {
        const msg = JSON.parse(String(data));
        const p = chrome.pages.find((q) => q.id === pageId);
        let result: unknown = {};
        if (msg.method === 'Page.getFrameTree') result = { frameTree: { frame: { id: `frame-${pageId}` } } };
        else if (msg.method === 'Page.createIsolatedWorld') result = { executionContextId: 1 };
        else if (msg.method === 'Runtime.evaluate') {
          const expr = String(msg.params?.expression ?? '');
          result = { result: { value: expr === VISIBILITY_SCRIPT ? 'visible'
            : expr === PAGE_STATE_SCRIPT ? { url: p?.url ?? '', title: p?.title ?? '', readyState: 'complete', timeOrigin: 1, visibility: 'visible', scrollY: 0 } : {} } };
        }
        ws.send(JSON.stringify({ id: msg.id, result }));
      });
    });
  });
  chrome.stop = async () => { for (const c of wss.clients) c.terminate(); for (const s of sockets) s.destroy(); await new Promise<void>((r) => server.close(() => r())); };
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
  chrome.port = (server.address() as net.AddressInfo).port;
  chrome.pages.push(page('about:blank'));
  fakes.push(chrome);
  return chrome;
}
const jarvisLaunches: string[][] = [];
const { jarvisChrome } = await import('../control/jarvisChrome.js');
Object.assign((jarvisChrome as unknown as { deps: Record<string, unknown> }).deps, {
  findBinary: () => '/fake/jarvis-chrome',
  startTimeoutMs: 5_000,
  launch: (_binary: string, args: string[]) => {
    jarvisLaunches.push(args);
    void fakeChrome().then((c) => {
      fs.mkdirSync(profile, { recursive: true });
      fs.writeFileSync(path.join(profile, 'DevToolsActivePort'), `${c.port}\n${c.socketPath}`);
    });
    return { exitCode: () => null };
  },
});

// ── The everyday Chrome: its launch is recorded ─────────────────────────────
const everydayLaunches: Array<{ cmd: string; args: string[] }> = [];
const automation = await import('../skills/automation/skill.js');
automation.openAppDeps.platform = () => 'win32';
automation.openAppDeps.spawn = ((cmd: string, args: string[]) => {
  everydayLaunches.push({ cmd, args });
  const proc = { on: (event: string, fn: (...a: unknown[]) => void) => { if (event === 'exit') setTimeout(() => fn(0), 5); return proc; }, unref: () => undefined };
  return proc;
}) as typeof automation.openAppDeps.spawn;

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { beginTrace, endTrace } = await import('../core/traceContext.js');
const { runAsAgent } = await import('../core/agents/agentScope.js');
const { TaskGraphBuilder } = await import('../core/taskGraphEngine.js');
const { reflectionEngine } = await import('../core/reflectionEngine.js');
const { agentMemory } = await import('../memory/agentMemory.js');
const { approvalGate } = await import('../security/approvalGate.js');
(approvalGate as any).requestApproval = async () => true;
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
type ChoiceModule = typeof import('../core/browserChoice.js');
const choice = await load<ChoiceModule>('../core/browserChoice.js');

/** One request, as the orchestrator starts it: the owner's words, then the tool call. */
async function request<T>(words: string, fn: () => Promise<T>): Promise<T> {
  beginTrace('voice', words);
  try { return await fn(); } finally { endTrace(); }
}
const run = async (tool: string, args: Record<string, unknown>) => {
  const r = await toolRegistryV2.execute(tool, args);
  return { success: r.success, text: `${r.output ?? ''} ${r.error ?? ''}`.replace(/\s+/g, ' ') };
};
const LIMIT = /Your everyday Chrome is the browser for this/;
const EVERYDAY_LIMIT_TEXT = choice?.EVERYDAY_CHROME_LIMIT;

console.log('\n=== A default browser, chosen by voice (Phase B) ===\n');

try {
  // 1. The default with nothing saved.
  ok('1. with nothing saved, the default is the everyday Chrome', choice?.defaultBrowser() === 'everyday', String(choice?.defaultBrowser()));
  for (const [words, want] of [
    ['open youtube in my chrome', 'everyday'], ['open google in my everyday chrome', 'everyday'],
    ['open youtube in jarvis chrome', 'jarvis'], ["open it in jarvis's chrome", 'jarvis'], ['open your chrome', 'jarvis'],
    ['open youtube', undefined], ['close chrome', undefined],
  ] as Array<[string, string | undefined]>) {
    ok(`1. "${words}" names ${want ?? 'no browser'}`, choice?.browserNamedIn(words) === want, String(choice?.browserNamedIn(words)));
  }

  // 2. "Open YouTube": the everyday Chrome.
  const r2 = await request('open youtube', () => run('open_app', { target: 'youtube' }));
  const launch = everydayLaunches[0];
  ok('2. "open youtube": the everyday Chrome is launched with the address', !!launch && launch.cmd === chromeExe && launch.args.some((a) => /^https:\/\/(www\.)?youtube\.com/.test(a)), JSON.stringify(everydayLaunches));
  ok('2. …with no JARVIS profile and no debugging port', !!launch && !launch.args.some((a) => /user-data-dir|remote-debugging/.test(a)), JSON.stringify(launch?.args));
  ok('2. …JARVIS\'s Chrome is not started', jarvisLaunches.length === 0, String(jarvisLaunches.length));
  ok('2. …and the result says which browser', r2.success && /everyday-chrome/.test(r2.text), r2.text.slice(0, 200));

  // 4. The follow-ups that work only in JARVIS's Chrome: honest, nothing done there.
  // (A YouTube search is no longer one of them: since Phase F its results open in
  // the everyday Chrome, tests/browserChoicePhaseFTest.ts. Pausing a video is.)
  for (const [words, tool, args] of [
    ['pause the video', 'youtube_play', { action: 'pause' }],
    ['open a new tab with google', 'browser_tab', { action: 'new', url: 'https://www.google.com/' }],
    ['go to google.com', 'browser_navigate', { action: 'go', url: 'https://www.google.com/' }],
    ['which tabs are open', 'get_browser_tabs', {}],
  ] as Array<[string, string, Record<string, unknown>]>) {
    const r = await request(words, () => run(tool, args));
    ok(`4. "${words}" (${tool}) while the everyday Chrome is in use: says so honestly`, !r.success && LIMIT.test(r.text), r.text.slice(0, 200));
  }
  ok('4. …and JARVIS\'s Chrome was never started', jarvisLaunches.length === 0, String(jarvisLaunches.length));

  // 4. What JARVIS says.
  {
    const r = await request('pause the video', () => run('youtube_play', { action: 'pause' }));
    const b = new TaskGraphBuilder('pause the video');
    b.addTask({ tool: 'youtube_play', args: { action: 'pause' }, description: 'youtube_play', maxRetries: 0 });
    const graph = b.build();
    const error = /error":\s*"([^"]+)"/.exec(r.text)?.[1] ?? r.text.trim();
    for (const n of graph.nodes.values()) { n.status = 'failed'; n.error = error; n.retryCount = 1; n.startedAt = Date.now() - 1_000; n.completedAt = Date.now(); }
    graph.status = 'failed';
    const spoken = (await reflectionEngine.reflect(graph, agentMemory)).voiceMessage ?? '';
    ok('4. JARVIS says the limit itself, not "One of my tools failed"', LIMIT.test(spoken) && !/One of my tools failed|unexpected error/.test(spoken), spoken);
    ok('4. …short enough to be spoken whole', spoken.length > 0 && spoken.length <= 160, `${spoken.length} characters`);
  }

  // 4. The fast tab routes ("close youtube tab") say it too, not "I tried … but encountered an issue".
  {
    // What the orchestrator's route hands to tabRouteReply: the registry's own result.
    // The action queue retries a failed action once unless the failure is final; the limit is final.
    const warned: string[] = [];
    const warn = console.warn;
    console.warn = (...args: unknown[]) => { warned.push(args.map(String).join(' ')); warn(...args); };
    let r: Awaited<ReturnType<typeof toolRegistryV2.execute>>;
    try {
      r = await request('close youtube tab', () => toolRegistryV2.execute('control_browser', { action: 'close', target: 'youtube' }));
    } finally {
      console.warn = warn;
    }
    const { tabRouteReply } = await import('../control/tabClose.js');
    const said = tabRouteReply(r);
    ok('4. "close youtube tab" while the everyday Chrome is in use: the route says the limit, whole', !r.success && said === EVERYDAY_LIMIT_TEXT, `${said} | ${String(r.error).slice(0, 120)}`);
    const retries = warned.filter((w) => /\[ActionQueue\].*Retrying/.test(w));
    ok('4. …and the action queue does not try it again', retries.length === 0, retries[0]?.slice(0, 160) ?? 'no retry');
  }

  // 4. Outside a request (the background readers): unchanged.
  ok('4. outside a request, JARVIS\'s Chrome can still be reached (background readers)', await jarvisChrome.ensure().then(() => true, () => false), String(jarvisLaunches.length));
  for (const f of fakes.splice(0)) await f.stop();
  fs.rmSync(path.join(profile, 'DevToolsActivePort'), { force: true });
  jarvisLaunches.length = 0;

  // 3. Named explicitly: JARVIS's Chrome.
  const r3 = await request('open youtube in jarvis chrome', () => run('open_app', { target: 'youtube' }));
  ok('3. "open youtube in jarvis chrome": JARVIS\'s Chrome', r3.success && /jarvis-chrome/.test(r3.text) && jarvisLaunches.length === 1, r3.text.slice(0, 200));
  ok('3. …and the everyday Chrome is not launched', everydayLaunches.length === 1, String(everydayLaunches.length));
  const r3b = await request('open a new tab with google', () => run('browser_tab', { action: 'new', url: 'https://www.google.com/' }));
  ok('3. then a JARVIS-Chrome follow-up is not refused', !LIMIT.test(r3b.text), r3b.text.slice(0, 160));

  // 5. Settings: status, set, saved, kept with the model choices.
  fs.mkdirSync(path.dirname(settingsFile), { recursive: true });
  const before = JSON.parse(fs.existsSync(settingsFile) ? fs.readFileSync(settingsFile, 'utf8') : '{"schemaVersion":1,"selections":{},"changes":[]}');
  before.changes = [...(before.changes ?? []), { at: '2026-12-10T00:00:00.000Z', specialist: 'conversation', to: 'gemini-3.5-flash', by: 'owner' }];
  fs.writeFileSync(settingsFile, JSON.stringify(before, null, 2));
  const status = await request('which browser is my default', () => run('browser_settings', { action: 'status' }));
  ok('5. "which browser is my default": the everyday Chrome', status.success && /everyday Chrome/i.test(status.text), status.text.slice(0, 200));
  ok('5. …and it is honest about what the everyday Chrome cannot do yet', /can't|cannot/i.test(status.text) && /read|click|search/i.test(status.text), status.text.slice(0, 240));
  const set = await request('set jarvis chrome as default browser', () => run('browser_settings', { action: 'set', browser: 'jarvis' }));
  ok('5. "set jarvis chrome as default browser": done', set.success && /JARVIS Chrome/i.test(set.text), set.text.slice(0, 200));
  const saved = JSON.parse(fs.readFileSync(settingsFile, 'utf8'));
  ok('5. …saved in the existing settings file', saved?.browser?.default === 'jarvis', JSON.stringify(saved?.browser));
  ok('5. …and the model choices in that file are kept', saved?.schemaVersion === 1 && Array.isArray(saved?.changes) && saved.changes.some((c: any) => c.to === 'gemini-3.5-flash'), JSON.stringify(saved).slice(0, 200));
  const fresh = await load<ChoiceModule>(`../core/browserChoice.js?restart=${Date.now()}`);
  ok('5. …and read back after a restart', fresh?.defaultBrowser() === 'jarvis', String(fresh?.defaultBrowser()));
  const { ModelSelectionStore } = await import('../core/modelSelection.js');
  const models = new ModelSelectionStore({ file: settingsFile, env: {}, primaryProvider: 'gemini' });
  models.load();
  const modelReset = models.reset('conversation', 'test');
  const modelSet = models.set('conversation', 'gemini-3.5-flash', 'test');
  const afterModel = JSON.parse(fs.readFileSync(settingsFile, 'utf8'));
  ok('5. a model change keeps the browser choice in the file', (modelReset.changed || modelSet.changed) && afterModel?.browser?.default === 'jarvis', `${modelReset.text} | ${modelSet.text} | ${JSON.stringify(afterModel?.browser)}`);
  const bad = await request('set safari as default browser', () => run('browser_settings', { action: 'set', browser: 'safari' }));
  // Refused by the registry (the input allows only everyday or jarvis) or by the tool itself: either way, nothing changes.
  ok('5. an unknown browser: refused, nothing changed', (!bad.success || /not a browser I know/.test(bad.text)) && choice?.defaultBrowser() === 'jarvis', bad.text.slice(0, 160));
  const badDirect = JSON.parse(await request('set safari as default browser', () => (toolRegistryV2 as any).tools?.get?.('browser_settings')?.execute({ action: 'set', browser: 'safari' }) ?? Promise.resolve('{}')));
  ok('5. …and the tool itself says so when called with it directly', badDirect.ok === false && /not a browser I know/.test(String(badDirect.text)) && choice?.defaultBrowser() === 'jarvis', JSON.stringify(badDirect).slice(0, 160));

  // 3. Default JARVIS Chrome, "in my Chrome": the everyday one.
  const r3c = await request('open google in my chrome', () => run('open_app', { target: 'google' }));
  ok('3. default JARVIS Chrome, "open google in my chrome": the everyday Chrome', r3c.success && everydayLaunches.length === 2 && /everyday-chrome/.test(r3c.text), r3c.text.slice(0, 200));
  const back = await request('set my everyday chrome as default browser', () => run('browser_settings', { action: 'set', browser: 'everyday' }));
  ok('5. "set my everyday chrome as default browser": done', back.success && choice?.defaultBrowser() === 'everyday', back.text.slice(0, 160));

  // 6. An agent cannot change it.
  const agentTry = await runAsAgent({ agentId: 'a1', taskId: 't1', rootTaskId: 't1', agentPath: 'jarvis>research', source: 'voice', request: 'set jarvis chrome as default' } as any,
    () => run('browser_settings', { action: 'set', browser: 'jarvis' }));
  ok('6. an agent cannot change the default browser', !agentTry.success && choice?.defaultBrowser() === 'everyday', agentTry.text.slice(0, 160));

  // 7. The planner is offered the tool.
  const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
  for (const words of ['set my everyday chrome as default browser', 'which browser is my default', 'set jarvis chrome as the default browser']) {
    const offered = selectPlanningToolNames(words);
    ok(`7. "${words}": browser_settings is offered first`, offered[0] === 'browser_settings', offered.join(', '));
  }
} finally {
  for (const f of fakes) await f.stop().catch(() => undefined);
  try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
