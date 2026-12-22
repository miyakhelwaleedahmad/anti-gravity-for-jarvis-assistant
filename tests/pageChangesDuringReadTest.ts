/**
 * tests/pageChangesDuringReadTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Windows CI, 2026-12-22 (errorRecoveryTest): "I encountered an unexpected
 * error … DevTools: Cannot find context with specified id". To read a page,
 * JARVIS makes a world of its own in it and then runs a fixed script there; when
 * the tab changes to another document in between, that world is gone.
 *
 * In a real headless Chromium the tab is made to change at exactly that moment:
 *  1. evaluateFixed({ reads: true }): read again, in the new document.
 *  2. browser_navigate: the reading before the navigation meets the change; the
 *     address still opens, and it was sent once. The same while JARVIS looks
 *     which tab is on screen (it said "No tab is on screen").
 *  3. Reading a page's text and its structure: the new page's.
 *  4. A script that may act (no `reads`) is not run again: the error is reported.
 *  5. A tab that keeps changing: a few tries, then the error, within the time
 *     limit.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as os from 'os';
import * as path from 'path';
import WebSocket from 'ws';
import { findChromium, startChromium } from './chromeHelper.js';

if (!findChromium()) {
  console.error('No Chromium or Chrome found (set JARVIS_TEST_CHROME): these checks need a real browser.');
  process.exit(1);
}

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-page-change-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const hits: Record<string, number> = {};
const site = http.createServer((req, res) => {
  const p = (req.url ?? '').split('?')[0]!;
  hits[p] = (hits[p] ?? 0) + 1;
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><title>${p.slice(1)}</title><h1>This is ${p.slice(1)}</h1><button>Button of ${p.slice(1)}</button>`);
});
await new Promise<void>((r) => site.listen(0, '127.0.0.1', () => r()));
const base = `http://127.0.0.1:${(site.address() as { port: number }).port}`;

const chrome = await startChromium(`${base}/start`);
process.env['JARVIS_CDP_PORT'] = String(chrome.port);
const cdp = await import('../perception/cdpClient.js');
const { PAGE_STATE_SCRIPT } = await import('../perception/cdpScripts.js');
const { readPageText, readPageStructure } = await import('../perception/browserState.js');
const agent = await import('../control/browserAgent.js');

// ── The tab changes just before a script is sent to it ───────────────────────
const realSend = WebSocket.prototype.send;
/** The addresses the tab is moved to, one per script sent from now on (only a script that holds `on`). */
let moves: string[] = [];
let on = '';
let scripts = 0;
async function moveTab(url: string): Promise<void> {
  const page = (await cdp.listPages(chrome.port))[0]!;
  const ws = new WebSocket(page.webSocketDebuggerUrl!);
  await new Promise<void>((r) => ws.once('open', () => r()));
  (realSend as any).call(ws, JSON.stringify({ id: 1, method: 'Page.navigate', params: { url } }));
  for (let i = 0; i < 200; i++) {
    if ((await cdp.listPages(chrome.port))[0]?.title === new URL(url).pathname.slice(1)) break;
    await sleep(20);
  }
  ws.close();
}
WebSocket.prototype.send = function (this: WebSocket, data: any, ...rest: any[]) {
  if (typeof data === 'string' && data.includes('"Runtime.evaluate"') && data.includes(on)) {
    scripts++;
    const to = moves.shift();
    if (to) { void moveTab(to).then(() => (realSend as any).call(this, data, ...rest)); return; }
  }
  return (realSend as any).call(this, data, ...rest);
} as any;
const changing = (...to: string[]) => { on = ''; moves = to.map((p) => `${base}${p}`); scripts = 0; };
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

try {
  await moveTab(`${base}/start`);
  const tab = async () => (await cdp.listPages(chrome.port))[0]!;

  console.log('\n--- 1. One reading ---');
  changing('/one');
  const state = await cdp.withPage(await tab(), (s) => (cdp.evaluateFixed as any)(s, PAGE_STATE_SCRIPT, 5_000, { reads: true })).catch(message) as any;
  ok('1. the page changed under the reading: read again, in the new page', state?.title === 'one', JSON.stringify(state));

  console.log('\n--- 2. browser_navigate ---');
  await moveTab(`${base}/start`);
  changing('/between');
  on = 'timeOrigin'; // PAGE_STATE_SCRIPT, not the look at which tab is on screen before it
  const nav = await agent.navigate({ action: 'go', url: `${base}/wanted` }).catch(message) as any;
  ok('2. the address opens all the same', nav?.check?.status === 'verified' && nav?.page?.title === 'wanted', JSON.stringify(nav).slice(0, 300));
  ok('2. …and was asked for once', hits['/wanted'] === 1, String(hits['/wanted']));

  await moveTab(`${base}/start`);
  changing('/between2');
  on = 'visibilityState';
  const nav2 = await agent.navigate({ action: 'go', url: `${base}/wanted2` }).catch(message) as any;
  ok('2. the tab changes while JARVIS looks which one is on screen: it opens too', nav2?.check?.status === 'verified' && nav2?.page?.title === 'wanted2' && hits['/wanted2'] === 1, JSON.stringify(nav2).slice(0, 300));

  console.log('\n--- 3. Text and structure ---');
  changing('/text');
  const text = await readPageText(await tab(), chrome.port).catch(message);
  ok('3. the text is the new page\'s', JSON.stringify(text).includes('This is text'), JSON.stringify(text).slice(0, 200));
  changing('/structure');
  const structure = await readPageStructure(await tab(), chrome.port).catch(message);
  ok('3. the structure is the new page\'s', JSON.stringify(structure).includes('Button of structure'), JSON.stringify(structure).slice(0, 200));

  console.log('\n--- 4. A script that may act ---');
  changing('/acted');
  const acted = await cdp.withPage(await tab(), (s) => cdp.evaluateFixed(s, PAGE_STATE_SCRIPT, 5_000)).catch(message);
  ok('4. not run again: the error is reported', typeof acted === 'string' && /Cannot find context/.test(acted) && scripts === 1, `${scripts} script(s): ${JSON.stringify(acted)}`);

  console.log('\n--- 5. A tab that keeps changing ---');
  changing(...Array.from({ length: 20 }, (_, i) => `/again${i}`));
  const t0 = Date.now();
  const never = await cdp.withPage(await tab(), (s) => (cdp.evaluateFixed as any)(s, PAGE_STATE_SCRIPT, 5_000, { reads: true })).catch(message);
  ok('5. a few tries, then the error, within the time limit', typeof never === 'string' && scripts > 1 && scripts <= 4 && Date.now() - t0 < 6_000, `${scripts} tries, ${Date.now() - t0} ms: ${JSON.stringify(never)}`);
} catch (err) {
  console.error('  FAIL: the test stopped:', err);
  failed++;
} finally {
  moves = [];
  await chrome.stop();
  site.closeAllConnections();
  await new Promise<void>((r) => site.close(() => r()));
  process.chdir(os.tmpdir());
  try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* still in use */ }
}

console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
