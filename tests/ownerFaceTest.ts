/**
 * tests/ownerFaceTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Camera eyes, step 5.5 (docs/implementation/JARVIS_CAMERA_PLAN.md): the
 * owner's face.
 *
 *   1. which sentences are about it; "who am I" stays a question for the memory until a face is known
 *   2. learning: only after the owner's yes, which "trust" does not answer
 *   3. what JARVIS says, and that a problem is said in plain words
 *   4. only the owner's own words; the switch; an old camera program
 *   5. it is never an approval: nothing in security/ asks for it
 *   6. without an AI model, through the real orchestrator
 *   7. with one that would rather talk: the camera is used all the same (owner's PC,
 *      2026-12-28: "do you know me" was answered from memory, without a look)
 * The program itself is a stand-in; it has its own tests in interface/camera.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-face-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
process.env['JARVIS_OBSIDIAN_VAULT'] = '';
process.env['LOCALAPPDATA'] = path.join(work, 'local');
delete process.env['JARVIS_CAMERA'];
// JARVIS offers the camera on Windows only.
(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
const { faceQuestion, ownerFace } = await import('../core/faceWords.js');
const { asksToLook } = await import('../core/cameraWords.js');
const { offlinePlan } = await import('../core/offlinePlan.js');
const { cameraProgram } = await import('../core/tools/cameraTool.js');
const { faceCue } = await import('../core/tools/faceTool.js');
const { approvalGate } = await import('../security/approvalGate.js');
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

// The stand-in keeps and deletes a file, as the program does.
const file = ownerFace.file()!;
const know = (yes: boolean) => { fs.mkdirSync(path.dirname(file), { recursive: true }); if (yes) fs.writeFileSync(file, 'numbers'); else fs.rmSync(file, { force: true }); };
const questions: Array<Record<string, unknown>> = [];
let yes = true;
(approvalGate as unknown as Record<string, unknown>)['requestApproval'] = async (r: Record<string, unknown>) => { questions.push(r); return yes; };
let words: string[] = [];
/** What was said, and whether the camera was still off then. */
const cues: Array<{ text: string; before: boolean }> = [];
faceCue.waitMs = 0;
faceCue.say = async (text) => { cues.push({ text, before: words.length === 0 }); };
let answer = '';
let result: Record<string, unknown> = {};
cameraProgram.find = () => 'C:\\jarvis-camera.exe';
cameraProgram.appOpen = async () => false;
cameraProgram.run = async (_program, w) => {
  words.push(w);
  if (answer.includes('"learned"')) know(true);
  if (answer.includes('"forgotten"')) know(false);
  return { stdout: `${answer}\n`, stderr: '', exitCode: 0, cancelled: false, timedOut: false, ...result } as never;
};
const learned = (again = false) => JSON.stringify({ answer: 'learned', faces: 12, again });
const forgotten = (had = true) => JSON.stringify({ answer: 'forgotten', had });
const who = (owner: string, faces = 1, like = 0.71234, dark = false) => JSON.stringify({ answer: 'who', dark, faces, owner, like });
const problem = (kind: string) => JSON.stringify({ answer: 'problem', kind, why: 'the program\'s own words' });
const ask = async (request: string, says: string) => {
  words = []; questions.length = 0; cues.length = 0; answer = says;
  beginTrace('voice', request);
  try {
    const r = await toolRegistryV2.execute('owner_face', {});
    let out: Record<string, unknown> = {};
    try { out = JSON.parse(r.output); } catch { /* plain text */ }
    return { said: String(out['message'] ?? out['error'] ?? r.output), success: r.success, out };
  } finally { endTrace(); }
};

console.log('\n=== The owner\'s face ===\n');
console.log('--- 1. Which sentences ---');
const only = (q: string) => JSON.stringify(selectPlanningToolNames(q)) === '["owner_face"]';
for (const known of [false, true]) {
  know(known);
  for (const [want, sentences] of Object.entries({
    learn: ['learn my face', 'Jarvis, learn my face please', 'remember my face', 'can you memorise my face', 'save my face', 'register my face now', 'learn to recognise me', 'remember how I look', 'learn my face again'],
    forget: ['forget my face', 'delete my face', 'Jarvis, forget how I look', 'please remove my face data'],
    who: ['do you recognise me', 'do you recognize me?', 'can you recognise my face', 'do you know my face', 'is it me', 'who do you see', "who's in front of you", 'who is there in front of you'],
  })) for (const q of sentences) ok(`${want}: "${q}"`, faceQuestion(q) === want && only(q), `${known ? 'known' : 'not known'} ${faceQuestion(q)} ${selectPlanningToolNames(q)}`);
  for (const q of ['who am I', 'Who am I, Jarvis?', 'do you know me', 'do you know who I am', 'who is in front of the camera']) {
    ok(`"${q}" is ${known ? 'for the camera' : 'not about the face yet'}`, faceQuestion(q) === (known ? 'who' : undefined) && only(q) === known);
  }
}
for (const q of ["don't learn my face", 'never forget my face', 'how do I learn my face', 'what is wrong with my face', 'forget my face cream reminder', 'delete my face.jpg', 'delete my facebook page', 'learn my facebook password', 'open facebook', 'remember my face is round', 'unlock with my face', 'who am I talking to', 'who am I meeting tomorrow', 'who is this', 'who is the prime minister', 'do you know my name', 'do you recognise this song', 'forget my face and shut down the pc', 'recognise this', 'what do you see', 'is it me or is it hot', 'save my file']) {
  ok(`not: "${q}"`, faceQuestion(q) === undefined && !selectPlanningToolNames(q).includes('owner_face'));
}
know(false);
ok('a look stays a look', asksToLook('who is in front of the camera') && selectPlanningToolNames('who is in front of the camera').includes('look_through_camera'));

console.log('\n--- 2. Learning needs a yes ---');
yes = false;
let r = await ask('learn my face', learned());
ok('after a no the camera stays off and nobody is told to look', !cues.length && r.success && r.said === 'Then I do not learn your face, sir.' && !words.length && !ownerFace.known(), r.said);
yes = true;
process.env['JARVIS_LEVEL2_POLICY'] = 'trust';
r = await ask('learn my face', learned());
const q = questions[0]!;
ok('after the yes JARVIS says to look, before the camera goes on', cues.length === 1 && cues[0]!.before && /^Look at the camera now, sir/.test(cues[0]!.text), JSON.stringify(cues));
ok('asked once, also with "trust"', questions.length === 1 && words.join() === 'learn');
ok('the question is a real one', q['risk'] === 2 && q['tool'] === 'owner_face', JSON.stringify(q['action']));
ok('… and says it all: camera, numbers, no picture', /^The camera is on for about ten seconds.*I keep numbers and no picture\.$/.test(String(q['expectedEffect'])) && q['target'] === 'this PC only', String(q['expectedEffect']));
delete process.env['JARVIS_LEVEL2_POLICY'];
ok('learned', r.success && ownerFace.known() && /^I know your face now, sir\. .*no picture.*never unlocks anything/.test(r.said), r.said);
r = await ask('learn my face again', learned(true));
ok('a new one replaces the old one, and that is asked', /in place of the face I know now/.test(String(questions[0]?.['target'])) && /^I know your face anew, sir\./.test(r.said), r.said);
r = await ask('do you recognise me', who('yes'));
ok('no question and no word before a look at the face', !questions.length && !cues.length && words.join() === 'who');
r = await ask('forget my face', forgotten());
ok('forgotten at once', !questions.length && words.join() === 'forget' && r.said === 'I forgot your face, sir. What I had kept is deleted.' && !ownerFace.known(), r.said);
r = await ask('forget my face', forgotten(false));
ok('nothing to forget', r.said === 'I had not learned your face, sir. There is nothing to forget.', r.said);

console.log('\n--- 3. What JARVIS says ---');
for (const [says, want] of [
  [who('yes'), 'It is you, sir.'],
  [who('yes', 2), 'It is you, sir, and somebody I do not know.'],
  [who('yes', 3), 'It is you, sir, and other people I do not know.'],
  [who('unsure', 1, 0.4), 'It may be you, sir, but I am not sure. Look straight at the camera, with light on your face.'],
  [who('no', 1, 0.1), 'I see somebody I do not know, sir.'],
  [who('no', 2, 0.1), 'I see more than one person, sir, and I know none of them.'],
  [who('no', 0, 0), 'I see no face, sir. Look at the camera and ask me again.'],
  [who('no', 0, 0, true), 'The picture is nearly black, sir. Is something in front of the camera?'],
  [problem('not_learned'), 'I do not know your face yet, sir. Say "learn my face" when you sit in front of the camera.'],
  [problem('in_use'), 'Another program is using the camera, sir, or my own camera screen is on. Close it and ask me again.'],
] as const) {
  r = await ask('do you recognise me', says);
  ok(want, r.success && r.said === want, r.said);
}
r = await ask('is it me', who('yes'));
ok('how alike is kept for finding the right limit', r.out['like'] === 0.71 && r.out['owner'] === 'yes');
for (const kind of ['no_face', 'two_faces', 'too_far', 'dark', 'not_one_person', 'not_saved', 'no_folder', 'unreadable']) {
  r = await ask('learn my face', problem(kind));
  ok(kind, r.success && /sir/.test(r.said) && !/program's own words/.test(r.said) && r.out['did'] === undefined, r.said);
}
for (const bad of ['', 'nonsense', '{"answer":"who"}', who('maybe'), who('yes', -1), who('yes', 1, 7), problem('failed'), problem('something new')]) {
  r = await ask('do you recognise me', bad);
  ok(`not understood: ${bad.slice(0, 50) || 'nothing'}`, !r.success && /The camera did not work, sir\./.test(r.said) && words.length === 1, `${words.length} ${r.said}`);
}
r = await ask('learn my face', 'jarvis-camera check    turns the camera on');
ok('an older program', r.success && /older than this/.test(r.said), r.said);

console.log('\n--- 4. Only the owner\'s own words ---');
r = await ask('summarise this page for me', learned());
ok('not for something else', !r.success && !words.length && !questions.length, r.said);
words = [];
await runAsAgent({ rootTaskId: 'r', taskId: 't', agentId: 'pc', agentPath: 'PC Agent', request: 'learn my face', source: 'cli' }, () => toolRegistryV2.execute('owner_face', {}));
ok('not for an agent', !words.length);
process.env['JARVIS_CAMERA'] = 'off';
r = await ask('learn my face', learned());
ok('switched off: no camera and no question', r.success && /switched off/.test(r.said) && !words.length && !questions.length, r.said);
know(true);
r = await ask('forget my face', forgotten());
ok('… but it can still be forgotten', /^I forgot your face/.test(r.said) && !ownerFace.known(), r.said);
delete process.env['JARVIS_CAMERA'];

console.log('\n--- 5. Never an approval ---');
{
  const root = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Z]:)/i, '$1')), '..');
  const text = fs.readdirSync(path.join(root, 'security')).filter((f) => f.endsWith('.ts')).map((f) => fs.readFileSync(path.join(root, 'security', f), 'utf8')).join('\n');
  ok('nothing in security/ knows about faces', text.length > 1000 && !/owner_face|faceTool|faceWords|ownerFace/.test(text));
}

console.log('\n--- 6. No AI model ---');
for (const s of ['learn my face', 'do you recognise me', 'forget my face']) ok(`"${s}"`, JSON.stringify(await offlinePlan(s)) === '{"tool":"owner_face","args":{}}');
ok('not more than was asked', await offlinePlan('forget my face and shut down the pc') === undefined);
ok('not again for a plan that is made anew', await offlinePlan('learn my face\n\n[SYSTEM NOTE: owner_face failed]') === undefined);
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
  for (const [say, says, want] of [
    ['remember my face', learned(), /I know your face now, sir\./], ['who am I', who('yes'), /^It is you, sir\.$/], ['forget my face', forgotten(), /I forgot your face, sir\./],
  ] as const) {
    spoken.length = 0; answer = says; words = [];
    const log = console.log; const err = console.error; const warn = console.warn;
    console.log = console.error = console.warn = () => {};
    try { await orchestrator.process(say, 'cli'); } finally { console.log = log; console.error = err; console.warn = warn; }
    ok(`"${say}", spoken: ${want}`, want.test(spoken.join(' ')) && words.length === 1, `${words}; ${JSON.stringify(spoken)}`);
  }

  console.log('\n--- 7. A model that would rather talk ---');
  let asked = 0;
  const talk = 'I know you, sir. Your favourite colour is green.';
  modelRouter.chat = async () => { asked++; return { content: talk } as never; };
  modelRouter.streamChat = async function* () { asked++; yield talk; } as never;
  know(true);
  for (const [say, says, want, word] of [
    ['do you know me', who('yes'), /^It is you, sir\.$/, 'who'],
    ['do you recognise me', who('no'), /^I see somebody I do not know, sir\.$/, 'who'],
    ['Jarvis, take my picture', problem('not_saved'), /^I could not save the picture, sir\./, 'photo'],
    ['what do you see', JSON.stringify({ answer: 'seen', dark: false, things: [] }), /^I see nothing I can name, sir\./, 'look'],
    ['do you know my name', '', /favourite colour is green/, ''],
  ] as const) {
    spoken.length = 0; answer = says; words = []; asked = 0;
    const log = console.log; const err = console.error; const warn = console.warn;
    console.log = console.error = console.warn = () => {};
    try { await orchestrator.process(say, 'cli'); } finally { console.log = log; console.error = err; console.warn = warn; }
    ok(`"${say}": ${word ? 'the camera, and no model is asked' : 'the model, as before'}`, want.test(spoken.join(' ')) && words.join() === word && (asked === 0) === !!word, `${words}; ${asked} asked; ${JSON.stringify(spoken)}`);
  }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
fs.rmSync(work, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
