/**
 * tests/neverSilentTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A request that was carried out always ends with something said. When the
 * reply was streamed (a checked action), and the stream and then the second
 * try both failed, the errors were printed and JARVIS said nothing. An empty
 * reply was silent too, streamed or not, and for small talk.
 *
 *   1. a checked action: the stream fails or is empty, the second try fails or
 *      is empty → JARVIS says what the steps show, once
 *   2. a step that only read: an empty reply → JARVIS's own words
 *   3. the second try works: its reply is said, nothing is added
 *   4. a reply that works is said as before, once
 *   5. a request that was stopped stays quiet
 *   6. small talk with an empty stream
 *
 * The model and the tools' work are stand-ins; the orchestrator, the evidence
 * of the steps and the speech path are real.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-never-silent-')));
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

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { orchestrator } = await import('../core/orchestrator.js');
{ const { worldState } = await import('../core/worldState.js'); (worldState as any).refresh = async () => {}; }
const { modelRouter } = await import('../bridge/modelRouter.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { agentStateMachine } = await import('../core/agentStateMachine.js');
const { memoryManager } = await import('../memory/memoryManager.js');
await memoryManager.init();
await (await import('../core/goalManager.js')).goalManager.init();
registerAllTools();
await (orchestrator as any).skillsReady;

const tab = toolRegistryV2.get('control_browser')! as any;
tab.execute = async () => JSON.stringify({ success: true, action: 'refreshTab', target: 'youtube', message: 'Refreshed "YouTube" (checked: the page loaded again)', error: null });
tab.requiredLevel = 0;
(toolRegistryV2.get('list_capabilities')! as any).execute = async () => JSON.stringify({ success: true, groups: ['apps', 'browser'] });

type Say = string | 'FAIL';
let plan: { name: string; args: unknown } | undefined;
let stream: Say[] = [];
let second: Say = 'FAIL';
let streams = 0;
let chats = 0;
modelRouter.chat = async (req: any) => {
  if (req.tools && plan) {
    const p = plan; plan = undefined;
    return { content: '', tool_calls: [{ id: 'c0', type: 'function', function: { name: p.name, arguments: JSON.stringify(p.args) } }] } as any;
  }
  chats++;
  if (second === 'FAIL') throw new Error('API error 503: server error');
  return { content: second } as any;
};
modelRouter.streamChat = async function* () {
  streams++;
  for (const s of stream) { if (s === 'FAIL') throw new Error('LLM stream aborted by the server'); yield s; }
} as any;
const spoken: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);

const REFRESH = ['refresh the youtube tab', { name: 'control_browser', args: { action: 'refresh', target: 'youtube' } }] as const;
const LOOK = ['start the dev server on port 3456', { name: 'list_capabilities', args: {} }] as const;
async function ask([input, step]: readonly [string, { name: string; args: unknown }?], s: Say[], c: Say): Promise<string> {
  agentStateMachine.reset();
  spoken.length = 0; streams = 0; chats = 0;
  plan = step; stream = s; second = c;
  await orchestrator.process(input, 'cli').catch((e: Error) => spoken.push(`THROWN: ${e.message}`));
  await sleep(150);
  return spoken.join(' | ');
}
/** What the steps show, in JARVIS's own words (core/actionHonesty.ts honestSummary). */
const FROM_STEPS = /control browser step was done and checked/i;

console.log('\n=== JARVIS always says something ===\n');
console.log('--- 1. A checked action ---');
for (const [what, s, c] of [
  ['the stream fails, the second try fails', ['FAIL'], 'FAIL'],
  ['the stream is empty, the second try fails', [], 'FAIL'],
  ['the stream only thinks, the second try fails', ['<think>hm, ', 'let me see</think>'], 'FAIL'],
  ['the stream fails, the second try is empty', ['FAIL'], ''],
  ['the stream fails, the second try only thinks', ['FAIL'], '<think>hm</think>'],
  ['the stream never stops thinking, nor does the second try', ['<think>hm, let me'], '<think>hm, let me see'],
] as [string, Say[], Say][]) {
  const heard = await ask(REFRESH, s, c);
  ok(`1. ${what}: what the steps show is said, once`, FROM_STEPS.test(heard) && !/\|/.test(heard) && !/think|undefined/.test(heard), heard || '(silence)');
  ok(`1. …after a stream and a second try`, streams === 1 && chats === 1, `${streams} stream(s), ${chats} second try`);
}
{
  const last = memoryManager.getConversationHistory(1)[0];
  ok('1. …and it is remembered as what JARVIS said', last?.role === 'assistant' && FROM_STEPS.test(last.content), last?.content);
}

console.log('\n--- 2. A step that only read ---');
{
  const heard = await ask(LOOK, [], '');
  ok('2. an empty reply: JARVIS says that nothing was started', /didn't start anything/i.test(heard), heard || '(silence)');
}

console.log('\n--- 3. The second try works ---');
{
  let heard = await ask(REFRESH, ['FAIL'], 'I refreshed the YouTube tab, sir.');
  ok('3. its reply is said, nothing added', heard === 'I refreshed the YouTube tab, sir.', heard);
  heard = await ask(REFRESH, [], 'I refreshed the YouTube tab, sir.');
  ok('3. also after an empty stream', heard === 'I refreshed the YouTube tab, sir.', heard || '(silence)');
}

console.log('\n--- 4. A reply that works ---');
{
  const heard = await ask(REFRESH, ['I refreshed ', 'the YouTube tab, sir.'], 'FAIL');
  ok('4. said as before, once, without a second try', heard === 'I refreshed the YouTube tab, sir.' && chats === 0, heard);
}

console.log('\n--- 5. A stopped request ---');
{
  agentStateMachine.reset();
  spoken.length = 0; plan = REFRESH[1]; second = 'FAIL';
  let inStream = false;
  let release!: () => void;
  const held = new Promise<void>((r) => { release = r; });
  const real = modelRouter.streamChat;
  modelRouter.streamChat = async function* () { inStream = true; await held; throw new Error('aborted'); } as any;
  const p = orchestrator.process(REFRESH[0], 'cli').catch(() => undefined);
  for (let i = 0; i < 200 && !inStream; i++) await sleep(20);
  agentStateMachine.interrupt();
  release();
  await p; await sleep(150);
  modelRouter.streamChat = real;
  ok('5. nothing is said after "stop"', inStream && spoken.length === 0, spoken.join(' | '));
}

console.log('\n--- 6. Small talk ---');
{
  // Common greetings have a fixed answer; the path for the rest is called here.
  const chat = async (s: Say[], c: Say) => {
    agentStateMachine.reset();
    spoken.length = 0; plan = undefined; stream = s; second = c;
    await (orchestrator as any).streamDirectChat('good evening');
    await sleep(150);
    return spoken.join(' | ');
  };
  let heard = await chat([], 'Very well, sir.');
  ok('6. an empty stream: the second try is said', heard === 'Very well, sir.', heard || '(silence)');
  heard = await chat([], '');
  ok('6. both empty: JARVIS still says something', heard.length > 0 && !/undefined/.test(heard), heard || '(silence)');
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
