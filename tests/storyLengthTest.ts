/**
 * tests/storyLengthTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A story, poem or joke is told at the length asked for, and spoken up to that
 * length; every other reply keeps the 3-sentence spoken limit.
 *
 * On the owner's PC (2026-12-01) "tell me a story about the moon" was spoken
 * for three sentences, then "I have printed the full details to the console,
 * sir." The owner wants a full story, a small story, … as asked.
 * The model is a stand-in here.
 *
 *   1. the length is read from the request: short, full, "in 10 sentences",
 *      none (medium); a joke is short; not a story: none
 *   2. the model is told the length, and to write plain spoken sentences
 *   3. "a full story": all 12 sentences are spoken, no console note
 *   4. "a short story": spoken up to its limit
 *   5. not a story: still 3 sentences and the console note
 *   6. "in 10 sentences" with "Mr." in one: all 10 still spoken
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-story-length-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { CONSOLE_NOTE } = await import('../core/spokenText.js');
const creative: any = await import('../core/creativeRequest.js').catch(() => ({}));

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

console.log('\n=== A story is told at the length asked for ===\n');

const lengthOf = (s: string) => (typeof creative.creativeLength === 'function' ? creative.creativeLength(s) : undefined);
let l = lengthOf('tell me a short story about the moon');
ok('1. "a short story": short', l?.kind === 'short', JSON.stringify(l));
l = lengthOf('tell me a full story about the moon');
ok('1. "a full story": full', l?.kind === 'full', JSON.stringify(l));
l = lengthOf('tell me a story about the moon in 10 sentences');
ok('1. "in 10 sentences": 10', l?.kind === 'sentences' && l?.sentences === 10, JSON.stringify(l));
l = lengthOf('tell me a story about the moon');
ok('1. no length said: medium', l?.kind === 'medium', JSON.stringify(l));
l = lengthOf('tell me a joke');
ok('1. a joke: short', l?.kind === 'short', JSON.stringify(l));
ok('1. not a story: none', lengthOf('what is the capital of france') === null, JSON.stringify(lengthOf('what is the capital of france')));
// Every count from 1 to 40, in digits or words (review finding on PR #22).
for (const [s, n] of [['tell me a story in thirteen sentences', 13], ['tell me a story in twenty-five sentences', 25], ['tell me a story in twenty five sentences', 25], ['write a poem in forty lines', 40], ['tell me a story in seventeen sentences', 17], ['tell me a story in 3 sentences', 3]] as const) {
  l = lengthOf(s);
  ok(`1a. "${s}": ${n}`, l?.kind === 'sentences' && l?.sentences === n, JSON.stringify([l?.kind, l?.sentences]));
}
// A length word in the subject is not a length (review finding on PR #22).
for (const s of ['tell me a story about a little girl', 'write a poem about a big storm', 'tell me a story about a long journey', 'tell me a story about a small town']) {
  l = lengthOf(s);
  ok(`1b. "${s}": medium`, l?.kind === 'medium', JSON.stringify(l?.kind));
}
// …but a length word next to the story, or said of it, still is.
for (const [s, kind] of [['tell me a short funny story about a dog', 'short'], ['tell me a long bedtime story', 'full'], ['tell me a story about a dog and keep it short', 'short'], ['tell me a story about the sea, a long one', 'full'], ['tell me the whole story of the moon landing', 'full']] as const) {
  l = lengthOf(s);
  ok(`1c. "${s}": ${kind}`, l?.kind === kind, JSON.stringify(l?.kind));
}

// A stand-in model that answers with N numbered sentences and records what it was told.
const sentences = (n: number) => Array.from({ length: n }, (_, i) => `Sentence number ${i + 1} of the answer.`).join(' ');
let answerLength = 12;
let answerText: string | null = null;
let told: string[] = [];
modelRouter.chat = async (req: any) => {
  told = (req.messages ?? []).filter((m: any) => m.role === 'system').map((m: any) => String(m.content));
  return { content: answerText ?? sentences(answerLength) } as any;
};
modelRouter.streamChat = async function* () { yield answerText ?? sentences(answerLength); } as any;

const spoken: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
async function say(input: string, n: number): Promise<string> {
  spoken.length = 0; answerLength = n;
  await orchestrator.process(input, 'voice');
  return spoken.join(' | ');
}

let reply = await say('tell me a full story about the moon', 12);
ok('2. the model is told the length', told.some((t) => /length/i.test(t) && /story/i.test(t)), told.find((t) => /length/i.test(t)) ?? 'no length instruction');
ok('2. …and to write plain spoken sentences', told.some((t) => /no title|headings|read aloud/i.test(t)));
ok('3. a full story: all 12 sentences spoken', /Sentence number 12 /.test(reply) && !reply.includes(CONSOLE_NOTE), reply.slice(-120));

reply = await say('tell me a short story about the moon', 12);
const n = (reply.match(/Sentence number/g) ?? []).length;
ok('4. a short story: more than 3, fewer than 12 spoken', n > 3 && n < 12, `${n} spoken`);

reply = await say('what is the capital of france', 6);
const m = (reply.match(/Sentence number/g) ?? []).length;
ok('5. not a story: 3 sentences and the console note', m === 3 && reply.includes(CONSOLE_NOTE), `${m} spoken`);

// The spoken count splits at every ". ", so "Mr. Moon" counts as two. A story
// of exactly the 10 sentences asked for is still spoken to the end; this is
// why the spoken limit is the count asked for + 2 (review finding on PR #22).
answerText = 'Mr. Moon woke up early. ' + sentences(9);
reply = await say('tell me a story about the moon in 10 sentences', 0);
answerText = null;
ok('6. "in 10 sentences", one with "Mr.": all 10 spoken, no console note', /Sentence number 9 /.test(reply) && !reply.includes(CONSOLE_NOTE), reply.slice(-120));

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
