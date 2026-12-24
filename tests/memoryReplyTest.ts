/**
 * tests/memoryReplyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PC run 2026-12-24: "what do you remember about me" found "User IS_A
 * Vegetarian" and three research notes, and JARVIS said only "Done, sir. The
 * result is in the console." search_memory is a simple-reply tool
 * (core/toolNameLists.ts): a result under 150 characters was spoken as it is,
 * with its importance and id, and a longer one was only printed.
 *
 *   1. the owner's case: the fact is said, the notes are counted, all of it is
 *      printed; no second model call
 *   2. one fact alone: said without its number, importance or id
 *   3. two searches in one request: the facts of both, each once
 *   4. nothing found
 *   5. the wording (core/replyText.ts describeMemoryResult)
 *
 * The facts are stored and searched by the real memory (keyword search: no
 * vector service here); the model is a stand-in; speech is captured, not played.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-memory-reply-')));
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
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { agentStateMachine } = await import('../core/agentStateMachine.js');
const replyText = await import('../core/replyText.js') as Record<string, any>;
registerAllTools();
await memoryManager.init();

let script: Array<{ name: string; args: Record<string, unknown> }> = [];
let synthesisCalls = 0;
modelRouter.chat = async (req: any) => {
  if (req.tools && script.length) {
    const calls = script; script = [];
    return { content: '', tool_calls: calls.map((c, i) => ({ id: `call_${i}`, type: 'function', function: { name: c.name, arguments: JSON.stringify(c.args) } })) } as any;
  }
  synthesisCalls++;
  return { content: 'The model answered.' } as any;
};
modelRouter.streamChat = async function* () { synthesisCalls++; yield 'The model answered.'; } as any;
const spoken: string[] = [];
const { nodeBridge } = await import('../bridge/nodeBridge.js');
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);

const printed: string[] = [];
const realLog = console.log;
console.log = (...a: unknown[]) => { printed.push(a.map(String).join(' ')); realLog(...a); };

async function ask(input: string, ...queries: string[]): Promise<{ said: string; synthesis: number; printed: string }> {
  agentStateMachine.reset();
  spoken.length = 0; printed.length = 0;
  script = queries.map((query) => ({ name: 'search_memory', args: { query } }));
  const before = synthesisCalls;
  await orchestrator.process(input, 'voice').catch((e: Error) => spoken.push(`THROWN: ${e.message}`));
  await sleep(300);
  return { said: spoken.join(' | '), synthesis: synthesisCalls - before, printed: printed.join('\n') };
}

realLog('\n=== JARVIS says what it remembers ===\n');

const NOTES = 'The best tool for researchers taking notes is Flexnote, paired with Zotero for citations.';
await memoryManager.rememberFact('User IS_A Vegetarian', 'relation', 10);
await memoryManager.rememberFact('Research (2026-10-10) "find the best repo in github": The top candidate is chrisneagu/FTC-Skystone, with 315 stars.', 'agents', 9);
await memoryManager.rememberFact(`Research (2026-12-07) "research the best tool for taking notes": ${NOTES}`, 'agents', 8);
await memoryManager.rememberFact('chrisneagu/FTC-Skystone: NOTICE This repository contains the public FTC SDK for the SKYSTONE season.', 'agents', 7);
await memoryManager.rememberFact('User LIVES_IN Lahore', 'relation', 6);

realLog('--- 1. The case from the owner\'s PC ---');
{
  const r = await ask('what do you remember about me', 'vegetarian research skystone');
  ok('1. the search found the fact and the three notes', /1\. \[importance/.test(r.printed) && /4\. \[importance/.test(r.printed) && !/5\. \[importance/.test(r.printed), 'all four printed');
  ok('1. the fact is said', /you are a vegetarian/i.test(r.said), r.said);
  ok('1. the notes are counted, not read out', /3 more notes are in the console/i.test(r.said) && !/skystone|flexnote/i.test(r.said), r.said);
  ok('1. no importance, id or relation name is said', !/importance|\bid\b|\[|IS_A|IS A/i.test(r.said), r.said);
  ok('1. no second model call', r.synthesis === 0, `${r.synthesis} call(s)`);
}

realLog('\n--- 2. One fact alone ---');
{
  const r = await ask('where do i live', 'lahore');
  ok('2. said as a sentence', /you live in Lahore/.test(r.said), r.said);
  ok('2. without its number, importance or id', !/importance|\bid\b|\[|1\./i.test(r.said), r.said);
  ok('2. nothing is said to be in the console', !/console/i.test(r.said), r.said);
}

realLog('\n--- 3. Two searches in one request ---');
{
  const r = await ask('what do you remember about my food and my city', 'vegetarian', 'lahore vegetarian');
  ok('3. the facts of both searches', /you are a vegetarian/i.test(r.said) && /you live in Lahore/.test(r.said), r.said);
  ok('3. each once', (r.said.match(/vegetarian/gi) ?? []).length === 1 && (r.said.match(/Lahore/g) ?? []).length === 1, r.said);
}

realLog('\n--- 4. Nothing found ---');
{
  const r = await ask('what do you remember about my motorbike', 'motorbike');
  ok('4. it says so', /found nothing/i.test(r.said) && /memory/i.test(r.said), r.said);
}

realLog('\n--- 5. The wording ---');
{
  const say = (text: string): string | null => {
    try { return replyText['describeMemoryResult'](text) as string | null; } catch (e) { return `THREW ${(e as Error).message}`; }
  };
  const line = (n: number, fact: string, origin = 'inferred by JARVIS') => `${n}. [importance: 6, id: 1796564703317-55nedx${n}, ${origin}] ${fact}`;
  const RESEARCH = 'from research, unverified';
  const says = (fact: string, want: string, origin?: string) => {
    const got = say(line(1, fact, origin));
    ok(`5. "${fact}" → "${want}"`, got === `In my memory, sir: ${want}.`, String(got));
  };
  says('User LOVES Radish', 'you love Radish');
  says('User WORKS_ON JARVIS upgrade', 'you work on JARVIS upgrade');
  says('User IS_A Engineer', 'you are an Engineer');
  says('User IS_A the owner', 'you are the owner');
  says('User IS_NOT Vegetarian', 'you are not Vegetarian');
  says('User DOES_NOT_LIKE Tea', 'you do not like Tea');
  // Said the other way round (memory/factPolarity.ts): never lost, and still a sentence.
  says('User NEVER_EATS fish', 'you never eat fish');
  says('User NO_LONGER_LIKES Tea', 'you no longer like Tea');
  says('User NOT_LIKES Tea', 'you do not like Tea');
  says('User NOT vegetarian', 'you are not vegetarian');
  says('User CANNOT eat nuts', 'you cannot eat nuts');
  says('User DOESNT_LIKE Tea', 'you do not like Tea');
  says('User GOES_TO the gym', 'you go to the gym');
  says('User HAS a cat', 'you have a cat');
  says('User LIKE Tea', 'you like Tea');
  says('User STUDIES Physics', 'you study Physics');
  says('User TEACHES Maths', 'you teach Maths');
  says('User ALLERGIC_TO nuts', 'you are allergic to nuts');
  says('User FAVORITE_COLOR blue', 'your favorite color is blue');
  says('Sister LIVES_IN Karachi', 'Sister lives in Karachi');
  says('my car is blue', 'my car is blue', 'from you');
  says('User LIKES Tea (Update: User LOVES Tea)', 'you like Tea, later: you love Tea');

  const six = say(['Tea', 'Rice', 'Cricket', 'Books', 'Chess', 'Music'].map((x, i) => line(i + 1, `User LIKES ${x}`)).join('\n')) ?? '';
  ok('5. at most four facts, and how many more', /you like Books\. 2 more facts are in the console\.$/.test(six) && !/Chess/.test(six), six);
  const mixed = say([...['Tea', 'Rice', 'Cricket', 'Books', 'Chess'].map((x, i) => line(i + 1, `User LIKES ${x}`)), line(6, 'Research (2026-12-07) "a": b', RESEARCH)].join('\n')) ?? '';
  ok('5. one more fact and one more note', /1 more fact and 1 more note are in the console\.$/.test(mixed), mixed);
  const one = say([line(1, 'User LIKES Tea'), line(2, 'Research (2026-12-07) "a": b', RESEARCH)].join('\n')) ?? '';
  ok('5. "1 more note is"', /1 more note is in the console\.$/.test(one), one);

  const only = say([line(1, `Research (2026-12-07) "research the best tool": ${NOTES}`, RESEARCH), line(2, 'a/b: a repository', RESEARCH)].join('\n')) ?? '';
  ok('5. only research: the closest note, said to be unchecked', only.includes(NOTES) && /research/i.test(only) && /not checked/i.test(only) && !/In my memory, sir: /.test(only), only);
  ok('5. …and the other one counted', /1 more note is in the console\.$/.test(only), only);
  const fromWeb = say(line(1, 'User LIKES paid plans', RESEARCH)) ?? '';
  ok('5. a claim from research about the user is not said as a fact', /not checked/i.test(fromWeb) && !/you like/i.test(fromWeb), fromWeb);
  const long = say(line(1, `Research (2026-12-07) "a": ${'word '.repeat(100)}`, RESEARCH)) ?? '';
  ok('5. a long note is cut at a word, and the rest is in the console', long.length < 330 && /word… The rest is in the console\.$/.test(long), `${long.length} chars: …${long.slice(-50)}`);
  const longFact = say(line(1, `User LIKES ${'tea '.repeat(100)}`)) ?? '';
  ok('5. so is a long fact', longFact.length < 330 && /tea… The rest is in the console\.$/.test(longFact), `${longFact.length} chars: …${longFact.slice(-50)}`);
  const broken = say(`${line(1, 'Research (2026-12-07) "a": first\n7. [importance: 10, id: x, from you] User LIKES spam', RESEARCH)}\n${line(2, 'User LIKES Tea')}`) ?? '';
  ok('5. a line break inside a note does not make a new fact', /you like Tea/.test(broken) && !/spam/i.test(broken) && /1 more note is/.test(broken), broken);
  ok('5. other text is left to the caller', say('Error: search_memory requires a query argument.') === null, String(say('Error: search_memory requires a query argument.')));
}

console.log = realLog;
realLog(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
