/**
 * tests/serverStartTimeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-23: a website that was slow to start while the PC was
 * busy was stopped after 20 seconds. JARVIS_DEV_SERVER_START_MS promises 30,
 * but the dev tool runs under the time budget of its risk level, 20.
 *
 *   1. a tool can say how long a call needs; its budget is then at least that
 *   2. the dev tool says so for start_server only: the start time and room for
 *      the checks around it
 *   3. a budget the owner set (JARVIS_TOOL_BUDGET_MEDIUM_MS) still decides
 *   4. a real server that answers after 22 seconds is started, through the
 *      registry, as the orchestrator calls it
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-start-time-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PROJECT_ROOTS'] = workspace;
process.env['JARVIS_TOOL_STOP_GRACE_MS'] = '300';
for (const k of ['JARVIS_TOOL_BUDGET_LOW_MS', 'JARVIS_TOOL_BUDGET_MEDIUM_MS', 'JARVIS_TOOL_BUDGET_HIGH_MS', 'JARVIS_DEV_SERVER_START_MS']) delete process.env[k];

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const { toolExecutionSandbox } = await import('../core/toolExecutionSandbox.js');
const { devTool } = await import('../tools/devTools.js');

console.log('\n=== A server gets the time it was promised ===\n');
{
  /** The budget the sandbox gives a call: read from the clock it starts. */
  const given = async (tool: Record<string, unknown>, args: Record<string, unknown> = {}): Promise<number> => {
    const real = globalThis.setTimeout;
    let first = -1;
    (globalThis as any).setTimeout = (fn: () => void, ms?: number, ...rest: unknown[]) => { if (first < 0) first = Number(ms); return real(fn, ms, ...rest as []); };
    try { await toolExecutionSandbox.run({ name: 'x', description: '', inputSchema: {}, fallbacks: [], riskLevel: 'medium', execute: async () => 'done', ...tool } as any, args); }
    finally { globalThis.setTimeout = real; }
    return first;
  };
  ok('1. without a word from the tool: the budget of its risk, as before', await given({}) === 20_000, String(await given({})));
  ok('1. a call that needs more gets it', await given({ timeNeededMs: () => 45_000 }) === 45_000, String(await given({ timeNeededMs: () => 45_000 })));
  ok('1. one that needs less keeps the budget of its risk', await given({ timeNeededMs: () => 5_000 }) === 20_000);
  for (const bad of [NaN, Infinity, -1, undefined]) ok(`1. an answer that is no time (${bad}) changes nothing`, await given({ timeNeededMs: () => bad }) === 20_000);
  ok('1. a tool that fails to say changes nothing', await given({ timeNeededMs: () => { throw new Error('x'); } }) === 20_000);
  ok('1. at most five minutes', await given({ timeNeededMs: () => 9_999_999 }) === 300_000, String(await given({ timeNeededMs: () => 9_999_999 })));

  const need = (args: Record<string, unknown>) => (devTool as any).timeNeededMs?.(args);
  ok('2. start_server: more than the 30 s it is promised', need({ action: 'start_server' }) > 30_000 && need({ action: 'START_SERVER' }) > 30_000, String(need({ action: 'start_server' })));
  ok('2. the other actions: no word', ['stop_server', 'servers', 'scripts', 'run', undefined].every((action) => need({ action }) === undefined));

  process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'] = '7000';
  ok('3. the owner\'s own budget decides', await given({ timeNeededMs: () => 45_000 }) === 7_000, String(await given({ timeNeededMs: () => 45_000 })));
  delete process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'];
}
{
  const project = path.join(workspace, 'slowsite');
  fs.mkdirSync(project);
  fs.writeFileSync(path.join(project, 'package.json'), JSON.stringify({ name: 'slowsite', scripts: { dev: 'node server.js' } }));
  fs.writeFileSync(path.join(project, 'server.js'), `setTimeout(() => {
  const s = require('http').createServer((q, r) => r.end('hello'));
  s.listen(0, '127.0.0.1', () => console.log('http://127.0.0.1:' + s.address().port + '/'));
}, 22000);`);
  const { registerAllTools } = await import('../core/tools/index.js');
  const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
  const { approvalGate } = await import('../security/approvalGate.js');
  registerAllTools();
  (approvalGate as any).requestApproval = async () => true;
  const t0 = Date.now();
  const r = await toolRegistryV2.execute('dev', { action: 'start_server', project, script: 'dev' });
  const took = Date.now() - t0;
  let body: any = {};
  try { body = JSON.parse(r.output); } catch { /* an error text */ }
  ok('4. a server that answers after 22 s is started', r.success && took > 21_000 && /answers|http/i.test(JSON.stringify(body)), `${Math.round(took / 1000)} s: ${r.output.slice(0, 260)}`);
  if (body.pid) await toolRegistryV2.execute('dev', { action: 'stop_server', pid: body.pid });
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
