/**
 * tests/stallCheckFinishedNodeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-12, the first real Obscura request: Obscura loaded
 * github.com and JARVIS's own check confirmed it, but the step had taken 46 s.
 * The stall check runs right after a step finishes, while that step is still
 * marked running, so the step counted itself as "stalled for over 30 s". The
 * plan was interrupted, "I detected a critical failure mid-execution" was
 * spoken, and the reply blamed a network error that never happened.
 *
 *   1. The check, directly: the step that just finished is not stalled; another
 *      step running for over 30 s still is.
 *   2. Through the orchestrator's executor: a long step that succeeded keeps
 *      the plan going; a long step still running beside a finished one still
 *      stops it.
 *   3. Obscura gets 30 s to start (it took over 15 s on the owner's busy PC).
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-stall-check-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
delete process.env['JARVIS_OBSCURA_PATH'];

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const { TaskGraphBuilder, taskGraphEngine } = await import('../core/taskGraphEngine.js');
const { reflectionEngine } = await import('../core/reflectionEngine.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { currentTaskNode } = await import('../core/taskContext.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { OBSCURA_LIMITS } = await import('../control/obscura/obscuraConfig.js');
const { ObscuraSupervisor } = await import('../control/obscura/obscuraSupervisor.js');

const LONG_AGO = 60_000;

try {
  // ── 1. The check itself ─────────────────────────────────────────────────────
  console.log('\n--- 1. The stall check ---');
  const b = new TaskGraphBuilder('two steps');
  const A = b.addTask({ tool: 'step_a', args: {}, description: 'A' });
  const B = b.addTask({ tool: 'step_b', args: {}, description: 'B' });
  const graph = b.build();
  const nodeA = graph.nodes.get(A)!;
  const nodeB = graph.nodes.get(B)!;
  nodeA.status = 'running';
  nodeA.startedAt = Date.now() - LONG_AGO;

  const alone = reflectionEngine.midExecutionCheck(graph);
  ok('a step running for over 30 s is stalled', alone.signal === 'abort' && alone.stalledNodes.includes(A), JSON.stringify(alone));
  const justFinished = reflectionEngine.midExecutionCheck(graph, undefined, undefined, A);
  ok('the step that just finished is not stalled', justFinished.signal !== 'abort' && !justFinished.stalledNodes.includes(A), JSON.stringify(justFinished));

  nodeB.status = 'running';
  nodeB.startedAt = Date.now() - LONG_AGO;
  const other = reflectionEngine.midExecutionCheck(graph, undefined, undefined, A);
  ok('another step running for over 30 s is still stalled', other.signal === 'abort' && other.stalledNodes.join(',') === B, JSON.stringify(other));

  nodeB.startedAt = Date.now() - 1_000;
  const fresh = reflectionEngine.midExecutionCheck(graph, undefined, undefined, A);
  ok('a step running for 1 s is not stalled', fresh.signal !== 'abort', JSON.stringify(fresh));

  // ── 2. Through the orchestrator's executor ──────────────────────────────────
  console.log('\n--- 2. The orchestrator ---');
  const announced: string[] = [];
  (orchestrator as any).announce = (text: string) => { announced.push(text); };
  const meta = { category: 'OBSERVATION', risk: 0, reversible: 'yes', external: 'none', effect: 'Test step.', output: { format: 'text', description: 'Text' } };
  const backdate = () => { const node = currentTaskNode(); if (node) node.startedAt = Date.now() - LONG_AGO; };
  toolRegistryV2.register({
    name: 'test_long_step', description: 'Stand-in step that took over 30 s.', riskLevel: 'low', meta, inputSchema: {}, fallbacks: [],
    async execute() { backdate(); return 'the page loaded'; },
  } as any);
  toolRegistryV2.register({
    name: 'test_still_running', description: 'Stand-in step still running after 30 s.', riskLevel: 'low', meta, inputSchema: {}, fallbacks: [],
    async execute() { backdate(); await sleep(400); return 'late'; },
  } as any);
  toolRegistryV2.register({
    name: 'test_quick_step', description: 'Stand-in quick step.', riskLevel: 'low', meta, inputSchema: {}, fallbacks: [],
    async execute() { await sleep(50); return 'quick'; },
  } as any);

  const b1 = new TaskGraphBuilder('one long step that succeeds');
  const L = b1.addTask({ tool: 'test_long_step', args: {}, description: 'long' });
  let g1 = b1.build();
  g1 = await taskGraphEngine.execute(g1, (orchestrator as any).makeMidMonitoredExecutor(g1));
  ok('a long step that succeeded: the plan completes', g1.status === 'completed', g1.status);
  ok('its result is kept', g1.nodes.get(L)?.status === 'done' && String(g1.nodes.get(L)?.result ?? '').includes('the page loaded'), String(g1.nodes.get(L)?.result));
  ok('no "critical failure" is spoken', !announced.some((t) => /critical failure/i.test(t)), announced.join(' | '));

  announced.length = 0;
  const b2 = new TaskGraphBuilder('a quick step beside a stalled one');
  b2.addTask({ tool: 'test_still_running', args: {}, description: 'stalled' });
  b2.addTask({ tool: 'test_quick_step', args: {}, description: 'quick' });
  let g2 = b2.build();
  g2 = await taskGraphEngine.execute(g2, (orchestrator as any).makeMidMonitoredExecutor(g2));
  ok('a step still running after 30 s beside a finished one: the plan is stopped', g2.status === 'interrupted', g2.status);
  ok('and it is said', announced.some((t) => /critical failure/i.test(t)), announced.join(' | '));

  // ── 3. Obscura's start limit ────────────────────────────────────────────────
  console.log('\n--- 3. Obscura start limit ---');
  ok('Obscura gets 30 s to start', OBSCURA_LIMITS.startTimeoutMs === 30_000, String(OBSCURA_LIMITS.startTimeoutMs));
  ok('the supervisor uses it by default', (new ObscuraSupervisor() as any).o.startTimeoutMs === 30_000);
  ok('a call still has its own 40 s limit (unchanged)', OBSCURA_LIMITS.callTimeoutMs === 40_000);
} catch (err) {
  ok('test ran without an exception', false, err instanceof Error ? err.stack ?? err.message : String(err));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(work, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
