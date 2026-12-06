/**
 * tests/memoryChangeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A changed fact is kept, not lost (memory/secondBrain.ts remember()).
 *
 * remember() took a fact as "the same" as a kept one when their content words
 * matched, and "not", "no" and "like" are not content words. "I am not
 * vegetarian" and then "I am vegetarian" had the same words, so the second
 * was filed as "seen again" on the first note, which still said "not
 * vegetarian": the change was lost.
 *
 * Against a disposable vault (never the owner's):
 *   1. not vegetarian → vegetarian: a new note; the old one superseded, both
 *      linked; search finds only the new one.
 *   2. The same again: updated, no new note.
 *   3. Back again (vegetarian → not vegetarian anymore): the current note is
 *      superseded, not the retired one updated.
 *   4. "don't like" → "like", and "dislike" → "like": the same.
 *   5. A note saved before this fix (its id made without the polarity) is
 *      still replaced, not updated.
 *   6. Unrelated facts with "not" are not touched; a fact repeated with the
 *      same polarity is still updated, as before.
 *   7. Forgetting a fact leaves the opposite one alone.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-memory-change-')));
for (const d of ['memory', 'data', path.join('data', 'logs'), 'logs']) fs.mkdirSync(path.join(root, d), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];

const { SecondBrain, terms } = await import('../memory/secondBrain.js');
const { contentId, BRAIN_ROOT } = await import('../memory/vault.js');

let passed = 0;
let failed = 0;
function ok(name: string, cond: boolean, detail = ''): void {
  if (cond) { passed++; console.log(`  ✅ ${name}`); }
  else { failed++; console.log(`  ❌ ${name}${detail ? `\n       ${detail}` : ''}`); }
}

let clock = Date.parse('2026-12-05T09:00:00Z');
const now = () => (clock += 60_000);
const vault = path.join(root, 'Vault');
fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
const sb = new SecondBrain({ env: { JARVIS_OBSIDIAN_VAULT: vault }, dataDir: path.join(root, 'brain-data'), now });
sb.initialize();

const say = (text: string) => sb.remember({ text, explicit: true, source: 'owner', type: 'preference' });
const read = (p: string) => fs.readFileSync(path.join(vault, p), 'utf8');
const status = (p: string) => /^status: (\w+)/m.exec(read(p))?.[1] ?? 'active';
const memoryNotes = () => {
  const out: string[] = [];
  const go = (d: string) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) go(p); else if (p.endsWith('.md') && /jarvis_kind: memory/.test(fs.readFileSync(p, 'utf8'))) out.push(path.relative(vault, p).split(path.sep).join('/')); } };
  go(path.join(vault, BRAIN_ROOT));
  return out;
};
const found = (q: string) => sb.search(q, 5).map((h) => h.path);

console.log('\n=== A changed fact is kept, not lost ===\n');

// 1. not vegetarian → vegetarian
const a = say('I am not vegetarian.');
ok('1. the first fact is saved', a.status === 'saved' && !!a.path, JSON.stringify(a));
const b = say('I am vegetarian.');
ok('1. the opposite is saved as a new note, not "updated"', b.status === 'saved' && !!b.path && b.path !== a.path, JSON.stringify(b));
ok('1. …and says which note it replaces', b.replaced === a.path, JSON.stringify(b));
const factOf = (p: string) => read(p).split('\n## ')[0]!.split('\n').filter((l) => l.trim() && !l.startsWith('#') && !/^\w+:|^---/.test(l)).join(' ');
ok('1. the new note holds the new fact (and only it)', !!b.path && factOf(b.path) === 'I am vegetarian.', b.path ? factOf(b.path) : '');
ok('1. the old note is superseded, linked to the new one, with a history line', !!a.path && status(a.path) === 'superseded'
  && /superseded_by:/.test(read(a.path)) && read(a.path).includes(`[[${path.basename(b.path ?? '', '.md')}]]`), a.path ? read(a.path) : '');
ok('1. the new note links back to the old one', !!b.path && read(b.path).includes(`[[${path.basename(a.path ?? '', '.md')}]]`), b.path ? read(b.path) : '');
ok('1. search finds only the new fact', JSON.stringify(found('vegetarian')) === JSON.stringify([b.path]), JSON.stringify(found('vegetarian')));
ok('1. nothing is deleted', !!a.path && fs.existsSync(path.join(vault, a.path)));

// 2. The same again: updated, no new note.
const count2 = memoryNotes().length;
const b2 = say('I am vegetarian.');
ok('2. the same fact again: updated, no new note', b2.status === 'updated' && b2.path === b.path && memoryNotes().length === count2, JSON.stringify(b2));

// 3. Back again: the current note is replaced, not the retired one updated.
const c = say('I am not vegetarian anymore.');
ok('3. back again: a new note replacing the current one', c.status === 'saved' && c.replaced === b.path, JSON.stringify(c));
ok('3. the retired first note is left as it was', !!a.path && status(a.path) === 'superseded' && !/seen again/.test(read(a.path)));
ok('3. search finds only the newest fact', JSON.stringify(found('vegetarian')) === JSON.stringify([c.path]), JSON.stringify(found('vegetarian')));

// 3b. The very first sentence again, word for word: it must not update the retired first note.
const c2 = say('I am vegetarian.');
const a2 = say('I am not vegetarian.');
ok('3. the first sentence again, word for word: a new note replacing the current one, not the retired note updated',
  c2.status === 'saved' && a2.status === 'saved' && a2.replaced === c2.path && a2.path !== a.path && !!a.path && !/seen again/.test(read(a.path)), JSON.stringify(a2));
ok('3. search finds only that newest fact', JSON.stringify(found('vegetarian')) === JSON.stringify([a2.path]), JSON.stringify(found('vegetarian')));

// 4. "don't like" → "like", "dislike" → "like"
const d1 = say("I don't like spicy food.");
const d2 = say('I like spicy food.');
ok('4. "don\'t like" → "like": replaced, not updated', d2.status === 'saved' && d2.replaced === d1.path, JSON.stringify(d2));
const e1 = say('I dislike green tea.');
const e2 = say('I like green tea.');
ok('4. "dislike" → "like": replaced, not updated', e2.status === 'saved' && e2.replaced === e1.path, JSON.stringify(e2));

// 4b. save_relation's wording: "User IS_NOT …" then "User IS …".
const r1 = sb.remember({ text: 'User IS_NOT vegan', explicit: true, source: 'relation', type: 'knowledge' });
const r2 = sb.remember({ text: 'User IS vegan', explicit: true, source: 'relation', type: 'knowledge' });
ok('4. save_relation\'s IS_NOT → IS: replaced, not updated', r2.status === 'saved' && !!r1.path && r2.replaced === r1.path, JSON.stringify([r1, r2]));

// 5. A note saved before this fix: its id was made from the content words only.
const f1 = say('I am not a morning person.');
if (f1.path) {
  const legacyId = contentId('mem', terms('I am not a morning person.').sort().join(' '));
  const file = path.join(vault, f1.path);
  fs.writeFileSync(file, fs.readFileSync(file, 'utf8').replace(/^jarvis_id: .*$/m, `jarvis_id: ${legacyId}`));
}
const f2 = say('I am a morning person.');
ok('5. a note saved before the fix is replaced too', f2.status === 'saved' && f2.replaced === f1.path, JSON.stringify(f2));

// 6. Unrelated facts with "not"; a same-polarity repeat.
const g1 = say('The garage printer is not on the network.');
const g2 = say('The kitchen window faces the garden.');
ok('6. unrelated facts: two notes, nothing replaced', g1.status === 'saved' && g2.status === 'saved' && !g2.replaced && !!g1.path && status(g1.path) === 'active', JSON.stringify([g1, g2]));
const g3 = say('The garage printer is not on the network.');
ok('6. a negative fact said again: updated, as before', g3.status === 'updated' && g3.path === g1.path, JSON.stringify(g3));

// 7. Forget: only the fact said the same way round.
const h1 = say('I am not a night owl.');
if (h1.path) {   // saved before this fix: its id has no polarity, the same as "I am a night owl"
  const file = path.join(vault, h1.path);
  fs.writeFileSync(file, fs.readFileSync(file, 'utf8').replace(/^jarvis_id: .*$/m, `jarvis_id: ${contentId('mem', terms('I am a night owl.').sort().join(' '))}`));
}
const forgotOther = sb.forgetMemory('I am a night owl.');
ok('7. forgetting "I am a night owl" keeps "I am not a night owl"', forgotOther.status === 'none' && !!h1.path && status(h1.path) === 'active', JSON.stringify(forgotOther));
const forgotSame = sb.forgetMemory('I am not a night owl.');
ok('7. forgetting "I am not a night owl" forgets it', forgotSame.status === 'forgotten' && forgotSame.paths.includes(h1.path ?? ''), JSON.stringify(forgotSame));

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
