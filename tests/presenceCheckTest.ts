/**
 * tests/presenceCheckTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PC run 2026-11-29: "are you listening me" went to the LLM planner, which
 * called list_capabilities, and a second model call wrote the answer: 20 s
 * before "Yes, sir, I am listening." (Owner request 2026-11-29: "fix these
 * three problems".) A question that only asks whether JARVIS hears you is
 * answered at once, without the model.
 *
 *   1. the phrases (as heard, after the voice clean-up drops "can you") get
 *      the listening reply
 *   2. said with JARVIS idle: the reply, no model call
 *   3. lookalikes are not taken for it; "why are you not listening" still
 *      looks into what JARVIS is doing
 *   4. said while JARVIS is busy: small talk, so the request in progress is
 *      not cancelled (Voice #2 rule)
 *
 * Throwaway data folder; the model is a stand-in; speech is captured, not played.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const skillsDir = path.join(path.resolve(here, '..'), 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-presence-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
process.env['JARVIS_CHROME_PROFILE'] = path.join(workspace, 'no-chrome-profile');
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { orchestrator } = await import('../core/orchestrator.js');
{ const { worldState } = await import('../core/worldState.js'); (worldState as any).refresh = async () => {}; }
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { agentStateMachine } = await import('../core/agentStateMachine.js');
const { voiceWhileBusy } = await import('../core/deterministicRoutes.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

let modelCalls = 0;
modelRouter.chat = async () => { modelCalls++; return { content: 'The model answered.' } as any; };
modelRouter.streamChat = async function* () { modelCalls++; yield 'The model answered.'; } as any;
const spoken: string[] = [];
const { nodeBridge } = await import('../bridge/nodeBridge.js');
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);

const REPLY = "Yes, sir. I'm listening.";
const route = (t: string) => orchestrator.matchDeterministicCommand(t);

console.log('\n=== "Are you listening?" is answered at once ===\n');

console.log('--- 1. The phrases ---');
const PHRASES = ['are you listening me', 'are you listening to me', 'are you listening', 'Are you listening, Jarvis?',
  'can you hear me', 'do you hear me', 'can you hear me jarvis', 'hey jarvis can you hear me', 'are you awake', 'you there',
  'are you still there', 'are you with me', 'hello are you listening', 'can you respond to me',
  // As Google STT heard them on the owner's PC (2026-11-29): "jarvis are you listen", "can you response me".
  'jarvis are you listen', 'are you listen me', 'r u listening', 'are u listening', 'you listening', 'can you response me'];
for (const t of PHRASES) {
  const r = route(t);
  ok(`1. "${t}": "${REPLY}"`, r?.reply === REPLY, JSON.stringify(r));
}
{
  const r = route('are you there');
  ok('1. existing "are you there" unchanged (the greeting)', r?.type === 'greeting', JSON.stringify(r));
}

console.log('\n--- 2. Idle: answered without the model ---');
for (const t of ['are you listening me', 'can you hear me']) {
  agentStateMachine.reset();
  spoken.length = 0;
  const before = modelCalls;
  await orchestrator.process(t, 'voice').catch((e: Error) => spoken.push(`THROWN: ${e.message}`));
  await sleep(250);
  ok(`2. "${t}": JARVIS says "${REPLY}"`, spoken.join(' | ') === REPLY, spoken.join(' | '));
  ok(`2. "${t}": no model call`, modelCalls === before, `model calls: ${modelCalls - before}`);
}

console.log('\n--- 3. Lookalikes ---');
for (const t of ['are you listening to music', 'are you listen to music', 'listen to me', 'can you hear me play the guitar', 'do you hear music',
  'respond to my email', 'are you there yet with the report']) {
  const r = route(t);
  ok(`3. "${t}" is not the listening reply`, r?.reply !== REPLY, JSON.stringify(r));
}
for (const t of ['why are you not listening', 'why are you not listening to me']) {
  const r = route(t);
  ok(`3. "${t}" still looks into what JARVIS is doing`, r?.type === 'investigate_stuck', JSON.stringify(r));
}

console.log('\n--- 4. While busy ---');
for (const t of ['are you listening me', 'can you hear me']) {
  const decision = voiceWhileBusy(route(t));
  ok(`4. "${t}" while busy: ignored, the request in progress is not cancelled`, decision === 'ignore', `decision: ${decision}`);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
