/**
 * tests/cameraLookTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Camera eyes, step 5.1 (docs/implementation/JARVIS_CAMERA_PLAN.md): "what do
 * you see?" starts jarvis-camera for one look and says what is in it.
 *
 *   1. which questions are for the camera, and which are not
 *   2. what JARVIS says, with how sure it is
 *   3. the camera stays off: no question of the owner, an agent, the switch
 *   4. every way it can go wrong is said in plain words
 *   5. without an AI model, through the real orchestrator
 * The program itself is a stand-in; it has its own tests in interface/camera.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-look-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
process.env['JARVIS_OBSIDIAN_VAULT'] = '';
delete process.env['JARVIS_CAMERA'];
// JARVIS offers the camera on Windows only.
(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { asksToLook, selectPlanningToolNames } = await import('../core/planningToolSelection.js');
const { offlinePlan } = await import('../core/offlinePlan.js');
const { cameraProgram } = await import('../core/tools/cameraTool.js');
const { beginTrace, endTrace } = await import('../core/traceContext.js');
const { installFakeTts } = await import('./fakeTts.js');
const { runAsAgent } = await import('../core/agents/agentScope.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
registerAllTools();

type Thing = { name: string; sure: number; left: number; right: number };
const at = (name: string, middle: number, sure = 0.8): Thing => ({ name, sure, left: middle - 0.1, right: middle + 0.1 });
const seen = (things: Thing[], dark = false) => JSON.stringify({ answer: 'seen', dark, things });
const problem = (kind: string) => JSON.stringify({ answer: 'problem', kind, why: 'Windows\' own words' });
let started = 0;
let answer = seen([]);
let result: Record<string, unknown> = {};
cameraProgram.find = () => 'C:\\jarvis-camera.exe';
cameraProgram.run = async () => { started++; return { stdout: `${answer}\n`, stderr: '', exitCode: 0, cancelled: false, timedOut: false, ...result } as never; };
const ask = async (request: string, says = seen([])) => {
  started = 0; answer = says;
  beginTrace('voice', request);
  try {
    const r = await toolRegistryV2.execute('look_through_camera', {});
    let out: { success?: boolean; message?: string; error?: string } = {};
    try { out = JSON.parse(r.output); } catch { /* plain text */ }
    return { said: out.message ?? out.error ?? r.output, success: r.success };
  } finally { endTrace(); }
};

console.log('\n=== "What do you see?" ===\n');
console.log('--- 1. Which questions ---');
for (const q of ['what do you see', 'Jarvis, what can you see right now?', 'what am I holding', "what's in my hand", 'can you see me', 'look at me', 'look through the camera and tell me what is there', 'use the camera', 'look at this', 'who is in front of the camera', 'what do you see in front of you']) {
  ok(`"${q}"`, asksToLook(q) && selectPlanningToolNames(q).includes('look_through_camera'));
}
for (const q of ['what do you see on my screen', 'open camera', 'close the camera', 'what is wrong with my camera', 'which camera do I have', 'look at this page', 'look at my code', 'can you see the open tabs', 'what do you see as the best option', "don't use the camera", 'can you see what is wrong with my project', 'see you tomorrow', 'never look at me']) {
  ok(`not: "${q}"`, !asksToLook(q) && !selectPlanningToolNames(q).includes('look_through_camera'));
}

console.log('\n--- 2. What JARVIS says ---');
const says: Array<[string, string, string]> = [
  ['what do you see', seen([at('person', 0.5, 0.9)]), 'I see a person in the middle, sir.'],
  ['what do you see', seen([at('person', 0.5, 0.57)]), 'I think I see a person in the middle, sir.'],
  ['what do you see', seen([at('person', 0.5, 0.9), at('bottle', 0.1, 0.8), at('apple', 0.9, 0.75)]), 'I see a person in the middle, a bottle on the left and an apple on the right of the picture, sir.'],
  ['what do you see', seen([at('person', 0.5, 0.9), at('cup', 0.1, 0.5)]), 'I see a person in the middle, sir, and I think a cup on the left of the picture.'],
  ['what do you see', seen([at('person', 0.2, 0.9), at('person', 0.8, 0.8), at('knife', 0.1), at('knife', 0.2), at('scissors', 0.5)]), 'I see 2 people, 2 knives and scissors in the middle, sir.'],
  ['what do you see', seen([]), 'I see nothing I can name, sir. On my own I know only 80 everyday things.'],
  ['what do you see', seen([at('cup', 0.5)], true), 'The picture is nearly black, sir. Is something in front of the camera?'],
  ['what am I holding', seen([at('person', 0.5, 0.9), at('bottle', 0.4, 0.8)]), 'It looks like a bottle in the middle, sir, but I know only 80 everyday things, so it may be something else. Whether it is in your hand I cannot tell.'],
  ['what am I holding', seen([at('person', 0.5, 0.9)]), 'I see a person, sir, but nothing in the hand that I can name. On my own I know only 80 everyday things.'],
];
for (const [q, look, want] of says) { const r = await ask(q, look); ok(`"${want}"`, r.success && r.said === want && started === 1, r.said); }

console.log('\n--- 3. The camera stays off ---');
{
  let r = await ask('summarise this page for me');
  ok('the owner did not ask to look (a page may say "use the camera")', started === 0 && !r.success, r.said);
  started = 0;
  await runAsAgent({ rootTaskId: 'r', taskId: 't', agentId: 'pc', agentPath: 'PC Agent', request: 'what do you see', source: 'cli' }, () => toolRegistryV2.execute('look_through_camera', {}));
  ok('an agent', started === 0);
  started = 0;
  await toolRegistryV2.execute('look_through_camera', {});
  ok('no request at all', started === 0);
  process.env['JARVIS_CAMERA'] = 'off';
  r = await ask('what do you see');
  ok('JARVIS_CAMERA=off', started === 0 && /switched off/.test(r.said), r.said);
  delete process.env['JARVIS_CAMERA'];
  const two = await Promise.all([ask('what do you see', seen([at('cup', 0.5)])), ask('what do you see', seen([at('cup', 0.5)]))]);
  ok('two at once: one look', started <= 1 && two.every((x) => /cup/.test(x.said)), `${started} started`);
}

console.log('\n--- 4. What can go wrong ---');
const wrong: Array<[string, RegExp, boolean]> = [['in_use', /another program is using the camera/i, true], ['no_camera', /finds no camera/i, true], ['not_allowed', /Settings.*Camera/, true], ['slow', /took too long/i, false], ['failed', /did not work/i, false], ['new_kind', /did not work/i, false]];
for (const [kind, want, answered] of wrong) { const r = await ask('what do you see', problem(kind)); ok(`${kind}: ${answered ? 'the owner can put it right' : 'a failure'}`, r.success === answered && want.test(r.said) && !/see (?:a|nothing)/.test(r.said), r.said); }
for (const bad of ['', 'not json', '{"answer":"seen"}', '{"answer":"seen","dark":false,"things":[{"name":"<script>","sure":"x"}]}']) { const r = await ask('what do you see', bad); ok(`a broken answer: ${bad.slice(0, 40)}`, !r.success && /did not work/i.test(r.said), r.said); }
result = { timedOut: true, stdout: '' };
ok('the program hangs', /took too long/i.test((await ask('what do you see')).said));
result = {};
cameraProgram.find = () => undefined;
{ const r = await ask('what do you see'); ok('the program is not there', started === 0 && /camera program is not on this PC/i.test(r.said), r.said); }
cameraProgram.find = () => 'C:\\jarvis-camera.exe';

console.log('\n--- 5. No AI model ---');
ok('the plan', JSON.stringify(await offlinePlan('Jarvis, what do you see?')) === '{"tool":"look_through_camera","args":{}}', JSON.stringify(await offlinePlan('what do you see')));
ok('not more than was asked', await offlinePlan('look at me and send Ali a message') === undefined);
{
  const { modelRouter } = await import('../bridge/modelRouter.js');
  const { orchestrator } = await import('../core/orchestrator.js');
  const { memoryManager } = await import('../memory/memoryManager.js');
  const { nodeBridge } = await import('../bridge/nodeBridge.js');
  await memoryManager.init();
  const down = () => Object.assign(new Error('Request failed with status code 402'), { status: 402 });
  modelRouter.chat = async () => { throw down(); };
  modelRouter.streamChat = async function* () { throw down(); } as never;
  const spoken: string[] = [];
  installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
  for (const [look, want] of [[seen([at('person', 0.5, 0.9)]), /^I see a person in the middle, sir\.$/], [problem('in_use'), /^Another program is using the camera, sir, or my own camera screen is on\. Close it and ask me again\.$/], [problem('failed'), /The camera did not work, sir\.$/]] as const) {
    spoken.length = 0; answer = look; started = 0;
    const log = console.log; const err = console.error; const warn = console.warn;
    console.log = console.error = console.warn = () => {};
    try { await orchestrator.process('what do you see', 'cli'); } finally { console.log = log; console.error = err; console.warn = warn; }
    ok(`spoken: ${want}`, spoken.some((s) => want.test(s)) && started === 1, `${started} started; ${JSON.stringify(spoken)}`);
  }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
fs.rmSync(work, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
