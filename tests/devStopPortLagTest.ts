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
 * The lag is reproduced with a helper process outside the server's process
 * group, which holds the port for a while after the server has gone.
 */

import * as fs from 'fs';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';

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
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');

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

// A project whose "dev" server hands its port to a helper in its own process
// group; the helper keeps it LAG_MS after the server is gone.
function project(name: string, lagMs: number): string {
  const dir = path.join(projects, name);
  fs.mkdirSync(dir);
  fs.writeFileSync(path.join(dir, 'holder.js'), `
    const http = require('http');
    const server = http.createServer((req, res) => res.end('hi')).listen(Number(process.env.PORT), '127.0.0.1', () => console.log('ready on http://localhost:' + process.env.PORT));
    // The server holds this pipe open; it closes the moment the server dies.
    // (Polling the server's pid failed under load: a dead process can stay a
    // zombie for seconds, and kill(pid, 0) still succeeds on it.)
    process.stdin.on('data', () => {});
    process.stdin.on('close', () => setTimeout(() => process.exit(0), ${lagMs}));
  `);
  fs.writeFileSync(path.join(dir, 'server.js'), `
    const { spawn } = require('child_process');
    const holder = spawn(process.execPath, [require('path').join(__dirname, 'holder.js'), String(process.pid)], { detached: true, stdio: ['pipe', 'pipe', 'inherit'] });
    require('fs').writeFileSync(require('path').join(__dirname, 'holder.pid'), String(holder.pid));
    holder.stdout.pipe(process.stdout);
    setInterval(() => {}, 1000);
  `);
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', private: true, scripts: { dev: 'node server.js' } }, null, 2));
  return dir;
}
const cleanup = (dir: string) => { try { process.kill(Number(fs.readFileSync(path.join(dir, 'holder.pid'), 'utf8')), 'SIGKILL'); } catch { /* gone */ } };

console.log('\n=== Stopping a dev server whose port closes a moment late ===\n');

console.log('--- 1. The port closes 0.8 s after the process ---');
const lagging = project('lagging', 800);
let r = await run('dev', { action: 'start_server', project: lagging, script: 'dev', port: await freePort() });
ok('1. the server started', r.success && r.verification?.status === 'verified', r.verification?.evidence ?? r.output.slice(0, 200));
r = await run('dev', { action: 'stop_server', project: lagging });
ok('1. the stop is verified: process stopped, port closed', r.success && r.verification?.status === 'verified' && /stopped, port closed/.test(r.verification?.evidence ?? ''), r.verification?.evidence ?? r.output.slice(0, 200));
cleanup(lagging);

console.log('\n--- 2. The port never closes ---');
const stuck = project('stuck', 600_000);
r = await run('dev', { action: 'start_server', project: stuck, script: 'dev', port: await freePort() });
ok('2. the server started', r.success, r.verification?.evidence ?? r.output.slice(0, 200));
const t0 = Date.now();
r = await run('dev', { action: 'stop_server', project: stuck });
const took = Date.now() - t0;
ok('2. still reported as failed: port still open', !r.success && /port still open/.test(r.output + (r.verification?.evidence ?? '')), (r.verification?.evidence ?? r.output).slice(0, 200));
ok('2. after waiting for the port (2.5 s here), not for ever', took >= 2_400 && took < 15_000, `${took} ms`);
cleanup(stuck);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
