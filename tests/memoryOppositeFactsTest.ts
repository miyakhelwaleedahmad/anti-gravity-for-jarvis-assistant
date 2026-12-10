/**
 * tests/memoryOppositeFactsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Opposite facts: the newest is kept, the older is archived, never lost
 * (memory/memoryManager.ts, owner-approved 2026-12-10).
 *
 * On the owner's PC the vector store held a stale "User IS_NOT Vegetarian" and
 * refused "User IS_A Vegetarian" as its near-duplicate. The fact list replaced
 * an opposite fact by deleting it, so its history was lost, and a pair stored
 * before the 2026-12-06 fix stayed contradictory.
 *
 *   1. factPolarity.ts negative() agrees with tests/fixtures/fact-polarity.json
 *      (the same examples tests/python/test_vector_polarity.py checks)
 *   2. a correction: the new fact is kept; the old one is moved to the
 *      superseded archive with when and by which fact, not deleted
 *   3. at start, an opposite pair already stored: the newest is kept, the
 *      older archived; same-polarity and unrelated facts are untouched; an
 *      outside fact (research) never replaces one the owner said; history is
 *      kept across restarts and not archived twice
 *   4. the vector store: an entry that says the opposite of a current fact, or
 *      that is an archived fact, is removed from the index; document chunks
 *      ("doc:" ids), current facts and unrelated entries are kept; facts are
 *      never touched by this
 *
 * The vector service is a stand-in; no vault is configured.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-opposite-facts-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
process.chdir(workspace);
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const { MemoryManager } = await import('../memory/memoryManager.js');
const { negative } = await import('../memory/factPolarity.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const dbFile = path.join(workspace, 'memory', 'jarvis_memory.json');

type Entry = { text: string; fact_id: string | null };
/** A fresh MemoryManager on a stand-in vector service; `entries` is what the index holds. */
async function start(entries: Entry[] = []) {
  const mm: any = new MemoryManager();
  const deletes: string[] = [];
  mm.vectorRequest = async (action: string, payload: any) => {
    if (action === 'health') return { status: 'ready' };
    if (action === 'entries') return { entries };
    if (action === 'delete') { deletes.push(payload.text); return { deleted: true, remaining: 0 }; }
    if (action === 'search') return { results: [] };
    if (action === 'stats') return { count: entries.length };
    return {};
  };
  await mm.init();
  return { mm, deletes };
}
const fact = (id: string, text: string, daysAgo: number, origin?: string) => ({
  id, fact: text, source: 'conversation', timestamp: Date.now() - daysAgo * 86_400_000,
  importance: 6, lastAccessed: Date.now(), accessCount: 0, confidence: 0.8, version: 1, ...(origin ? { origin } : {}),
});

console.log('\n=== Opposite facts: newest kept, older archived ===\n');

// 1. The shared examples.
{
  const cases = JSON.parse(fs.readFileSync(path.join(repo, 'tests', 'fixtures', 'fact-polarity.json'), 'utf8')).cases as [string, boolean][];
  const wrong = cases.filter(([t, want]) => negative(t) !== want).map(([t]) => t);
  ok(`1. factPolarity.ts agrees with the shared examples (${cases.length})`, wrong.length === 0, wrong.join('; '));
}

// 2. A correction archives the old fact.
{
  fs.writeFileSync(dbFile, JSON.stringify({ shortTerm: [], longTerm: [], sessionId: 's1', sessionSummary: null }));
  const { mm, deletes } = await start();
  await mm.rememberFact('User IS_NOT Vegetarian', 'conversation', 6);
  const oldId = mm.db.data.longTerm.find((f: any) => f.fact === 'User IS_NOT Vegetarian')?.id;
  await sleep(20);
  await mm.rememberFact('User IS_A Vegetarian', 'conversation', 6);
  await sleep(80);
  const facts = mm.db.data.longTerm.map((f: any) => f.fact);
  ok('2. the new fact is kept, the old one is not current', facts.includes('User IS_A Vegetarian') && !facts.includes('User IS_NOT Vegetarian'), facts.join(' | '));
  const archived = (mm.db.data.superseded ?? []) as any[];
  const a = archived.find((f) => f.fact === 'User IS_NOT Vegetarian');
  ok('2. the old fact is in the superseded archive, not deleted', !!a && a.id === oldId, JSON.stringify(archived).slice(0, 160));
  const newId = mm.db.data.longTerm.find((f: any) => f.fact === 'User IS_A Vegetarian')?.id;
  ok('2. the archive says when and by which fact', !!a && typeof a.supersededAt === 'number' && a.supersededBy === newId && /opposite/i.test(String(a.reason)), JSON.stringify(a ?? {}).slice(0, 200));
  ok('2. the old fact is removed from the search index', deletes.includes('User IS_NOT Vegetarian'));
  await mm.flush?.();
}

// 3. An opposite pair already stored.
{
  fs.writeFileSync(dbFile, JSON.stringify({
    shortTerm: [], sessionId: 's2', sessionSummary: null,
    longTerm: [
      fact('1-old', 'User IS_NOT Vegetarian', 10),
      fact('2-new', 'User IS_A Vegetarian', 2),
      fact('3-dup-a', 'User LIKES coffee', 5),
      fact('4-other', 'I never drink tea', 4),
      fact('5-owner', 'User IS_NOT a football fan', 9, 'user'),
      fact('6-web', 'User IS_A football fan', 1, 'external'),
    ],
  }));
  const { mm } = await start();
  const ids = mm.db.data.longTerm.map((f: any) => f.id).sort();
  ok('3. the newest of an opposite pair is kept, the older is not current', ids.includes('2-new') && !ids.includes('1-old'), ids.join(','));
  const archived = (mm.db.data.superseded ?? []) as any[];
  ok('3. the older one is archived, superseded by the newest', archived.some((f) => f.id === '1-old' && f.supersededBy === '2-new'), JSON.stringify(archived).slice(0, 160));
  ok('3. unrelated facts are untouched', ids.includes('3-dup-a') && ids.includes('4-other'));
  ok('3. an outside fact never replaces one the owner said: both stay', ids.includes('5-owner') && ids.includes('6-web') && !archived.some((f) => f.id === '5-owner' || f.id === '6-web'));
  await mm.flush?.();
  const onDisk = JSON.parse(fs.readFileSync(dbFile, 'utf8'));
  ok('3. the archive is saved in the same memory file (no new database)', Array.isArray(onDisk.superseded) && onDisk.superseded.some((f: any) => f.id === '1-old'));

  const again = await start();
  const archived2 = (again.mm.db.data.superseded ?? []) as any[];
  ok('3. after a restart the history is still there, archived once', archived2.filter((f) => f.id === '1-old').length === 1 && again.mm.db.data.longTerm.some((f: any) => f.id === '2-new'), String(archived2.length));
  await again.mm.flush?.();
}

// 4. The vector store.
{
  fs.writeFileSync(dbFile, JSON.stringify({
    shortTerm: [], sessionId: 's3', sessionSummary: null,
    longTerm: [fact('2-new', 'User IS_A Vegetarian', 2), fact('3-dup-a', 'User LIKES coffee', 5)],
    superseded: [{ ...fact('9-gone', 'User DOES_NOT_LIKE coffee', 30), supersededAt: Date.now() - 1000, supersededBy: '3-dup-a', reason: 'opposite of a newer fact' }],
  }));
  const entries: Entry[] = [
    { text: 'User IS_NOT Vegetarian', fact_id: null },
    { text: 'User IS_A Vegetarian', fact_id: '2-new' },
    { text: 'User LIKES coffee', fact_id: '3-dup-a' },
    { text: 'User DOES_NOT_LIKE coffee', fact_id: '9-gone' },
    { text: 'Vegetarian meals are not served on Mondays at the canteen, see the attached menu.', fact_id: 'doc:abc123def456:0' },
    // A document chunk that happens to say the opposite of a fact: documents are never touched.
    { text: 'The user is not vegetarian.', fact_id: 'doc:abc123def456:1' },
    { text: 'Research (2026-10-10) "find the best repo"', fact_id: null },
  ];
  const { mm, deletes } = await start(entries);
  const cleaned = typeof mm.removeStaleOppositeVectors === 'function' ? await mm.removeStaleOppositeVectors() : undefined;
  ok('4. the clean-up exists and reports what it removed', !!cleaned && typeof cleaned.removed === 'number', JSON.stringify(cleaned));
  ok('4. a stale opposite of a current fact is removed from the index', deletes.includes('User IS_NOT Vegetarian'), deletes.join(' | '));
  ok('4. an archived fact is removed from the index', deletes.includes('User DOES_NOT_LIKE coffee'));
  ok('4. current facts, document chunks and unrelated entries are kept', !deletes.includes('User IS_A Vegetarian') && !deletes.includes('User LIKES coffee') && !deletes.some((d) => d.startsWith('Vegetarian meals')) && !deletes.includes('The user is not vegetarian.') && !deletes.some((d) => d.startsWith('Research')), deletes.join(' | '));
  ok('4. no fact is touched by the clean-up', mm.db.data.longTerm.length === 2 && (mm.db.data.superseded ?? []).length === 1);
  await mm.flush?.();
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
