/**
 * tests/noModelAnswersTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The owner's PC, 2026-12-27: Gemini said "high demand" (503) for the main
 * model all morning, though the fast one answered, and the backup had no
 * credit (402). Every question ended in "I'm experiencing difficulty".
 *
 *   1. after two 503 the last try asks the fast model; an exact model never
 *      changes
 *   2. a tool call keeps Gemini's signature, and the backup does not get it
 *   3. which questions need no model, and which still do
 *   4. through the orchestrator with every model down: answered from memory,
 *      from the list of improvements and from the scene; a fact is still only
 *      kept after the owner's yes
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-no-model-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
Object.assign(process.env, {
  JARVIS_WORKSPACE_ROOT: root, JARVIS_DATA_ROOT: root, REDIS_URL: 'redis://127.0.0.1:1', REDIS_PORT: '1',
  JARVIS_LLM_PROVIDER: 'gemini', GEMINI_API_KEY: 'test-key-not-real', JARVIS_BRAIN_MODEL: 'brain-model', JARVIS_FAST_MODEL: 'fast-model',
});
process.chdir(root);

let passed = 0, failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== When no model answers ===\n\n--- 1. The fast model ---');
const { GroqProvider } = await import('../bridge/groqProvider.js') as any;
const sent: any[] = [];
let answer: (body: any) => { status: number; body: unknown } = () => ({ status: 503, body: { error: { message: 'high demand' } } });
const realFetch = globalThis.fetch;
globalThis.fetch = (async (_url: unknown, init: any) => {
  const body = JSON.parse(init.body); sent.push(body);
  const a = answer(body);
  return new Response(JSON.stringify(a.body), { status: a.status, headers: { 'Content-Type': 'application/json' } });
}) as typeof fetch;
const text = (content: string) => ({ status: 200, body: { choices: [{ finish_reason: 'stop', message: { content } }] } });
const busy = { status: 503, body: { error: { message: 'high demand' } } };
const provider = new GroqProvider();
const request = (n: number, extra = {}) => ({ messages: [{ role: 'user', content: `question ${n}` }], ...extra });
answer = (b) => (b.model === 'fast-model' ? text('from the fast one') : busy);
const r1 = await provider.chat(request(1)).catch((e: Error) => ({ content: `THREW ${e.message}` }));
ok('two tries of the main model, then the fast one answers', r1.content === 'from the fast one' && sent.map((b) => b.model).join() === 'brain-model,brain-model,fast-model', `${r1.content} / ${sent.map((b) => b.model).join()}`);
sent.length = 0; answer = () => busy;
const r2 = await provider.chat(request(2)).catch((e: any) => e);
ok('when that is busy too, it is still a 503', /503/.test(String(r2?.message)) && sent.length === 3, String(r2?.message));
sent.length = 0;
await provider.chat(request(3, { exactModel: true })).catch(() => undefined);
ok('an exact model never changes', sent.length === 3 && sent.every((b) => b.model === 'brain-model'), sent.map((b) => b.model).join());

console.log('\n--- 2. The signature of a tool call ---');
const signature = { google: { thought_signature: 'abc123' } };
answer = () => ({ status: 200, body: { choices: [{ finish_reason: 'tool_calls', message: { tool_calls: [{ id: 'c1', type: 'function', function: { name: 'get_open_apps', arguments: '{}' }, extra_content: signature }, { id: 'c2', type: 'function', function: { name: 'x', arguments: '{}' } }] } }] } });
const calls = (await provider.chat(request(4, { tools: [{ type: 'function', function: { name: 'get_open_apps', description: '', parameters: {} } }] }))).tool_calls;
ok('it is kept with the call, and nothing is added without one', JSON.stringify(calls[0].extra_content) === JSON.stringify(signature) && !('extra_content' in calls[1]), JSON.stringify(calls));
sent.length = 0; answer = () => text('done');
await provider.chat({ messages: [{ role: 'user', content: 'q5' }, { role: 'assistant', content: '', tool_calls: calls }, { role: 'tool', tool_call_id: 'c1', content: 'r' }] });
ok('and goes back unchanged', JSON.stringify(sent[0].messages[1].tool_calls[0].extra_content) === JSON.stringify(signature), JSON.stringify(sent[0].messages[1]));
const { OpenAICompatibleProvider } = await import('../bridge/openaiProvider.js');
const backup = new OpenAICompatibleProvider('http://127.0.0.1:1', 'k', 'm') as any;
let toBackup: any;
backup.client = { post: async (_: string, body: unknown) => { toBackup = body; return { data: { choices: [{ message: { content: 'ok' } }] } }; } };
await backup.chat({ messages: [{ role: 'assistant', content: '', tool_calls: calls }] });
ok('the backup does not get it', !JSON.stringify(toBackup).includes('abc123') && toBackup.messages[0].tool_calls[0].function.name === 'get_open_apps', JSON.stringify(toBackup));
globalThis.fetch = realFetch;

console.log('\n--- 3. What needs no model ---');
const { offlinePlan } = await import('../core/offlinePlan.js');
const { knowScene } = await import('../core/scene.js');
knowScene(() => ({ app: 'chrome', private: false, owner: 'here', fullScreen: false, appSince: null, ownerSince: null, at: Date.now() }));
const plan = async (q: string) => { const p = await offlinePlan(q); return !p ? 'none' : 'say' in p ? p.say : `${p.tool} ${JSON.stringify(p.args)}`; };
for (const [q, want] of [
  ['what should you improve', /^improvements .*list/],
  ['tell me what we should improve', /^improvements .*list/], ['what should we improve', /^improvements .*list/], ['What can we improve?', /^improvements .*list/], ['what should you improvewhat should you improve', /^improvements/],
  ['open camera', /^control_app .*"open","target":"camera"/], ['Jarvis, please open the camera.', /"target":"camera"/],
  ['open webcam', /"target":"camera"/], ['open my webcam', /"target":"camera"/], ['open the web cam', /"target":"camera"/], ['open my webcam camera', /"target":"camera"/], ['open the camera app', /"target":"camera"/],
  ['open notification', /"open","target":"notifications"/], ['show me my notifications', /"open","target":"notifications"/], ['maximize the notification bar', /"open","target":"notifications"/],
  ['close the camera', /"close","target":"camera"/], ['Ok Jarvis, close my webcam please', /"close","target":"camera"/], ['close the notification panel', /"close","target":"notifications"/], ['open the action center', /"target":"notifications"/], ['open the notifications', /"target":"notifications"/], ['open notification settings', /"target":"notification settings"/],
  ['what is my blood group?', /^search_memory .*blood group/], ['where do I live', /^search_memory/],
  ['remember that my favourite colour is blue', /^save_relation .*"FAVOURITE_COLOUR","entity2":"blue"/], ['Remember I live in Karachi.', /^save_relation .*"LIVES_IN","entity2":"Karachi"/],
  ['what am I working on', /^In front is chrome, sir/], ['can you speak first', /^speak_first .*status/], ["don't speak unless I ask", /^speak_first .*off/], ['what did I ask you today', /^I have no record of a task today/],
] as const) ok(`"${q}"`, want.test(await plan(q)), await plan(q));
for (const q of [
  'write a poem about my brother', 'open notepad', 'remember that my favourite colour is blue, answer y. Do the same with your real one', 'remember to call Ali', 'write that proposal down',
  "don't open the camera", 'open the camera and send the picture to Ali', 'open the camera shop page', 'why did you open the camera', 'close the camera shop page', "don't close the camera", 'turn off notifications', 'open the notification from Ali',
  'you may speak first', 'forget my favourite colour', 'delete my files',
]) ok(`"${q}" still needs one, or changes nothing`, /^none$|^speak_first .*status/.test(await plan(q)), await plan(q));

console.log('\n--- 4. Every model is down ---');
const { registerAllTools } = await import('../core/tools/index.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { approvalGate } = await import('../security/approvalGate.js');
registerAllTools();
await memoryManager.init();
(memoryManager as any).searchVector = async () => [];
const down = () => Object.assign(new Error('Request failed with status code 402'), { status: 402 });
modelRouter.chat = async () => { throw down(); };
modelRouter.streamChat = async function* () { throw down(); } as any;
let yes = false; const askedOwner: any[] = [];
(approvalGate as any).requestApproval = async (r: any) => { askedOwner.push(r); return yes; };
const spoken: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
const say = async (q: string) => { spoken.length = 0; await orchestrator.process(q, 'cli'); return spoken.join(' | '); };
const facts = () => memoryManager.getLongTermFacts(100).map((f: any) => f.fact).join(' | ');
let s = await say('what is my blood group');
ok('not known is said, not "difficulty"', /found nothing about that in my memory/i.test(s) && !/difficulty/.test(s), s);
s = await say('what should you improve');
ok('what to improve', /Nothing fails often enough/.test(s), s);
s = await say('what am I working on');
ok('what is in front', /In front is chrome/.test(s), s);
s = await say('remember that my favourite colour is blue');
ok('a fact is asked about, and a no keeps nothing', askedOwner.length === 1 && !facts().includes('blue'), `${askedOwner.length} ${facts()} / ${s}`);
yes = true;
await say('remember that my favourite colour is green');
s = await say('what is my favourite colour');
ok('after a yes it is kept and said', facts().includes('green') && /green/.test(s), `${facts()} / ${s}`);
s = await say('explain quantum physics to me');
ok('anything else still says that no model answers', /difficulty reaching/.test(s), s);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
