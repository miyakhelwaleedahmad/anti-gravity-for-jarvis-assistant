/**
 * tests/devStopPortLagTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Windows CI, 2026-12-03 (scenarioIntegrationTest), and the owner's "stop my
 * web server":
 *   VERIFICATION_FAILED: dev reported success, but the check found that
 *   process 7676 (port 64528): stopped, port still open.
 * The server's process had stopped, but its port was checked once, at once.
 * On Windows the server's port can close a moment after its process is gone
 * (the npm/cmd wrapper ends before the node process under it), so a stop that
 * worked was reported as failed.
 *
 * The port is now given a few seconds to close (JARVIS_DEV_PORT_CLOSE_MS).
 *
 *   1. The port closes 0.8 s after the process: the stop is verified.
 *   2. The port never closes: still reported as failed, after the limit, not
 *      at once and not never.
 *
 * The lag is reproduced with a helper process, started by the test outside
 * the server's process tree, which holds the port for a while after the
 * server has gone.
 *
 * Since the dev tool checks that the started process (or one of its
 * children) holds the new port (2026-12-16), the helper is counted as part of
 * this server's tree for these starts, through the test hook, and only that
 * one process; a start without the hook is checked first and is not verified.
 * The helper's exit timer is armed only by the server's own connection: the
 * test's readiness check armed it too, so the helper left about 0.8 s after it.
 */

import * as fs from 'fs';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { spawn, type ChildProcess } from 'child_process';

const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-dev-port-lag-')));
const workspace = path.join(base, 'jarvis');
const projects = path.join(base, 'projects');
for (const dir of [workspace, path.join(workspace, 'memory'), path.join(workspace, 'data'), projects]) fs.mkdirSync(dir, { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PROJECT_DIRS'] = projects;
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
process.env['JARVIS_DEV_SERVER_START_MS'] = '20000';
process.env['JARVIS_DEV_PORT_CLOSE_MS'] = '2500';
process.env['JARVIS_TEST_DEPS'] = '1';
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { devToolDeps, replaceDevToolDeps } = await import('../tools/devTools.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
(approvalGate as any).requestApproval = async () => true;
async function run(tool: string, args: Record<string, unknown>) {
  const r = await toolRegistryV2.execute(tool, args);
  let body: any = null;
  try { body = JSON.parse(r.output); } catch { /* not JSON */ }
  return { ...r, body };
}
const freePort = async () => {
  const s = net.createServer();
  await new Promise<void>((r) => s.listen(0, '127.0.0.1', () => r()));
  const port = (s.address() as net.AddressInfo).port;
  await new Promise<void>((r) => s.close(() => r()));
  return port;
};

// The port lag, on every OS: a helper started by THIS test (so it is outside
// the server's process tree: on Windows JARVIS stops a server with
// `taskkill /T`, which took a helper the server had started with it) holds the
// server's port. The server keeps a control connection to the helper open; the
// helper notices the server's death when that connection closes (polling the
// server's pid failed on Linux under load: a dead process can stay a zombie),
// then keeps the port LAG_MS longer.
const helpers: ChildProcess[] = [];
async function project(name: string, lagMs: number): Promise<string> {
  const dir = path.join(projects, name);
  fs.mkdirSync(dir);
  const control = await freePort();
  fs.writeFileSync(path.join(dir, 'holder.js'), `
    const http = require('http');
    const net = require('net');
    const [control, lag] = process.argv.slice(2).map(Number);
    // A helper whose server never connects (a test that stopped early) leaves on its own.
    const unused = setTimeout(() => process.exit(0), 60_000);
    net.createServer((conn) => {
      conn.on('error', () => {});
      // The server says which port to hold; the helper listens, then answers.
      // Only that connection arms the exit: a readiness check sends nothing.
      conn.once('data', (d) => {
        clearTimeout(unused);
        const port = Number(String(d).trim());
        http.createServer((req, res) => res.end('hi')).listen(port, '127.0.0.1', () => conn.write('ok'));
        conn.on('close', () => setTimeout(() => process.exit(0), lag));
      });
    }).listen(control, '127.0.0.1');
  `);
  fs.writeFileSync(path.join(dir, 'server.js'), `
    const net = require('net');
    // The helper may still be starting (a cold node start on a slow PC took
    // longer than 5 s on the owner's PC): try again until it answers.
    const connect = () => {
      const conn = net.connect(${control}, '127.0.0.1', () => conn.write(String(process.env.PORT)));
      conn.once('data', () => console.log('ready on http://localhost:' + process.env.PORT));
      conn.once('error', () => setTimeout(connect, 200));
    };
    connect();
    setInterval(() => {}, 1000);
  `);
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', private: true, scripts: { dev: 'node server.js' } }, null, 2));
  const helper = spawn(process.execPath, [path.join(dir, 'holder.js'), String(control), String(lagMs)], { stdio: 'ignore' });
  helpers.push(helper);
  for (let i = 0; i < 300 && !(await portOpen(control)); i++) await new Promise((r) => setTimeout(r, 100));
  return dir;
}
const cleanup = () => { for (const h of helpers) { try { h.kill('SIGKILL'); } catch { /* gone */ } } };
/** Starts the server with only the newest helper counted as part of its process tree (the test hook). */
async function startWithHelper(dir: string) {
  const helperPid = helpers[helpers.length - 1]!.pid!;
  const realTree = devToolDeps.processTree;
  const restore = replaceDevToolDeps({ processTree: async (root: number) => { const t = await realTree(root); t?.add(helperPid); return t; } });
  try { return await run('dev', { action: 'start_server', project: dir, script: 'dev', port: await freePort() }); } finally { restore(); }
}
const portOpen = (port: number) => new Promise<boolean>((resolve) => {
  const s = net.connect(port, '127.0.0.1');
  s.once('connect', () => { s.destroy(); resolve(true); });
  s.once('error', () => resolve(false));
});

console.log('\n=== Stopping a dev server whose port closes a moment late ===\n');
// The helpers are stopped however the test ends (a crash left one running).
try {

console.log('--- 0. Without the hook, the helper\'s port is not the server\'s ---');
{
  const unmarked = await project('unmarked', 600_000);
  const r0 = await run('dev', { action: 'start_server', project: unmarked, script: 'dev', port: await freePort() });
  ok('0. a port the helper (outside the server\'s tree) holds: not verified, not started', !r0.success && r0.verification?.status !== 'verified', (r0.verification?.evidence ?? r0.output).slice(0, 200));
}

console.log('--- 1. The port closes 0.8 s after the process ---');
const lagging = await project('lagging', 800);
let r = await startWithHelper(lagging);
ok('1. the server started', r.success && r.verification?.status === 'verified', r.verification?.evidence ?? r.output.slice(0, 200));
r = await run('dev', { action: 'stop_server', project: lagging });
// Verified on Linux only (owner's decision, 2026-12-17): elsewhere processes that
// detached themselves cannot be ruled out, so a stop that worked is unverifiable.
const stopStatus = process.platform === 'linux' ? 'verified' : 'unverifiable';
ok(`1. the stop is ${stopStatus}: process stopped, port closed`, r.success && r.verification?.status === stopStatus && /stopped, port closed/.test(r.verification?.evidence ?? ''), r.verification?.evidence ?? r.output.slice(0, 200));


console.log('\n--- 2. The port never closes ---');
const stuck = await project('stuck', 600_000);
r = await startWithHelper(stuck);
ok('2. the server started', r.success, r.verification?.evidence ?? r.output.slice(0, 200));
const t0 = Date.now();
r = await run('dev', { action: 'stop_server', project: stuck });
const took = Date.now() - t0;
ok('2. still reported as failed: port still open', !r.success && /port still open/.test(r.output + (r.verification?.evidence ?? '')), (r.verification?.evidence ?? r.output).slice(0, 200));
ok('2. after waiting for the port (2.5 s here), not for ever', took >= 2_400 && took < 15_000, `${took} ms`);
} finally {
  // Servers the dev tool started run detached off Windows: stopped here too, whatever happened.
  for (const name of ['unmarked', 'lagging', 'stuck']) {
    const dir = path.join(projects, name);
    if (fs.existsSync(dir)) await run('dev', { action: 'stop_server', project: dir }).catch(() => undefined);
  }
  cleanup();
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
