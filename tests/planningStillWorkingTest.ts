/**
 * tests/planningStillWorkingTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * When the model takes long to plan, JARVIS says once that it is still
 * working, and the request then ends normally.
 *
 * On the owner's PC (2026-11-30) Gemini timed out twice (20 s each) while
 * planning "tell me whats the weather in washington dc": JARVIS said nothing
 * for 42 s, and the owner asked again. The model is a stand-in here; the wait
 * is shortened with JARVIS_PLANNING_STILL_WORKING_MS.
 *
 *   1. slow planning: "Still working on it, sir." is said once, before the
 *      reply; the reply follows and the state is IDLE again
 *   2. fast planning: nothing extra is said
 *   3. very slow planning: the message is still said only once
 *   4. JARVIS_PLANNING_STILL_WORKING_MS=0: no message
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-still-working-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PLANNING_STILL_WORKING_MS'] = '300';
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { agentStateMachine, AgentState } = await import('../core/agentStateMachine.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

// A stand-in model: the planning call answers after `planDelayMs`.
let planDelayMs = 0;
const REPLY = 'The capital of France is Paris, sir.';
modelRouter.chat = async (req: any) => {
  if (req.tools) await new Promise((r) => setTimeout(r, planDelayMs));
  return { content: REPLY } as any;
};
modelRouter.streamChat = async function* () { yield REPLY; } as any;

const spoken: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
const STILL = /still working on it/i;

async function say(input: string, delayMs: number): Promise<string[]> {
  spoken.length = 0; planDelayMs = delayMs;
  (toolRegistryV2 as any)._metrics.clear();
  await orchestrator.process(input, 'voice');
  for (let i = 0; i < 100 && agentStateMachine.currentState !== AgentState.IDLE; i++) await new Promise((r) => setTimeout(r, 10));
  return [...spoken];
}

console.log('\n=== Slow planning: JARVIS says it is still working ===\n');

let s = await say('what is the capital of france', 900);
ok('1. "still working" said once', s.filter((t) => STILL.test(t)).length === 1, JSON.stringify(s));
ok('1. …before the reply, and the reply follows', STILL.test(s[0] ?? '') && s.some((t) => t.includes('Paris')), JSON.stringify(s));
ok('1. the state is IDLE again', agentStateMachine.currentState === AgentState.IDLE, String(agentStateMachine.currentState));

s = await say('what is the capital of italy', 20);
ok('2. fast planning: nothing extra said', !s.some((t) => STILL.test(t)), JSON.stringify(s));

s = await say('what is the capital of spain', 1500);
ok('3. very slow planning: said only once', s.filter((t) => STILL.test(t)).length === 1, JSON.stringify(s));

process.env['JARVIS_PLANNING_STILL_WORKING_MS'] = '0';
s = await say('what is the capital of germany', 900);
ok('4. turned off (0): no message', !s.some((t) => STILL.test(t)), JSON.stringify(s));

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
