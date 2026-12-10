/**
 * tests/ownServiceAndChromeReplyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Two replies from the owner's PC, 2026-12-10:
 *
 *   A. "What is running" said "One local server is running, sir: port 8000
 *      answers 401." Port 8000 is JARVIS's own vector memory; it answers 401
 *      because it needs JARVIS's token. It is now named as JARVIS's own
 *      memory service, not counted as a development server
 *      (perception/devProbe.ts). It is recognised by its /liveness answer,
 *      never by the port number alone.
 *      A single-page app or another API answering /liveness is not
 *      mistaken for it.
 *   B. "What is running inside Chrome" said only "One of my tools failed,
 *      sir." The reason (JARVIS's own Chrome was not running) was longer than
 *      the 120 characters the reply takes, so it was dropped
 *      (core/reflectionEngine.ts). Now JARVIS says its Chrome is not running.
 *
 * Stand-in HTTP servers on free local ports; no network, no Chrome.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as os from 'os';
import * as path from 'path';
import type { AddressInfo } from 'net';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-own-service-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

const { scanDevPorts, describeServers } = await import('../perception/devProbe.js');
const { TaskGraphBuilder } = await import('../core/taskGraphEngine.js');
const { reflectionEngine } = await import('../core/reflectionEngine.js');
const { agentMemory } = await import('../memory/agentMemory.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

/** A local HTTP server answering each path with [status, body]. */
async function serve(routes: Record<string, [number, string]>): Promise<{ port: number; close: () => void }> {
  const server = http.createServer((req, res) => {
    const [status, body] = routes[req.url ?? '/'] ?? [404, 'not found'];
    res.writeHead(status, { 'content-type': body.startsWith('{') ? 'application/json' : 'text/html' });
    res.end(body);
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
  return { port: (server.address() as AddressInfo).port, close: () => server.close() };
}
async function freePort(): Promise<number> {
  const s = await serve({});
  s.close();
  return s.port;
}

console.log('\n=== JARVIS\'s own memory service, and its Chrome not running ===\n');

// A stand-in vector service: "/" needs the token (401), /liveness is open.
const vector = await serve({
  '/': [401, '{"detail":"missing or wrong X-JARVIS-Token"}'],
  '/liveness': [200, '{"status":"alive","model_ready":true,"model_state":"ready"}'],
});
// An ordinary development server, and one that also answers 401 at "/".
const app = await serve({ '/': [200, '<title>My app</title>'] });
const locked = await serve({ '/': [401, 'login required'] });
const closed = await freePort();

try {
  // A1. JARVIS's vector memory alone.
  {
    const statuses = await scanDevPorts([vector.port, closed], vector.port);
    const reply = describeServers(statuses);
    ok('A1. the vector service is recognised as JARVIS\'s own', (statuses[0] as any)?.jarvis === 'memory service', JSON.stringify(statuses[0]));
    ok('A1. not said as a development server', /^No development server is running/.test(reply) && !/answers 401/.test(reply), reply);
    ok('A1. …and named as JARVIS\'s own memory service', reply.includes(`Port ${vector.port} is my own memory service`), reply);
    ok('A1. its port is not listed among the usual ports checked', !reply.includes(`(${vector.port}`) && !reply.includes(`, ${vector.port},`), reply);
  }

  // A2. A development server next to it: counted, and the vector service named apart.
  {
    const reply = describeServers(await scanDevPorts([app.port, vector.port], vector.port));
    ok('A2. one development server, and JARVIS\'s memory named apart', reply.startsWith(`One local server is running, sir: port ${app.port} answers 200.`) && reply.includes(`Port ${vector.port} is my own memory service`), reply);
  }

  // A3. The owner's own server answering 401 is still a development server.
  {
    const reply = describeServers(await scanDevPorts([locked.port], vector.port));
    ok('A3. another program answering 401 is still reported', reply === `One local server is running, sir: port ${locked.port} answers 401.`, reply);
  }

  // A4. Something else on the vector port (no /liveness answer): not taken for JARVIS's memory.
  {
    const statuses = await scanDevPorts([locked.port], locked.port);
    ok('A4. the port alone does not make it JARVIS\'s memory', !(statuses[0] as any)?.jarvis && describeServers(statuses).includes(`port ${locked.port} answers 401`), JSON.stringify(statuses[0]));
  }

  // A5. A single-page app on the vector port answers every path with its page (200): not JARVIS's memory.
  {
    const spa = await serve({ '/': [200, '<title>My SPA</title>'], '/liveness': [200, '<!doctype html><title>My SPA</title>'] });
    try {
      const statuses = await scanDevPorts([spa.port], spa.port);
      ok('A5. a page answering /liveness with 200 is not taken for JARVIS\'s memory', !(statuses[0] as any)?.jarvis && describeServers(statuses).includes(`port ${spa.port} answers 200`), JSON.stringify(statuses[0]));
    } finally { spa.close(); }
  }

  // A6. A development API with its own /liveness JSON: not JARVIS's memory either.
  {
    const api = await serve({ '/': [200, '{"ok":true}'], '/liveness': [200, '{"status":"ok"}'] });
    try {
      const statuses = await scanDevPorts([api.port], api.port);
      ok('A6. another program\'s /liveness JSON is not taken for JARVIS\'s memory', !(statuses[0] as any)?.jarvis && describeServers(statuses).includes(`port ${api.port} answers 200`), JSON.stringify(statuses[0]));
    } finally { api.close(); }
  }

  // B. The tool failure when JARVIS's Chrome is not running.
  {
    const error = 'Error: Chrome is not reachable for JARVIS on 127.0.0.1:59436: JARVIS\'s own Chrome is not running (it starts when JARVIS opens a page). JARVIS opens pages in a Chrome of its own (a separate profile, not your everyday Chrome). If it cannot start it, install Google Chrome, or set JARVIS_CHROME_PATH in .env to the full path of chrome.exe (usually C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe).';
    const b = new TaskGraphBuilder('ok so can you tell me what is running inside the chrome');
    b.addTask({ tool: 'browser_state', args: {}, description: 'browser_state', maxRetries: 0 });
    const graph = b.build();
    for (const n of graph.nodes.values()) { n.status = 'failed'; n.error = error; n.retryCount = 3; n.startedAt = Date.now() - 3_000; n.completedAt = Date.now(); }
    graph.status = 'failed';
    const r = await reflectionEngine.reflect(graph, agentMemory);
    const said = r.voiceMessage ?? '';
    ok('B. not just "One of my tools failed"', said !== 'One of my tools failed, sir.' && !/^One of my tools failed, sir\.$/.test(said), said);
    ok('B. says JARVIS\'s own Chrome is not running', /my own Chrome is not running/i.test(said), said);
    ok('B. …and that it only sees the Chrome it opens, not the everyday one', /not your everyday one/i.test(said), said);
    ok('B. no port number, path or setting name is spoken', !/127\.0\.0\.1|\d{4,5}|JARVIS_CHROME_PATH|chrome\.exe/.test(said), said);

    // A short reason is still said as before.
    const b2 = new TaskGraphBuilder('read the file');
    b2.addTask({ tool: 'read_file', args: {}, description: 'read_file', maxRetries: 0 });
    const g2 = b2.build();
    for (const n of g2.nodes.values()) { n.status = 'failed'; n.error = 'Error: The file notes.txt is empty.'; n.retryCount = 1; n.startedAt = Date.now() - 1_000; n.completedAt = Date.now(); }
    g2.status = 'failed';
    const r2 = await reflectionEngine.reflect(g2, agentMemory);
    ok('B. control: a short reason is still said after the general sentence', (r2.voiceMessage ?? '').endsWith('The file notes.txt is empty.'), String(r2.voiceMessage));
  }
} finally {
  vector.close(); app.close(); locked.close();
  try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
