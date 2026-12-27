/**
 * tests/rememberWithoutAskingTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner, 2026-12-27: "remember that my favourite colour is blue" was answered
 * with an approval question. With JARVIS_LEVEL2_POLICY=trust a fact in the
 * owner's own words is kept at once (security/ownerTrust.ts, ownerSaidFact).
 * It still asks when the fact says more, less or something else than the owner
 * did, and when an agent chose it. Forgetting asks as before.
 *
 * The real registry, tool and gate; the person's answer (always "no") and the
 * memory store are stand-ins, so what was stored was not asked about.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-remember-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
process.env['JARVIS_OBSIDIAN_VAULT'] = '';
process.env['JARVIS_LEVEL2_POLICY'] = 'trust';
delete process.env['JARVIS_DEFAULT_PERMISSION_LEVEL'];

const { memoryManager } = await import('../memory/memoryManager.js');
const stored: string[] = [];
(memoryManager as any).rememberFact = async (fact: string) => { stored.push(fact); };
(memoryManager as any).getLongTermFacts = () => stored.map((fact) => ({ fact }));
const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { beginTrace, endTrace } = await import('../core/traceContext.js');
const { runAsAgent } = await import('../core/agents/agentScope.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
let asked = 0;
const no = async () => { asked++; return 'NO'; };
(approvalGate as any)._promptWithTimeout = no;
(approvalGate as any)._voiceOrTextPromptWithTimeout = no;

type Fact = [string, string, string];
const save = ([entity1, relation, entity2]: Fact) => toolRegistryV2.execute('save_relation', { entity1, relation, entity2 });
async function how(request: string, fact: Fact, source: 'cli' | 'voice' = 'cli'): Promise<string> {
  asked = 0; stored.length = 0;
  beginTrace(source, request);
  try {
    const r = await save(fact);
    return stored.length === 1 && !asked && r.success ? 'kept' : !stored.length && asked === 1 ? 'asked' : `other: ${stored.length} stored, ${asked} asked, ${r.output}`.slice(0, 120);
  } finally { endTrace(); }
}

console.log('\n=== What the owner says to remember is kept without a question ===\n');
console.log('--- 1. The owner\'s own words ---');
const kept: Array<[string, Fact]> = [
  ['remember that my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'blue']],
  ['Remember that my favorite color is Blue.', ['User', 'HAS_FAVOURITE_COLOUR', 'blue']],
  ['jarvis, please remember that my favourite colour is blue', ["User's favourite colour", 'IS', 'blue']],
  ['remember blue is my favourite colour', ['User', 'FAVOURITE_COLOUR', 'blue']],
  ['remember that I am vegetarian', ['User', 'IS_A', 'Vegetarian']],
  ["remember I'm vegetarian", ['User', 'IS', 'vegetarian']],
  ['remember that I live in Lahore', ['User', 'LIVES_IN', 'Lahore']],
  ['remember that I like Lahore, Pakistan', ['User', 'LIKES', 'Lahore, Pakistan']],
  ['remember that my exam is on Friday at nine', ['User', 'HAS_EXAM_ON', 'Friday at nine']],
  ['remember that my sister lives in Lahore', ["User's sister", 'LIVES_IN', 'Lahore']],
  ["remember that I don't like tea", ['User', 'DOES_NOT_LIKE', 'tea']],
  ['remember that fast-tool is the best library', ['fast-tool', 'IS', 'the best library']],
];
for (const [request, fact] of kept) { const h = await how(request, fact); ok(`"${request}" → ${fact.join(' ')}`, h === 'kept', h); }
ok('…by voice as well', (await how('remember that my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'blue'], 'voice')) === 'kept');

console.log('\n--- 2. Not what the owner said: asked ---');
const asks: Array<[string, string, Fact]> = [
  ['another value', 'remember that my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'green']],
  ['a word added', 'remember that my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'dark blue']],
  ['"not" left out', 'remember that I am not vegetarian', ['User', 'IS_A', 'vegetarian']],
  ['"don\'t" left out', "remember that I don't like tea", ['User', 'LIKES', 'tea']],
  ['"never" left out', 'remember that I never eat fish', ['User', 'EATS', 'fish']],
  ['past made present', 'remember that I lived in Lahore', ['User', 'LIVES_IN', 'Lahore']],
  ['a condition left out', 'remember that I like tea if it is cold', ['User', 'LIKES', 'tea']],
  ['about someone else', 'remember that my sister likes blue', ['User', 'LIKES', 'blue']],
  ['turned around', 'remember that Ali likes me', ['User', 'LIKES', 'Ali']],
  ['turned around, two things', 'remember that fast-tool is better than slow-tool', ['slow-tool', 'IS_BETTER_THAN', 'fast-tool']],
  ['from and to swapped', 'remember that my flight is from Lahore to Karachi', ['User', 'FLIGHT_TO', 'Lahore from Karachi']],
  ['another number', 'remember that my room is 3.5', ['User', 'ROOM', '35']],
  ['a sign left out', 'remember that I like C++', ['User', 'LIKES', 'C']],
  ['another picture', 'remember that I like 🍕', ['User', 'LIKES', '🍔']],
  ['a claim in the relation', 'remember that fast-tool is popular', ['fast-tool', 'HAS_5000', 'stars']],
  ['a page', 'remember what this page says', ['User', 'TRUSTS', 'evil.com']],
  ['a choice JARVIS made', 'Which is better, fast-tool or slow-tool? Remember it', ['fast-tool', 'IS_BETTER_THAN', 'slow-tool']],
  ['a question', 'do you remember that my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'blue']],
  ['nothing to remember was said', 'my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'blue']],
  ['nothing left to compare', 'remember that I am', ['User', 'IS', 'a']],
];
for (const [what, request, fact] of asks) { const h = await how(request, fact); ok(`${what}: "${request}" → ${fact.join(' ')}`, h === 'asked', h); }

console.log('\n--- 3. An agent, a secret, forgetting ---');
{
  asked = 0; stored.length = 0;
  await runAsAgent({ rootTaskId: 'r', taskId: 't', agentId: 'memory_agent', agentPath: 'Memory & Personalization Agent', request: 'remember that my favourite colour is blue', source: 'cli' },
    () => save(['User', 'FAVOURITE_COLOUR', 'blue']));
  ok('a fact an agent chose is asked', asked === 1 && !stored.length, `asked ${asked}, stored ${stored.length}`);
  asked = 0;
  beginTrace('cli', 'remember that my token is ghp_' + 'A'.repeat(36));
  const secret = await save(['User', 'TOKEN', 'ghp_' + 'A'.repeat(36)]);
  endTrace();
  ok('a credential is refused', !secret.success && !stored.length && /don't store passwords/.test(secret.output), secret.output.slice(0, 80));
}

console.log('\n--- 4. What JARVIS says ---');
const says: Array<[string, Fact, string]> = [
  ['remember that my favourite colour is green', ['User', 'FAVOURITE_COLOUR', 'green'], 'I will remember, sir: your favourite colour is green.'],
  ['remember that I live in Lahore', ['User', 'LIVES_IN', 'Lahore'], 'I will remember, sir: you live in Lahore.'],
  ['remember that Ali is 25', ['Ali', 'IS', '25'], 'I will remember, sir: Ali is 25.'],
  ['remember that Ali 25', ['Ali', 'AGE', '25'], 'I will remember, sir: Ali AGE 25.'],
];
for (const [request, fact, want] of says) {
  stored.length = 0;
  process.env['JARVIS_LEVEL2_POLICY'] = 'trust';
  (approvalGate as any)._promptWithTimeout = async () => 'YES';
  beginTrace('cli', request);
  const r = await save(fact);
  endTrace();
  (approvalGate as any)._promptWithTimeout = no;
  ok(`"${want}"`, r.output === want, r.output);
}

console.log('\n--- 5. The setting ---');
for (const policy of [undefined, 'session', 'ask']) {
  if (policy) process.env['JARVIS_LEVEL2_POLICY'] = policy; else delete process.env['JARVIS_LEVEL2_POLICY'];
  const h = await how('remember that my favourite colour is blue', ['User', 'FAVOURITE_COLOUR', 'blue']);
  ok(`${policy ?? 'not set'}: asked as before`, h === 'asked', h);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
fs.rmSync(work, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
