/**
 * tests/factChangeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A changed fact is kept in the long-term fact list (memory/memoryManager.ts).
 *
 * On the owner's PC (2026-12-06) "remember that I am not vegetarian" was kept
 * by save_relation as "User IS_NOT Vegeta". The fact list then dropped a new
 * fact as a duplicate when the search index found an old one more than 95 %
 * similar, and "User IS vegetarian" is that similar to "User IS_NOT
 * vegetarian": the newer fact was removed and the old one kept. The polarity
 * check (memory/factPolarity.ts) did not read "IS_NOT" either.
 *
 *   1. The polarity: "not", "n't", "never", "dislike", IS_NOT, DOES_NOT_LIKE.
 *   2. IS_NOT → IS: the new fact is kept, the old one replaced (and removed
 *      from the search index); IS → IS_NOT the same.
 *   3. "don't like" → "like", said in conversation: the same.
 *   4. A near-duplicate said the same way round is still merged, as before.
 *   5. An outside fact (research) never replaces one the owner said.
 *   6. Unrelated facts with "not" are both kept.
 *   7. A very similar fact said the other way round is not merged away.
 *
 * The search index is a stand-in; no vault is configured.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-fact-change-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
process.chdir(workspace);

const { memoryManager } = await import('../memory/memoryManager.js');
const { negative, sameSubjectOpposite } = await import('../memory/factPolarity.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

await memoryManager.init();
memoryManager.getLongTermFacts(10_000).length = 0;
(memoryManager as any).db.data.longTerm = [];

// The search index: answers with the most similar stored fact, as the real one
// does for near-identical wording; deletes are recorded.
const indexDeletes: string[] = [];
let similarTo: { text: string; score: number } | undefined;
(memoryManager as any).vectorRequest = async (action: string, payload: any) => {
  if (action === 'delete') { indexDeletes.push(payload.text); return { remaining: 0 }; }
  if (action === 'search') return { results: similarTo ? [similarTo] : [] };
  return {};
};
const facts = () => memoryManager.getLongTermFacts(10_000).map((f) => f.fact).sort();
const has = (f: string) => facts().includes(f);
async function remember(fact: string, source: string, similar?: string): Promise<void> {
  similarTo = similar ? { text: similar, score: 0.97 } : undefined;
  await memoryManager.rememberFact(fact, source, 6);
  await sleep(60);   // the background duplicate check
}

console.log('\n=== A changed fact is kept in the long-term fact list ===\n');

// 1. The polarity.
ok('1. "I am not vegetarian" is negative', negative('I am not vegetarian'));
ok('1. "I don\'t like spicy food" is negative', negative("I don't like spicy food"));
ok('1. "User IS_NOT vegetarian" is negative (save_relation)', negative('User IS_NOT vegetarian'));
ok('1. "User DOES_NOT_LIKE coffee" is negative', negative('User DOES_NOT_LIKE coffee'));
ok('1. "User IS vegetarian" is not', !negative('User IS vegetarian'));
ok('1. IS_NOT / IS on the same subject are opposite', sameSubjectOpposite('User IS_NOT vegetarian', 'User IS vegetarian'));
ok('1. different subjects are not', !sameSubjectOpposite('User IS_NOT vegetarian', 'User IS tired'));

// 2. IS_NOT → IS (the owner's case), then back.
await remember('User IS_NOT vegetarian', 'relation');
await remember('User IS vegetarian', 'relation', 'User IS_NOT vegetarian');
ok('2. IS_NOT → IS: the new fact is kept', has('User IS vegetarian'), JSON.stringify(facts()));
ok('2. …and the old one is gone from the fact list', !has('User IS_NOT vegetarian'), JSON.stringify(facts()));
ok('2. …and from the search index', indexDeletes.includes('User IS_NOT vegetarian'), JSON.stringify(indexDeletes));
await remember('User IS_NOT vegetarian', 'relation', 'User IS vegetarian');
ok('2. back again (IS → IS_NOT): only the newest is kept, once', facts().filter((f) => f === 'User IS_NOT vegetarian').length === 1 && !has('User IS vegetarian'), JSON.stringify(facts()));

// 3. Said in conversation.
await remember("I don't like spicy food", 'conversation');
await remember('I like spicy food', 'conversation', "I don't like spicy food");
ok('3. "don\'t like" → "like": the new fact is kept, the old one replaced', has('I like spicy food') && !has("I don't like spicy food"), JSON.stringify(facts()));

// 4. A near-duplicate the same way round: merged as before (the newer copy is dropped).
const before4 = facts().length;
await remember('The owner prefers tea over coffee', 'conversation');
await remember('The owner prefers tea over coffee.', 'conversation', 'The owner prefers tea over coffee');
ok('4. a near-duplicate said the same way round is still merged', facts().length === before4 + 1 && has('The owner prefers tea over coffee'), JSON.stringify(facts()));

// 5. An outside fact never replaces the owner's.
await remember('I am not a morning person', 'conversation');
await remember('I am a morning person', 'research', 'I am not a morning person');
ok('5. research saying the opposite does not replace what the owner said', has('I am not a morning person'), JSON.stringify(facts()));

// 6. Unrelated facts with "not".
await remember('The garage printer is not on the network', 'conversation');
await remember('The kitchen window faces the garden', 'conversation');
ok('6. unrelated facts are both kept', has('The garage printer is not on the network') && has('The kitchen window faces the garden'), JSON.stringify(facts()));

// 7. The owner's PC: speech recognition heard "Vegeta". The next fact is not the same subject
// by its words, so nothing is replaced, but the search index finds it very similar: it must not
// be dropped as a duplicate of a fact said the other way round.
await remember('User IS_NOT Vegeta', 'relation');
await remember('User IS vegetarian', 'relation', 'User IS_NOT Vegeta');
ok('7. "IS_NOT Vegeta" then "IS vegetarian": the new fact is kept, not merged away', has('User IS vegetarian'), JSON.stringify(facts()));

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
