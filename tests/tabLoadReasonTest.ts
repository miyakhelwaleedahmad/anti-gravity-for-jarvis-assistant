/**
 * tests/tabLoadReasonTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * On one GitHub run (2026-12-20) every new tab of desktopControlTest "did not
 * finish loading within 15 seconds". The log could not say why: the errors
 * met while waiting were dropped. The reason is now part of the result:
 *
 *   1. the page's own server does not answer: what Chrome last showed
 *   2. Chrome opens the tab and does not answer in it: that, and Chrome's error
 *   3. the tab is closed while it loads: that, without waiting 15 seconds
 *   4. a page that loads: as before
 *   5. the same reason for going to an address in an open tab
 *
 * A real Chromium; the page's server is local. For 2, Chrome's address for the
 * tab is replaced by a socket that accepts and never answers.
 */
import * as fs from 'fs';
import * as http from 'http';
import type { AddressInfo } from 'net';
import * as os from 'os';
import * as path from 'path';
import { WebSocketServer } from 'ws';
import { findChromium, startChromium } from './chromeHelper.js';

if (!findChromium()) {
  console.error('No Chromium or Chrome found (set JARVIS_TEST_CHROME): these checks need a real browser.');
  process.exit(1);
}
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-tab-reason-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PAGE_LOAD_MS'] = '2500';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let half = 0;
const server = http.createServer((req, res) => {
  const page = (req.url ?? '').split('?')[0];
  if (page === '/silent') return; // never answers
  res.writeHead(200, { 'Content-Type': 'text/html' });
  if (page === '/half') { half++; res.write('<!doctype html><title>Half a page</title><p>the rest never comes'); return; }
  res.end('<!doctype html><title>Fine</title><p>here</p>');
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
const base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
const chrome = await startChromium(`${base}/fine`);
process.env['JARVIS_CDP_PORT'] = String(chrome.port);
const agent = await import('../control/browserAgent.js');

console.log('\n=== Why a tab did not load ===\n');
{
  const r = await agent.tab({ action: 'new', url: `${base}/half` });
  ok('1. half a page: failed, and what Chrome last showed', r.check?.status === 'failed' && half > 0 && /did not finish loading within 2\.5 seconds/.test(r.check.evidence) && /still loading/.test(r.check.evidence), r.check?.evidence);
  const s = await agent.tab({ action: 'new', url: `${base}/silent` });
  ok('1. no answer at all: failed, and that the page had not started', s.check?.status === 'failed' && /did not finish loading/.test(s.check.evidence) && /not started|still empty/.test(s.check.evidence), s.check?.evidence);
}
{
  // Chrome's list of tabs, with the new tab's socket replaced by one that accepts and says nothing.
  const mute = new WebSocketServer({ port: 0, host: '127.0.0.1' });
  await new Promise<void>((r) => mute.on('listening', () => r()));
  const mutePort = ((mute as unknown as { address(): AddressInfo }).address()).port;
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async (input: any, init?: any) => {
    const res = await realFetch(input, init);
    if (!/\/json\/list/.test(String(input?.url ?? input))) return res;
    const list = await res.json() as any[];
    return new Response(JSON.stringify(list.map((t) => (/\/mute$/.test(t.url) ? { ...t, webSocketDebuggerUrl: t.webSocketDebuggerUrl.replace(/:\d+\//, `:${mutePort}/`) } : t))), { status: 200, headers: { 'Content-Type': 'application/json' } });
  }) as typeof fetch;
  const r = await agent.tab({ action: 'new', url: `${base}/mute` });
  globalThis.fetch = realFetch;
  mute.close();
  ok('2. Chrome does not answer in the tab: failed, and that reason', r.check?.status === 'failed' && /did not finish loading/.test(r.check.evidence) && /Chrome did not answer in the tab/.test(r.check.evidence), r.check?.evidence);
}
{
  const t0 = Date.now();
  const opening = agent.tab({ action: 'new', url: `${base}/half?close` });
  for (let i = 0; i < 100; i++) {
    const list = await (await fetch(`http://127.0.0.1:${chrome.port}/json/list`)).json() as any[];
    const t = list.find((x) => /half\?close$/.test(x.url));
    if (t) { await fetch(`http://127.0.0.1:${chrome.port}/json/close/${t.id}`); break; }
    await new Promise((r) => setTimeout(r, 30));
  }
  const r = await opening;
  ok('3. the tab is closed while it loads: failed, and that reason, at once', r.check?.status === 'failed' && /closed/.test(r.check.evidence) && !/within/.test(r.check.evidence) && Date.now() - t0 < 2_400, `${r.check?.evidence}; ${Date.now() - t0} ms`);
}
{
  const r = await agent.tab({ action: 'new', url: `${base}/fine?2` });
  ok('4. a page that loads: verified as before', r.check?.status === 'verified' && /a new tab shows/.test(r.check.evidence), r.check?.evidence);
  const n = await agent.navigate({ action: 'go', url: `${base}/half?nav`, tab: 'Fine' });
  ok('5. an open tab sent to half a page: failed, and the reason', n.check?.status === 'failed' && /the page did not finish loading within 2\.5 seconds/.test(n.check.evidence) && /still loading/.test(n.check.evidence), n.check?.evidence ?? n.error);
}

await chrome.stop();
server.closeAllConnections();
server.close();
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
