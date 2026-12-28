/**
 * tests/cameraLookTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Camera eyes, step 5.1 (docs/implementation/JARVIS_CAMERA_PLAN.md): "what do
 * you see?" starts jarvis-camera for one look and says what is in it.
 *
 * Steps 5.2 (who is there, near or far) and 5.4 ("where is my bottle?") use the same look.
 *
 *   1. which questions are for the camera, and which are not
 *   2. what JARVIS says, with how sure it is
 *   3. the camera stays off: no question of the owner, an agent, the switch
 *   4. every way it can go wrong is said in plain words
 *   5. "take my picture": one photo that is kept, only for the owner's own words
 *   6. without an AI model, through the real orchestrator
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
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
const { asksForPhoto, asksToLook, lookQuestion } = await import('../core/cameraWords.js');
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

type Thing = { name: string; sure: number; left: number; top: number; right: number; bottom: number };
const at = (name: string, middle: number, sure = 0.8, wide = 0.2, top = 0.3, bottom = 0.7): Thing => ({ name, sure, left: middle - wide / 2, top, right: middle + wide / 2, bottom });
const seen = (things: Thing[], dark = false) => JSON.stringify({ answer: 'seen', dark, things });
const problem = (kind: string) => JSON.stringify({ answer: 'problem', kind, why: 'Windows\' own words' });
let started = 0;
let answer = seen([]);
let result: Record<string, unknown> = {};
cameraProgram.find = () => 'C:\\jarvis-camera.exe';
let word = '';
let appOpen = false;
cameraProgram.appOpen = async () => appOpen;
cameraProgram.run = async (_program, w) => { started++; word = w; return { stdout: `${answer}\n`, stderr: '', exitCode: 0, cancelled: false, timedOut: false, ...result } as never; };
const ask = async (request: string, says = seen([]), tool = 'look_through_camera') => {
  started = 0; answer = says;
  beginTrace('voice', request);
  try {
    const r = await toolRegistryV2.execute(tool, {});
    let out: { success?: boolean; message?: string; error?: string; taken?: boolean } = {};
    try { out = JSON.parse(r.output); } catch { /* plain text */ }
    return { said: out.message ?? out.error ?? r.output, success: r.success, taken: out.taken };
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
const wants = (q: string) => { const w = lookQuestion(q); return !w ? 'none' : w.want === 'thing' ? w.kinds.join('+') : w.want; };
for (const [want, questions] of Object.entries({
  held: ['what am I holding', "what's in my hand"],
  see: ['what do you see', 'who is in front of the camera'],
  people: ['how many people do you see', 'How many people are there in my room?', 'how many people are in the room right now', 'is anyone here', 'is there someone behind me', 'is somebody else in the room', 'where am I', 'where am I sitting', 'am I near or far', 'am I too close to the camera', 'how far am I from you'],
  bottle: ['where is my bottle', "Jarvis, where's my bottle?", 'where did I put my water bottle', 'can you see my bottle', 'tell me where my bottle is'],
  'cell phone': ['where is my phone', 'where is my mobile phone right now'],
  'backpack+handbag+suitcase': ['where is my bag'], scissors: ['where are the scissors'], remote: ['where is the TV remote'],
  none: ['how many people live in Karachi', 'how many people are there in Pakistan', 'is anyone there who can fix my car', 'where am I going wrong', 'where am I from', 'how far am I from Lahore', 'am I close to finishing', 'where is my book saved', 'where is my book file', 'where is my brother', 'where is my car', 'where is the train', 'where is my keyboard shortcut', 'where is my phone number', "I don't know where my bottle is", 'where is my mouse on the screen', 'remember where my phone is', 'where is my bottle factory'],
})) for (const q of questions) ok(`${want}: "${q}"`, wants(q) === want && selectPlanningToolNames(q).includes('look_through_camera') === (want !== 'none'), wants(q));
{
  const known = new Set([...(/const NAMES[^=]*=\s*\[([\s\S]*?)\];/.exec(fs.readFileSync(new URL('../interface/camera/src/things.rs', import.meta.url), 'utf8'))?.[1] ?? '').matchAll(/"([^"]+)"/g)].map((m) => m[1]!));
  const named = ['bag', 'glass', 'ball', 'mug', 'sofa', 'plant', 'teddy', 'purse', 'television', 'hair dryer', 'computer mouse', 'cup', 'laptop', 'tie'].flatMap((x) => { const w = lookQuestion(`where is my ${x}`); return w?.want === 'thing' ? w.kinds : ['?']; });
  ok('every thing asked for has a name the camera program knows', known.size === 80 && named.every((k) => known.has(k)), `${known.size} ${named.filter((k) => !known.has(k))}`);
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
  // Step 5.2: who is there, on which side, near or far.
  ['am I near or far', seen([at('person', 0.5, 0.9, 0.5)]), 'I see one person, sir, in the middle of the picture and close to the camera. The distance is an estimate.'],
  ['where am I', seen([at('person', 0.2, 0.6, 0.2)]), 'I think I see one person, sir, on the left of the picture and a few steps from the camera. The distance is an estimate.'],
  ['how many people do you see', seen([at('person', 0.2, 0.9, 0.1), at('person', 0.8, 0.8, 0.36), at('cup', 0.5)]), 'I see 2 people, sir. The nearest is on the right of the picture and close to the camera. The distance is an estimate.'],
  ['is anyone here', seen([at('person', 0.9, 0.9, 0.1)]), 'I see one person, sir, on the right of the picture and far from the camera. The distance is an estimate.'],
  ['is anyone here', seen([at('chair', 0.5)]), 'I see nobody, sir.'],
  ['is anyone here', seen([], true), 'The picture is nearly black, sir. Is something in front of the camera?'],
  // Step 5.4: where one thing is.
  ['where is my bottle', seen([at('person', 0.5, 0.9, 0.5), at('bottle', 0.1), at('cup', 0.3)]), 'I see a bottle on the left of the picture, sir, near a cup.'],
  ['where is my bottle', seen([at('person', 0.5, 0.9, 0.5), at('bottle', 0.8, 0.5, 0.1)]), 'I think I see a bottle on the right of the picture, sir, near a person.'],
  ['where is my phone', seen([at('cell phone', 0.5), at('cup', 0.1)]), 'I see a cell phone in the middle of the picture, sir.'],
  ['where is my bottle', seen([at('bottle', 0.1), at('bottle', 0.9)]), 'I see 2 bottles, sir, the clearest on the left of the picture.'],
  ['where is my bag', seen([at('backpack', 0.1), at('suitcase', 0.9)]), 'I see a backpack on the left and a suitcase on the right of the picture, sir.'],
  ['where is my phone', seen([at('person', 0.5)]), 'I do not see a phone, sir. I see only what is in front of the camera.'],
  ['where are the scissors', seen([]), 'I do not see scissors, sir. I see only what is in front of the camera.'],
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
for (const bad of ['', 'not json', '{"answer":"seen"}', '{"answer":"seen","dark":false,"things":[{"name":"<script>","sure":"x"}]}', '{"answer":"seen","dark":false,"things":[{"name":"cup","sure":0.8,"left":0.1,"right":0.3}]}']) { const r = await ask('what do you see', bad); ok(`a broken answer: ${bad.slice(0, 40)}`, !r.success && /did not work/i.test(r.said), r.said); }
result = { timedOut: true, stdout: '' };
ok('the program hangs', /took too long/i.test((await ask('what do you see')).said));
result = {};
cameraProgram.find = () => undefined;
{ const r = await ask('what do you see'); ok('the program is not there', started === 0 && /camera program is not on this PC/i.test(r.said), r.said); }
cameraProgram.find = () => 'C:\\jarvis-camera.exe';

{
  appOpen = true;
  const r = await ask('what do you see', problem('in_use'));
  ok('the Camera app has the camera: what to say to close it', r.success && r.said === 'The Camera app is using the camera, sir. Say "close the camera", then ask me again.', r.said);
  appOpen = false;
}

console.log('\n--- 5. "Take my picture" ---');
for (const q of ['take my picture', 'take picture of mine', 'Jarvis, take a picture of me please', 'take a selfie', 'can you take my photo now', 'capture my photo', 'click a picture', 'click my picture of me', 'I want you to take my picture', 'take another photo', 'take a photo with the camera']) {
  ok(`"${q}"`, asksForPhoto(q) && !asksToLook(q) && selectPlanningToolNames(q).includes('take_photo'));
}
for (const q of ["don't take my picture", 'never take a picture of me', 'how do I take a picture', 'should I take a picture', 'remind me to take a photo', 'take a picture of my screen', 'take a screenshot', 'click the picture', 'click my picture on the page', 'who will take my picture tomorrow', 'show my pictures', 'take the picture down from the website', 'what do you see', 'take a photo of the document']) {
  ok(`not: "${q}"`, !asksForPhoto(q) && !selectPlanningToolNames(q).includes('take_photo'));
}
{
  const file = path.join(work, 'JARVIS 2026-12-28 10.26.35.jpg');
  const saved = (dark = false) => JSON.stringify({ answer: 'saved', file, width: 640, height: 480, dark });
  const photo = (says: string, q = 'take my picture') => ask(q, says, 'take_photo');
  fs.writeFileSync(file, 'a photo');
  let r = await photo(saved());
  ok('taken, saved, and where it is', r.success && r.taken === true && word === 'photo' && started === 1 && r.said === 'I took your picture, sir. It is in your Pictures folder, under JARVIS.', r.said);
  r = await photo(saved(true));
  ok('a dark one is said to be dark', /nearly black/.test(r.said), r.said);
  fs.rmSync(file);
  r = await photo(saved());
  ok('the file is not there: that is no picture', !r.success, r.said);
  r = await photo(saved(), 'summarise this page for me');
  ok('not without the owner\'s words', started === 0 && !r.success, r.said);
  r = await photo(saved(), 'what do you see');
  ok('…and not for a look', started === 0 && !r.success, r.said);
  started = 0;
  await runAsAgent({ rootTaskId: 'r', taskId: 't', agentId: 'pc', agentPath: 'PC Agent', request: 'take my picture', source: 'cli' }, () => toolRegistryV2.execute('take_photo', {}));
  ok('…and not for an agent', started === 0);
  process.env['JARVIS_CAMERA'] = 'off';
  r = await photo(saved());
  ok('JARVIS_CAMERA=off', started === 0 && r.taken === false && /switched off/.test(r.said), r.said);
  delete process.env['JARVIS_CAMERA'];
  for (const [says, want] of [[problem('no_folder'), /no Pictures folder/], [problem('not_saved'), /could not save/], [problem('in_use'), /Another program/], ['jarvis-camera check    turns the camera on\njarvis-camera look', /needs its update/]] as const) {
    r = await photo(says);
    ok(`no picture, and why: ${want}`, r.success && r.taken === false && want.test(r.said), r.said);
  }
  for (const bad of ['', '{"answer":"saved"}', '{"answer":"saved","file":"C:\\\\x.exe"}', seen([])]) {
    r = await photo(bad);
    ok(`a broken answer is no picture: ${bad.slice(0, 40)}`, !r.success && /did not work/.test(r.said) && started === 1, r.said);
  }
}

console.log('\n--- 6. No AI model ---');
ok('a photo', JSON.stringify(await offlinePlan('Jarvis, take my picture')) === '{"tool":"take_photo","args":{}}' && await offlinePlan('take my picture and send it to Ali') === undefined);
ok('the plan', JSON.stringify(await offlinePlan('Jarvis, what do you see?')) === '{"tool":"look_through_camera","args":{}}', JSON.stringify(await offlinePlan('what do you see')));
ok('step 5.2 and 5.4 too', JSON.stringify([await offlinePlan('how many people do you see'), await offlinePlan('where is my phone?')]).match(/look_through_camera/g)?.length === 2);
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
