/**
 * tests/factPolarityLikesTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "likes" / "does not like" on the same subject are opposites
 * (memory/factPolarity.ts, owner-approved 2026-12-10).
 *
 * "like" is a stop word, but "likes" and "liked" were read as part of what a
 * fact is about. So "User DOES_NOT_LIKE football" (about: user, football) and
 * "User LIKES football" (about: user, likes, football) only shared 2 of 3
 * words, below the 0.8 needed, and both stayed as current facts.
 *
 *   1. LIKES / DOES_NOT_LIKE, likes / doesn't like, liked / never liked on the
 *      same subject are opposites, both ways round
 *   2. different subjects, or the same way round, are not; a longer subject
 *      ("football matches on TV") is not the same as "football"
 *   3. the fact list: a correction keeps the new fact and moves the old one
 *      to the superseded archive (nothing deleted)
 *   4. at start, a LIKES / DOES_NOT_LIKE pair already stored: the newest is
 *      kept, the older archived
 *   5. the second brain (a disposable vault): the old note is kept, marked
 *      superseded and linked to the new one; its note id is unchanged
 *
 * The vector service is a stand-in; no vault is configured.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-polarity-likes-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
process.chdir(workspace);

const { MemoryManager } = await import('../memory/memoryManager.js');
const { sameSubjectOpposite } = await import('../memory/factPolarity.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const dbFile = path.join(workspace, 'memory', 'jarvis_memory.json');

async function start() {
  const mm: any = new MemoryManager();
  mm.vectorRequest = async (action: string) => {
    if (action === 'health') return { status: 'ready' };
    if (action === 'entries') return { entries: [] };
    if (action === 'delete') return { deleted: true, remaining: 0 };
    if (action === 'search') return { results: [] };
    return {};
  };
  await mm.init();
  return mm;
}
const fact = (id: string, text: string, daysAgo: number) => ({
  id, fact: text, source: 'relation', timestamp: Date.now() - daysAgo * 86_400_000,
  importance: 6, lastAccessed: Date.now(), accessCount: 0, confidence: 0.8, version: 1,
});

console.log('\n=== "likes" / "does not like" are opposites ===\n');

// 1. Opposites.
for (const [a, b] of [
  ['User DOES_NOT_LIKE football', 'User LIKES football'],
  ['User LIKES football', 'User DOES_NOT_LIKE football'],
  ["The owner doesn't like jazz", 'The owner likes jazz'],
  ['The owner never liked cricket', 'The owner liked cricket'],
]) ok(`1. "${a}" / "${b}" are opposites`, sameSubjectOpposite(a, b));

// 2. Not opposites.
ok('2. different subjects are not', !sameSubjectOpposite('User DOES_NOT_LIKE football', 'User LIKES cricket'));
ok('2. the same way round is not', !sameSubjectOpposite('User LIKES football', 'User LIKES football'));
ok('2. a longer subject is not the same subject', !sameSubjectOpposite('User DOES_NOT_LIKE football matches on television', 'User LIKES football'));

// 3. A correction in the fact list.
{
  const mm = await start();
  await mm.rememberFact('User DOES_NOT_LIKE football', 'relation', 6);
  await sleep(60);
  await mm.rememberFact('User LIKES football', 'relation', 6);
  await sleep(60);
  const current = mm.getLongTermFacts(10_000).map((f: any) => f.fact);
  const archived = (mm.db.data.superseded ?? []).map((f: any) => f.fact);
  ok('3. the new fact is current', current.includes('User LIKES football'), JSON.stringify(current));
  ok('3. the old fact is no longer current', !current.includes('User DOES_NOT_LIKE football'), JSON.stringify(current));
  ok('3. the old fact is in the superseded archive', archived.includes('User DOES_NOT_LIKE football'), JSON.stringify(archived));
}

// 4. A pair already stored: resolved at start.
{
  fs.writeFileSync(dbFile, JSON.stringify({
    shortTerm: [], sessions: [], userProfile: {}, superseded: [],
    longTerm: [fact('f-old', 'User DOES_NOT_LIKE tennis', 3), fact('f-new', 'User LIKES tennis', 1)],
  }));
  const mm = await start();
  const current = mm.getLongTermFacts(10_000).map((f: any) => f.fact);
  const archived = (mm.db.data.superseded ?? []).map((f: any) => f.fact);
  ok('4. at start the newest is kept', current.includes('User LIKES tennis') && !current.includes('User DOES_NOT_LIKE tennis'), JSON.stringify(current));
  ok('4. …and the older is archived', archived.includes('User DOES_NOT_LIKE tennis'), JSON.stringify(archived));
}

// 5. The second brain (a disposable vault): the old note is kept and marked
// superseded, with its id unchanged; nothing is deleted.
{
  const vault = path.join(workspace, 'Vault');
  fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
  const { SecondBrain } = await import('../memory/secondBrain.js');
  const sb = new SecondBrain({ env: { JARVIS_OBSIDIAN_VAULT: vault }, dataDir: path.join(workspace, 'brain-data') });
  sb.initialize();
  const say = (text: string) => sb.remember({ text, explicit: true, source: 'owner', type: 'preference' });
  const read = (p: string) => fs.readFileSync(path.join(vault, p), 'utf8');
  const idOf = (p: string) => /^jarvis_id: (.+)$/m.exec(read(p))?.[1];
  const a = say("The owner doesn't like jazz.");
  const idBefore = a.path ? idOf(a.path) : undefined;
  const b = say('The owner likes jazz.');
  ok('5. the new preference is a new note that replaces the old one', !!a.path && !!b.path && b.path !== a.path && b.replaced === a.path, JSON.stringify(b));
  ok('5. the old note still exists (not deleted)', !!a.path && fs.existsSync(path.join(vault, a.path)));
  ok('5. …marked superseded, with a link to the new note', !!a.path && /^status: superseded/m.test(read(a.path)) && /superseded_by:/.test(read(a.path)), a.path ? read(a.path) : '');
  ok('5. …and its note id is unchanged', !!idBefore && !!a.path && idOf(a.path) === idBefore, `${idBefore} → ${a.path ? idOf(a.path) : ''}`);
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
