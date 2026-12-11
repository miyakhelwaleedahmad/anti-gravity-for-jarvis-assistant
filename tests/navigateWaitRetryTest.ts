/**
 * tests/navigateWaitRetryTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "Open YouTube in JARVIS Chrome" on the owner's PC (2026-12-11): YouTube
 * opened, then one read of Chrome's tab list failed while JARVIS waited for the
 * page, and the whole action was reported as "JARVIS's own Chrome is not
 * running". In a real headless Chromium, Chrome's tab-list reads (GET
 * /json/list) fail on purpose, but only after the change was sent (the
 * Page.navigate or the mouse release), as on the PC:
 *
 *  1. A few failed reads (temporary): read again, the action is done and
 *     checked, and the navigation or click was sent once.
 *  2. Reads that keep failing (persistent): within seconds, JARVIS says it
 *     lost contact with its Chrome and the page may have opened (an outcome
 *     it does not know), never "not running"; nothing is sent again; the
 *     network error is recorded.
 *  3. Reads that fail before anything was sent: nothing is done, and the
 *     reply is the one it was ("not reachable").
 *  4. The same for a click.
 *  5. Only a failed connection is read again: a read Chrome took but did not
 *     answer in time keeps its own reply ("did not answer") and is not repeated.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import WebSocket from 'ws';
import { findChromium, startChromium } from './chromeHelper.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

if (!findChromium()) {
  console.error('No Chromium or Chrome found (set JARVIS_TEST_CHROME): these checks need a real browser.');
  process.exit(1);
}

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-wait-retry-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_PROFILE'] = path.join(workspace, 'chrome-profile');
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
// JARVIS's own Chrome, found as on the PC: through its profile's DevToolsActivePort (never started here).
process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
delete process.env['JARVIS_CDP_PORT'];
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ── Failing reads of the tab list, armed by what JARVIS sends to Chrome ──────
// fetch fails as Node's own does when the other side resets the connection.
const realFetch = globalThis.fetch;
let armOn: RegExp | undefined;
let armed = false;
let failLeft = 0;
let listFailed = 0;
let listAfterArm = 0;
let failAs: 'reset' | 'timeout' = 'reset';
globalThis.fetch = (async (input: Parameters<typeof fetch>[0], init?: Parameters<typeof fetch>[1]) => {
  const url = String(input instanceof Request ? input.url : input);
  if (armed && /\/json\/list$/.test(new URL(url).pathname)) {
    listAfterArm++;
    if (failLeft > 0) {
      failLeft--;
      listFailed++;
      if (failAs === 'timeout') throw new DOMException('The operation was aborted due to timeout', 'TimeoutError');
      const err = new TypeError('fetch failed');
      (err as any).cause = Object.assign(new Error('read ECONNRESET'), { code: 'ECONNRESET' });
      throw err;
    }
  }
  return realFetch(input, init);
}) as typeof fetch;
const realSend = WebSocket.prototype.send;
WebSocket.prototype.send = function (this: WebSocket, data: any, ...rest: any[]) {
  if (armOn && typeof data === 'string' && armOn.test(data)) armed = true;
  return (realSend as any).call(this, data, ...rest);
} as any;
function fault(on: RegExp | 'now', count: number, as: 'reset' | 'timeout' = 'reset'): void {
  failAs = as;
  armOn = on === 'now' ? undefined : on;
  armed = on === 'now';
  failLeft = count;
  listFailed = 0;
  listAfterArm = 0;
}
function noFault(): void { armOn = undefined; armed = false; failLeft = 0; }

const warned: string[] = [];
const warn = console.warn;
console.warn = (...args: unknown[]) => { warned.push(args.map(String).join(' ')); warn(...args); };

// ── A site that counts what reached it ────────────────────────────────────────
const hits: Record<string, number> = {};
const PAGES: Record<string, string> = {
  '/start': '<!doctype html><title>Start</title><h1>Start</h1>',
  '/temp': '<!doctype html><title>Temporary</title><h1>Temporary</h1>',
  '/lost': '<!doctype html><title>Lost</title><h1>Lost</h1>',
  '/before': '<!doctype html><title>Before</title><h1>Before</h1>',
  '/long': '<!doctype html><title>Long</title><h1>Long</h1>',
  '/button': `<!doctype html><title>Button</title><h1>Button</h1>
    <button id="b" onclick="fetch('/clicked'); document.getElementById('out').textContent = 'clicked ' + Date.now()">Count me</button>
    <p id="out"></p>`,
};
const site = http.createServer((req, res) => {
  const p = (req.url ?? '').split('?')[0]!;
  hits[p] = (hits[p] ?? 0) + 1;
  const body = PAGES[p];
  res.writeHead(body ? 200 : p === '/clicked' ? 204 : 404, { 'content-type': 'text/html' });
  res.end(body ?? '');
});

const cleanups: Array<() => Promise<void>> = [];
try {
  await new Promise<void>((r) => site.listen(0, '127.0.0.1', () => r()));
  cleanups.push(async () => { site.closeAllConnections(); await new Promise<void>((r) => site.close(() => r())); });
  const base = `http://127.0.0.1:${(site.address() as { port: number }).port}`;

  const chrome = await startChromium(`${base}/start`);
  cleanups.push(() => chrome.stop());
  const { cdpVersion, listPages } = await import('../perception/cdpClient.js');
  const browserPath = new URL(((await cdpVersion(chrome.port)) as { webSocketDebuggerUrl?: string }).webSocketDebuggerUrl ?? '').pathname;
  fs.mkdirSync(process.env['JARVIS_CHROME_PROFILE']!, { recursive: true });
  fs.writeFileSync(path.join(process.env['JARVIS_CHROME_PROFILE']!, 'DevToolsActivePort'), `${chrome.port}\n${browserPath}\n`);
  for (let i = 0; i < 100 && !(await listPages(chrome.port)).some((p) => p.title === 'Start'); i++) await sleep(100);

  const { registerAllTools } = await import('../core/tools/index.js');
  const { SkillLoader } = await import('../core/skillLoader.js');
  const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
  const { approvalGate } = await import('../security/approvalGate.js');
  const { OUTCOME_UNKNOWN_MARK, isOutcomeUnknown } = await import('../core/outcomeUnknown.js');
  const { TaskGraphBuilder } = await import('../core/taskGraphEngine.js');
  const { reflectionEngine } = await import('../core/reflectionEngine.js');
  const { agentMemory } = await import('../memory/agentMemory.js');
  registerAllTools();
  await new SkillLoader(path.join(repo, 'skills')).loadSkills();
  (approvalGate as any).requestApproval = async () => true;
  const parse = (output: string): any => {
    const m = /^<untrusted_context source="web-page">\n([\s\S]*)\n<\/untrusted_context>$/.exec(output);
    try { return JSON.parse(m ? m[1]! : output); } catch { return null; }
  };
  const errorOf = (r: { error?: string; output: string }): string => String(parse(r.output)?.error ?? r.error ?? r.output);
  const spoken = async (request: string, tool: string, args: Record<string, unknown>, error: string): Promise<string> => {
    const b = new TaskGraphBuilder(request);
    b.addTask({ tool, args, description: tool, maxRetries: 0 });
    const graph = b.build();
    for (const n of graph.nodes.values()) { n.status = 'failed'; n.error = error; n.retryCount = 0; n.startedAt = Date.now() - 1_000; n.completedAt = Date.now(); }
    graph.status = 'failed';
    return (await reflectionEngine.reflect(graph, agentMemory)).voiceMessage ?? '';
  };
  const onScreen = async (title: string) => (await listPages(chrome.port)).some((p) => p.title === title);

  // ── 1. Temporary: navigate ─────────────────────────────────────────────────
  console.log('\n--- 1. A few failed tab-list reads after the page was asked for ---');
  fault(/"method":"Page\.navigate"/, 2);
  warned.length = 0;
  const temp = await toolRegistryV2.execute('browser_navigate', { action: 'go', url: `${base}/temp` });
  noFault();
  ok('navigate: done and checked although two tab-list reads failed', temp.success && temp.verification?.status === 'verified',
    `${temp.verification?.status} ${errorOf(temp).slice(0, 160)}`);
  ok('…both failed reads were made (the fault was hit)', listFailed === 2, `${listFailed} failed`);
  ok('…the page was asked for once, not again', hits['/temp'] === 1, `${hits['/temp'] ?? 0} request(s)`);
  ok('…the network error is in the log', warned.some((w) => /ECONNRESET/.test(w)), warned.find((w) => /tab list/i.test(w))?.slice(0, 160) ?? 'no warning');

  // ── 2. Persistent: navigate ────────────────────────────────────────────────
  console.log('\n--- 2. Tab-list reads that keep failing after the page was asked for ---');
  fault(/"method":"Page\.navigate"/, Number.POSITIVE_INFINITY);
  warned.length = 0;
  const t0 = Date.now();
  const lost = await toolRegistryV2.execute('browser_navigate', { action: 'go', url: `${base}/lost` });
  const took = Date.now() - t0;
  const reads = listAfterArm;
  noFault();
  const lostError = errorOf(lost);
  ok('navigate: not reported as done', !lost.success, lostError.slice(0, 200));
  ok('…an outcome JARVIS does not know (never repeated)', isOutcomeUnknown(lostError) || isOutcomeUnknown(lost.output), lostError.slice(0, 80));
  ok('…it says contact with its Chrome was lost and the page may have opened',
    /lost contact with its Chrome/i.test(lostError) && /may have opened/i.test(lostError), lostError.slice(0, 240));
  ok('…not "not running"', !/not running/i.test(lostError), lostError.slice(0, 160));
  ok('…the network error is in the reply', /ECONNRESET/.test(lostError), lostError.slice(0, 240));
  ok('…a short, bounded retry: given up within 5 seconds', took < 5_000, `${took} ms`);
  ok('…the tab list was read again a few times, not for the whole 15 s wait', reads >= 2 && reads <= 6, `${reads} read(s)`);
  ok('…the page was asked for once, not again', hits['/lost'] === 1, `${hits['/lost'] ?? 0} request(s)`);
  await sleep(500);
  ok('…and it did open (Chrome shows it)', await onScreen('Lost'));
  const said = await spoken('open lost page in jarvis chrome', 'browser_navigate', { action: 'go', url: `${base}/lost` }, lostError);
  ok('JARVIS says it lost contact and the page may have opened', /lost contact/i.test(said) && /may have opened/i.test(said), said);
  ok('…not "My own Chrome is not running"', !/not running/i.test(said), said);
  ok('…short enough to be spoken whole', said.length > 0 && said.length <= 220, `${said.length} characters`);
  // A long address: the reply is cut at 400 characters, and what may have happened must still be said.
  fault(/"method":"Page\.navigate"/, Number.POSITIVE_INFINITY);
  const longUrl = `${base}/long?a=1;b=2&${'q'.repeat(200)}`;
  const longLost = await toolRegistryV2.execute('browser_navigate', { action: 'go', url: longUrl });
  noFault();
  const longError = errorOf(longLost);
  const longSaid = await spoken('open the long page', 'browser_navigate', { action: 'go', url: longUrl }, longError);
  ok('a long address: still "lost contact … the page may have opened"', /lost contact/i.test(longSaid) && /may have opened/i.test(longSaid), `${longSaid} | ${longError.slice(0, 300)}`);

  // ── 3. Before anything was sent ────────────────────────────────────────────
  console.log('\n--- 3. Tab-list reads failing before anything was sent ---');
  fault('now', Number.POSITIVE_INFINITY);
  const before = await toolRegistryV2.execute('browser_navigate', { action: 'go', url: `${base}/before` });
  noFault();
  const beforeError = errorOf(before);
  ok('navigate: not done, and the page was never asked for', !before.success && (hits['/before'] ?? 0) === 0, `${hits['/before'] ?? 0} request(s)`);
  ok('…the reply is the one it was (JARVIS\'s Chrome not reachable), not an unknown outcome',
    /not reachable/i.test(beforeError) && !beforeError.includes(OUTCOME_UNKNOWN_MARK), beforeError.slice(0, 200));

  // ── 4. Click: temporary and persistent ─────────────────────────────────────
  console.log('\n--- 4. Click ---');
  const open = await toolRegistryV2.execute('browser_navigate', { action: 'go', url: `${base}/button` });
  ok('the button page opened (no fault)', open.success, errorOf(open).slice(0, 120));
  const refOf = async (): Promise<string | undefined> => {
    const look = await toolRegistryV2.execute('browser_page_structure', { tab: 'Button' });
    return parse(look.output)?.buttons?.find((b: any) => b.text === 'Count me')?.ref;
  };
  let ref = await refOf();
  ok('the button was seen', !!ref, String(ref));

  fault(/mouseReleased/, 2);
  const clickTemp = await toolRegistryV2.execute('browser_click', { ref });
  noFault();
  await sleep(500);
  ok('click: done and checked although two tab-list reads failed', clickTemp.success && clickTemp.verification?.status === 'verified',
    `${clickTemp.verification?.status} ${errorOf(clickTemp).slice(0, 160)}`);
  ok('…both failed reads were made', listFailed === 2, `${listFailed} failed`);
  ok('…clicked once', hits['/clicked'] === 1, `${hits['/clicked'] ?? 0} click(s)`);

  ref = await refOf();
  fault(/mouseReleased/, Number.POSITIVE_INFINITY);
  const clickLost = await toolRegistryV2.execute('browser_click', { ref });
  noFault();
  await sleep(500);
  const clickError = errorOf(clickLost);
  ok('click: not reported as done; contact lost, it may have happened',
    !clickLost.success && /lost contact with its Chrome/i.test(clickError) && /may have/i.test(clickError) && isOutcomeUnknown(clickError), clickError.slice(0, 240));
  ok('…not "not running"', !/not running/i.test(clickError), clickError.slice(0, 160));
  ok('…clicked once, not again', hits['/clicked'] === 2, `${hits['/clicked'] ?? 0} click(s) in all`);

  // ── 5. A read that is not answered in time is not read again ──────────────
  console.log('\n--- 5. A tab-list read that times out ---');
  fault(/"method":"Page\.navigate"/, 1, 'timeout');
  warned.length = 0;
  const slow = await toolRegistryV2.execute('browser_navigate', { action: 'go', url: `${base}/temp` });
  const slowReads = listAfterArm;
  noFault();
  const slowError = errorOf(slow);
  ok('navigate: the timed-out read is not read again', slowReads === 1, `${slowReads} read(s)`);
  ok('…it keeps its own reply ("did not answer"), not "lost contact"', !slow.success && /did not answer/i.test(slowError) && !/lost contact/i.test(slowError), slowError.slice(0, 160));
  ok('…and no retry warning was logged', !warned.some((w) => /reading it again/.test(w)), warned.join(' | ').slice(0, 160));
} catch (err) {
  ok('the test ran to the end', false, String((err as Error)?.stack ?? err).slice(0, 400));
} finally {
  globalThis.fetch = realFetch;
  WebSocket.prototype.send = realSend;
  console.warn = warn;
  for (const fn of cleanups.reverse()) await fn().catch(() => undefined);
}

console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
