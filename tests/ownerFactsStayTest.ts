/**
 * tests/ownerFactsStayTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A fact the owner confirmed stays. It lost 0.1 importance a day while it was
 * not used and was deleted below 1.0: "I love red", saved with 6, was gone
 * after about 50 days, without a word and without a copy. It was also labelled
 * "inferred by JARVIS", and research could replace it.
 *
 * The real memory manager and tool, without the vector service; time is moved.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-owner-facts-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { memoryManager, factOrigin } = await import('../memory/memoryManager.js');
const { memoryConfig } = await import('../config/llmconfig.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { beginTrace } = await import('../core/traceContext.js') as any;
const memoryTools = await import('../core/tools/memoryTool.js') as any;
const saveRelation = Object.values(memoryTools).find((t: any) => t?.name === 'save_relation') as any;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
await memoryManager.init();
const m = memoryManager as any;
m.vectorApiCircuitOpen = true;
const facts = () => m.db.data.longTerm as any[];
const find = (part: string) => facts().find((f) => f.fact.includes(part));
const DAY = 86_400_000;

console.log('\n=== What the owner confirmed stays ===\n--- 1. Saved with the owner\'s yes ---');
let asked = 0;
(approvalGate as any).requestApproval = async () => { asked++; return true; };
const save = (e1: string, relation: string, e2: string, request: string) => {
  beginTrace('cli', request);
  return saveRelation.execute({ entity1: e1, relation, entity2: e2 });
};
const reply = await save('User', 'LOVES', 'red', 'I love red');
const red = find('red');
ok('(setup) the owner was asked and the fact is saved', asked === 1 && !!red, `asked ${asked}: ${reply}`);
ok('it is marked as confirmed, and from the owner', red?.confirmed === true && factOrigin(red) === 'user', JSON.stringify(red));
ok('the planner reads it as "from you"', /from you\] .*red/i.test(await memoryManager.retrieveForPlanning('red', 5)), await memoryManager.retrieveForPlanning('red', 5));

console.log('\n--- 2. Age ---');
await memoryManager.rememberFact('Research "phones": the X is popular', 'agents', 6);
await memoryManager.rememberFact('A lesson about ports', 'lesson', 6);
facts().push({ id: 'old1', fact: 'User LIVES_IN Lahore', source: 'relation', timestamp: Date.now(), importance: 6, lastAccessed: Date.now(), accessCount: 0, confidence: 0.8, version: 1 });
const before = red?.importance;
let now = Date.now();
for (let month = 0; month < 14; month++) { now += 30 * DAY; await memoryManager.decayMemory(undefined, undefined, now); }
ok('after more than a year the confirmed fact is there, as important as before', !!find('red') && find('red').importance === before, JSON.stringify(find('red')));
ok('so is a relation fact saved before this change', !!find('Lahore') && find('Lahore').importance === 6, JSON.stringify(find('Lahore')));
ok('research and lessons still fade', !find('phones') && !find('ports'), facts().map((f) => f.fact).join(' | '));

console.log('\n--- 3. A full memory ---');
const max = memoryConfig.maxLongTermItems;
find('red').importance = 1.5;
for (let i = 0; i < max + 20; i++) await memoryManager.rememberFact(`Research note number ${i} about topic ${i * 7}`, 'agents', 9);
ok(`the ${max} most important facts, and the owner's among them`, facts().length === max && !!find('red') && !!find('Lahore'), `${facts().length} facts`);

console.log('\n--- 4. Who may replace it ---');
await memoryManager.rememberFact('User NOT LOVES red', 'agents', 9);
ok('research that says the opposite does not replace it', !!find('User LOVES red'), facts().filter((f) => /red\b/.test(f.fact)).map((f) => f.fact).join(' | '));
await memoryManager.rememberFact('User NOT LIVES_IN Lahore', 'lesson', 9);
ok('nor does something JARVIS concluded', !!find('User LIVES_IN Lahore'));
await memoryManager.rememberFact('User NOT LOVES red', 'relation', 6, 0.8, true);
ok('the owner can: the old one goes to the archive', !find('User LOVES red') && !!find('User NOT LOVES red') && (m.db.data.superseded ?? []).some((f: any) => /User LOVES red/.test(f.fact)));

console.log('\n--- 5. Said twice, and forgotten ---');
m.db.data.longTerm = facts().filter((f) => !/Research note/.test(f.fact)); // room again
await memoryManager.rememberFact('User likes green tea', 'agents', 4);
const first = find('green tea');
m.vectorApiCircuitOpen = false;
m.searchVector = async () => [{ text: 'User likes green tea', score: 0.97 }];
m.embed = async () => undefined;
await memoryManager.rememberFact('User likes green tea.', 'relation', 6, 0.8, true);
await new Promise((r) => setTimeout(r, 60));
const tea = facts().filter((f) => /green tea/.test(f.fact));
ok('found before by research, then confirmed by the owner: one fact, the owner\'s', tea.length === 1 && tea[0].id === first.id && tea[0].confirmed === true && factOrigin(tea[0]) === 'user', JSON.stringify(tea));
m.vectorApiCircuitOpen = true;
await memoryManager.forgetFacts({ text: 'green tea' });
ok('the owner can still have it forgotten', !find('green tea'), facts().filter((f) => /tea/.test(f.fact)).map((f) => f.fact).join());

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
