/**
 * tests/betterMemoryTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 7 of the self-aware plan: the rules of memory/factRules.ts in the
 * memory JARVIS uses. A new home replaces the old one, which stays as history
 * with its times; what is asked for comes first; nothing fitting is "not
 * known"; forgetting also reaches the history.
 *
 * The search index (vector service) is a stand-in.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-better-memory-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['REDIS_URL'] = 'redis://127.0.0.1:1';
process.env['REDIS_PORT'] = '1';
const vault = path.join(root, 'vault');
fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
process.env['JARVIS_OBSIDIAN_VAULT'] = vault;
process.chdir(root);

const { memoryManager } = await import('../memory/memoryManager.js');
const { searchMemoryTool } = await import('../core/tools/memoryTool.js');
const { describeMemoryResult } = await import('../core/replyText.js') as any;

let passed = 0, failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

await memoryManager.init();
const mm = memoryManager as any;
let near: Array<{ text: string; score: number }> = [];
mm.vectorRequest = async (action: string) => (action === 'delete' ? { remaining: 0 } : { results: [], entries: [] });
mm.searchVector = async () => near;
const all = () => memoryManager.getLongTermFacts(1000).map((f: any) => f.fact);
const say = (fact: string, confirmed = true) => memoryManager.rememberFact(fact, 'relation', 6, undefined, confirmed);
const search = async (query: string) => String(await searchMemoryTool.execute({ query } as any, undefined as any));

console.log('\n=== Better memory ===\n');

await say('User LIVES_IN Lahore');
await say('User LIKES Cricket');
await say('User LIVES_IN Karachi');
ok('a new home replaces the old one', all().includes('User LIVES_IN Karachi') && !all().includes('User LIVES_IN Lahore'), all().join(' | '));
const notes = (dir = vault): string[] => fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? notes(path.join(dir, e.name)) : e.name.endsWith('.md') ? [fs.readFileSync(path.join(dir, e.name), 'utf8')] : []));
const kept = (word: string) => notes().filter((n) => /jarvis_kind: "?memory/.test(n) && n.includes(`User LIVES_IN ${word}`) && !n.includes('replaces [['));
await new Promise((r) => setTimeout(r, 500));
ok('its copy in Obsidian: the old home is marked superseded', kept('Lahore').length === 1 && /status: "?superseded/.test(kept('Lahore')[0]!), kept('Lahore').join('\n---\n').slice(0, 500));
ok('other facts stay', all().includes('User LIKES Cricket'));
const past = memoryManager.pastFacts('where did I live before');
ok('the old home is kept with its times', past.length === 1 && past[0]!.fact === 'User LIVES_IN Lahore' && past[0]!.from <= past[0]!.until && past[0]!.until <= Date.now(), JSON.stringify(past));
ok('the archive says why', mm.db.data.superseded[0].reason === 'a newer home', mm.db.data.superseded[0].reason);
await say('User LIKES Tea');
ok('a second thing one likes replaces nothing', all().includes('User LIKES Cricket') && all().includes('User LIKES Tea'));
await memoryManager.rememberFact('User LIVES_IN Paris', 'agents', 5);
ok('something from the web does not replace what the owner confirmed', all().includes('User LIVES_IN Karachi'));
await memoryManager.forgetFacts({ text: 'Paris' });

for (let i = 0; i < 12; i++) await memoryManager.searchFacts('cricket');
mm.queryCache.clear();
near = [{ text: 'User LIKES Cricket', score: 0.2 }, { text: 'User LIVES_IN Karachi', score: 0.6 }];
const plan = await memoryManager.retrieveForPlanning('where do I live', 5);
ok('what is asked for is there, a fact used often but not asked for is not', /Karachi/.test(plan) && !/Cricket/.test(plan), plan);

near = [{ text: 'User LIKES Cricket', score: 0.15 }];
ok('nothing fits: the planner gets nothing', await memoryManager.retrieveForPlanning('what is my blood group', 5) === '');
const unknown = await search('what is my blood group');
ok('nothing fits: the tool says so and tells not to guess', /^No relevant facts found in memory/.test(unknown) && /do not guess/i.test(unknown), unknown);
ok('nothing fits: JARVIS says it found nothing', /found nothing/i.test(describeMemoryResult(unknown) ?? ''), String(describeMemoryResult(unknown)));

near = [];
const both = await search('where did I live before');
ok('the tool says what is true now and what was before, with times', /^1\. .*Karachi$/m.test(both) && /^2\. .*before: known from \d{4}-\d\d-\d\d until \d{4}-\d\d-\d\d\] User LIVES_IN Lahore$/m.test(both), both);
console.log(`  (said: ${describeMemoryResult(both)})`);
ok('spoken: the present fact, and the earlier one as earlier', /In my memory, sir: you live in Karachi; until \d{4}-\d\d-\d\d: you live in Lahore\./.test(describeMemoryResult(both)), String(describeMemoryResult(both)));

const nowOnly = await search('where do I live');
ok('asked about now, only the present is given', /Karachi/.test(nowOnly) && !/Lahore/.test(nowOnly), nowOnly);

const gone: any = await memoryManager.forgetFacts({ text: 'Lahore' });
ok('forgetting reaches what was true before', gone.removed?.length === 1 && memoryManager.pastFacts('where did I live before').length === 0 && !JSON.stringify(mm.db.data).includes('Lahore'), JSON.stringify(gone));

const { forgetMemoryTool } = await import('../core/tools/memoryTool.js');
const forget = async (fact: string) => JSON.parse(String(await forgetMemoryTool.execute({ fact } as any, undefined as any)));
await say('User FAVOURITE_COLOUR blue');
await say('User LIKES Green tea');
await say('User LIKES Mint tea');
const colour = await forget('my favourite colour');
ok('"forget my favourite colour" finds it as it is kept', colour.success && colour.removed.length === 1 && !all().some((f) => /blue/.test(f)), JSON.stringify(colour));
const home = await forget('that I live in Karachi');
ok('"forget that I live in Karachi" too', home.success && !all().some((f) => /Karachi/.test(f)), JSON.stringify(home));
const two = await forget('that I like the tea');
ok('two facts fit: nothing is removed, and it asks which', !two.success && /Which|which one/.test(two.error) && all().filter((f) => /tea/.test(f)).length === 2, JSON.stringify(two));
const none = await forget('my shoe size');
ok('nothing fits: nothing is removed', !none.success && /Nothing in memory/.test(none.error), JSON.stringify(none));

const t = Date.now();
mm.db.data.longTerm.push(...Array.from({ length: 500 }, (_, i) => ({ id: `n${i}`, fact: `Note ${i} about subject number ${i * 7} and some more words here`, source: 'agents', timestamp: t, importance: 5, lastAccessed: t, accessCount: 0, confidence: 0.8, version: 1 })));
const started = performance.now();
await memoryManager.searchFacts('which note is about chess openings', 5);
ok('500 facts are searched quickly', performance.now() - started < 200, `${Math.round(performance.now() - started)} ms`);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
