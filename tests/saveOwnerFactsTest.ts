/**
 * tests/saveOwnerFactsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PC runs 2026-12-24: "I love red", "I live in Lahore" and "my favourite
 * colour is blue" were understood and not saved. The planner is offered a few
 * tools for each request, and save_relation only for words such as "remember",
 * so the model answered "my memory-write tool isn't available". And asked back
 * for a missing word ("Tell me the object and I'll save it to memory right
 * away"), JARVIS said "I didn't change anything, sir. I only checked what is
 * there.": the promise was read as a claim that something was done.
 *
 *   1. a lasting fact the owner states: save_relation is offered, and what was
 *      offered before still is
 *   2. other sentences: it is not
 *   3. a short answer to JARVIS's own question about what to remember
 *   4. a promise that waits for the owner's answer is not a completion claim;
 *      the claims caught before still are
 *   5. the whole way: the reply is said, the fact is asked about, and only a
 *      "yes" stores it; memory that is not ready yet stops nothing
 *
 * The model and the approval answer are stand-ins; speech is captured, not
 * played. The tool choice, honesty check, save_relation and memory are real.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-owner-facts-')));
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
const { orchestrator } = await import('../core/orchestrator.js');
{ const { worldState } = await import('../core/worldState.js'); (worldState as any).refresh = async () => {}; }
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
const { claimsAction, claimsCompletion, gatherEvidence, honestSummary } = await import('../core/actionHonesty.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { agentStateMachine } = await import('../core/agentStateMachine.js');
registerAllTools();
await memoryManager.init();

const offered = (input: string, history: { role: string; content: string }[] = []): string[] =>
  (selectPlanningToolNames as any)(input, false, history);
const saves = (tools: string[]) => tools.includes('save_relation');

console.log('\n=== What the owner says about himself or herself can be saved ===\n');

console.log('--- 1. A lasting fact: save_relation is offered ---');
for (const words of [
  // As heard on the owner's PC.
  'I love red', 'I love red I love in I live in Lahore my favourite', 'my favourite colour is blue I just said after that',
  'I live in Lahore', 'I love radish', "I don't like tea", 'I really hate tea', 'I prefer dark mode', 'I am a vegetarian', "I'm a software engineer",
  "I'm not a vegetarian anymore", "I'm allergic to nuts", 'I am from Pakistan', 'I work at a bank', 'I was born in 1998', 'I speak Urdu',
  'I have two cats', 'my name is Ali', "my brother's name is Hamza", 'my birthday is on 5 May', 'My favorite food is biryani.',
  'well, I love cricket', 'ok jarvis, I live in Lahore', "it's cold today and I love winter",
]) ok(`1. "${words}"`, saves(offered(words)), offered(words).join(', '));
{
  const before = ['list_capabilities', 'web_search', 'get_system_info'];
  const now = offered('I love red');
  ok('1. the tools offered before still are', before.every((t) => now.includes(t)), now.join(', '));
  const many = offered('I love chrome, search the web for a new browser window, press the key, click the mouse, read the file and check the weather');
  ok('1. kept within the limit of eight', saves(many) && many.length <= 8, many.join(', '));
  ok('1. a story preference still goes to memory_brain', offered('I like funny stories')[0] === 'memory_brain', offered('I like funny stories').join(', '));
}

console.log('\n--- 2. Other sentences: it is not ---');
for (const words of [
  'I love this song', 'I love you Jarvis', 'I like it', 'I like the second one', 'I like what you did', 'I want to open chrome', "I'd like a coffee",
  'I need the weather', 'I am asking you to close notepad', "I'm tired", 'I am a bit tired', 'I have a problem with my pc', 'open chrome', 'what do i like',
  'do I love red?', 'who loves red', 'my computer is slow', 'my password is hunter2', 'is my name Ali?', 'red', 'you live in my pc', 'play I love rock and roll on youtube',
]) ok(`2. "${words}"`, !saves(offered(words)), offered(words).join(', '));

console.log('\n--- 3. A short answer to JARVIS\'s question ---');
{
  const asked = (content: string, tags?: string[]) => [{ role: 'user', content: 'remember that i love' }, { role: 'assistant', content, ...(tags ? { tags } : {}) }];
  const PC = 'Sir, the sentence trails off — I\'ve noted that you love… something, but the object is missing. May I ask what it is you love? Once you fill in the blank, I\'ll commit it to memory at once.';
  const PC2 = 'The sentence got cut off, sir — "I love…?" Tell me the object and I\'ll save it to memory right away.';
  for (const words of ['red', 'the colour red', "it's radish", 'yes', 'yes please']) ok(`3. "${words}"`, saves(offered(words, asked(PC))), offered(words, asked(PC)).join(', '));
  ok('3. after the other wording', saves(offered('radish', asked(PC2))));
  ok('3. the answer is already in the history', saves(offered('radish', [...asked(PC2), { role: 'user', content: 'radish' }])));
  ok('3. not when the last reply did not ask', !saves(offered('red', asked('I saved that in memory, sir.'))));
  ok('3. not after a question about something else', !saves(offered('red', asked('Which colour should the button have, sir?'))));
  ok('3. not when the question is older than the last reply', !saves(offered('red', [...asked(PC), { role: 'user', content: 'what time is it' }, { role: 'assistant', content: 'It is nine, sir.' }])));
  for (const words of ['open chrome', 'what time is it', 'no', 'never mind', 'close the window']) ok(`3. not for "${words}"`, !saves(offered(words, asked(PC))), offered(words, asked(PC)).join(', '));
}

console.log('\n--- 4. A promise that waits for an answer ---');
for (const [reply, claims] of [
  ['The sentence got cut off, sir — "I love…?" Tell me the object and I\'ll save it to memory right away.', false],
  ["Once you tell me the name, I'll save it, sir.", false],
  ["If you give me the folder, I will move it there, sir.", false],
  ["I'll save it as soon as you tell me the name, sir.", false],
  ["Just say which one, and I’ll open it, sir.", false],
  ["I'll run it if you confirm, sir.", false],
  // Still claims: nothing is asked for.
  ["Give me a second and I'll close the tab, sir.", true],
  ["Say no more, I'll delete the file right away.", true],
  ["Tell me more later; I'll close Chrome.", true],
  ["Let me know if you need more, I'll start the server.", true],
  ["I'll delete it when you go, sir.", true],
  ["I'll save it to memory right away, sir.", true],
  ['I have saved it, sir. Tell me if you need more.', true],
  ["Tell me when you are ready. I'll start the server.", true],
  ["If you need anything else, let me know, I'm starting the server now.", true],
  ["If you look at the screen, I'll start it now, sir.", true],
  ["Tell me the port later, I'll start the server now, sir.", true],
  ['Once you asked, I saved it to memory, sir.', true],
  ["Tell me the name and I'll save it, and I have closed the window, sir.", true],
  ["I've saved it, and once you tell me the name, I'll save that too, sir.", true],
] as const) ok(`4. claimsCompletion("${reply.slice(0, 60)}") is ${claims}`, claimsCompletion(reply) === claims);
ok('4. the same for a request with the verb', !claimsAction("Tell me the name and I'll save it, sir.", 'save') && claimsAction("I'll save it, sir.", 'save'));
ok('4. nothing ran: not "I only checked what is there"', !/checked/.test(honestSummary(gatherEvidence([]))) && !claimsCompletion(honestSummary(gatherEvidence([]))), honestSummary(gatherEvidence([])));
{
  const read = { tool: 'list_capabilities', status: 'done', acted: false, result: 'listed' };
  ok('4. a step that only read: as before', honestSummary(gatherEvidence([read])) === "I didn't change anything, sir. I only checked what is there.");
}

console.log('\n--- 5. The whole way ---');
{
  let next: { text?: string; save?: Record<string, string> } = {};
  let sentTools: string[] = [];
  modelRouter.chat = async (req: any) => {
    if (req.tools !== undefined) sentTools = (req.tools as any[]).map((t) => t.function?.name ?? t.name);
    const n = next; next = {};
    if (n.save && sentTools.includes('save_relation')) {
      return { content: '', tool_calls: [{ id: 'call_0', type: 'function', function: { name: 'save_relation', arguments: JSON.stringify(n.save) } }] } as any;
    }
    return { content: n.text ?? "My memory-write tool isn't available, sir." } as any;
  };
  modelRouter.streamChat = async function* () { yield 'Saved, sir.'; } as any;
  const questions: string[] = [];
  let answer = true;
  (approvalGate as any).requestApproval = async (q: any) => { questions.push(typeof q === 'string' ? q : String(q?.target ?? '')); return answer; };
  const spoken: string[] = [];
  const { nodeBridge } = await import('../bridge/nodeBridge.js');
  installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
  const say = async (input: string, reply: typeof next): Promise<string> => {
    agentStateMachine.reset();
    spoken.length = 0; next = reply;
    await orchestrator.process(input, 'voice').catch((e: Error) => spoken.push(`THROWN: ${e.message}`));
    await sleep(300);
    return spoken.join(' | ');
  };
  const facts = async () => (await memoryManager.searchFacts('user loves red radish blue', 20)).map((f) => f.fact);

  const cut = await say('remember that I love', { text: 'The sentence got cut off, sir. Tell me the object and I\'ll save it to memory right away.' });
  ok('5. JARVIS asks for the missing word', /tell me the object/i.test(cut) && !/didn't change/i.test(cut), cut);
  await say('radish', { save: { entity1: 'User', relation: 'LOVES', entity2: 'Radish' } });
  ok('5. the one-word answer can be saved', questions.some((q) => /User LOVES Radish/.test(q)) && (await facts()).includes('User LOVES Radish'), questions.join(' | ') || `offered: ${sentTools.join(', ')}`);
  await say('I love red', { save: { entity1: 'User', relation: 'LOVES', entity2: 'Red' } });
  ok('5. "I love red" is asked about and saved', questions.some((q) => /User LOVES Red/.test(q)) && (await facts()).includes('User LOVES Red'), questions.join(' | '));
  {
    const { agentMemory } = await import('../memory/agentMemory.js');
    const real = agentMemory.getConversationHistory;
    let reads = 0;
    (agentMemory as any).getConversationHistory = (limit?: number) => {
      if (++reads === 1) throw new Error('[Memory] Not initialized. Call init() first.');
      return real.call(agentMemory, limit);
    };
    const r = await say('tell me about the printing press', { text: 'It spread printed books across Europe, sir.' });
    (agentMemory as any).getConversationHistory = real;
    ok('5. a request is answered when memory gets ready only while it is planned', reads > 1 && /printed books/.test(r), r);
  }
  answer = false;
  const no = await say('my favourite colour is blue', { save: { entity1: 'User', relation: 'FAVOURITE_COLOUR', entity2: 'Blue' } });
  ok('5. without a yes nothing is saved', questions.some((q) => /Blue/.test(q)) && !(await facts()).some((f) => /Blue/.test(f)), no);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
