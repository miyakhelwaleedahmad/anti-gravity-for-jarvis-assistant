/**
 * tests/forgetReachesVaultTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A fact JARVIS keeps (importance 5 or more, from the owner or an agent) is
 * also filed as a note in the Obsidian second brain (memory/secondBrain.ts,
 * ingestFact). forget_memory removed it from the fact store and the search
 * index only: the vault note stayed, and every planning call reads the vault
 * (unifiedContextBuilder → secondBrain.search), so a forgotten fact could
 * still reach the model.
 *
 * forget_memory now marks that note "forgotten" too (it is kept, as the
 * second brain's "forget" always does; the owner deletes for good in
 * Obsidian). The owner's own notes are never changed.
 *
 *   1. Before: the fact is in the vault and found by a search.
 *   2. forget_memory: the note is marked forgotten with a history line, kept
 *      on disk, and no longer found; other notes are; the owner's note with
 *      the same words is untouched; the reply says the vault copy was marked.
 *   3. A fact with no vault note: said so, not an error.
 *   4. No vault configured: forgetting works as before.
 *
 * The search index (vector service) is a stand-in; the vault is a temporary
 * folder.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-forget-vault-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
const vaultDir = path.join(workspace, 'vault');
fs.mkdirSync(path.join(vaultDir, '.obsidian'), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_OBSIDIAN_VAULT'] = vaultDir;
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
process.chdir(workspace);

const { memoryManager } = await import('../memory/memoryManager.js');
const { secondBrain } = await import('../memory/secondBrain.js');
const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

await memoryManager.init();
registerAllTools();
secondBrain.initialize();
(memoryManager as any).vectorRequest = async (action: string) => (action === 'delete' ? { remaining: 0 } : action === 'search' ? { results: [] } : {});
(approvalGate as any).requestApproval = async () => true;

async function forget(fact: string): Promise<any> {
  const r = await toolRegistryV2.execute('forget_memory', { fact });
  try { return JSON.parse(r.output); } catch { return { raw: r.output }; }
}
const allNotes = (dir: string): string[] => fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
  e.name.startsWith('.') ? [] : e.isDirectory() ? allNotes(path.join(dir, e.name)) : e.name.endsWith('.md') ? [path.join(dir, e.name)] : []);
// A JARVIS memory note (not an index note, which lists titles).
const noteWith = (words: string): string | undefined => allNotes(vaultDir).find((f) => { const t = fs.readFileSync(f, 'utf8'); return /^jarvis_kind: memory$/m.test(t) && /^jarvis_managed: true$/m.test(t) && t.includes(words); });
const found = (q: string) => secondBrain.search(q, 5).map((h) => h.title).join(' | ');

console.log('\n=== forget_memory reaches the Obsidian second brain ===\n');

console.log('--- 1. Before ---');
await memoryManager.rememberFact('The owner parks on level three of the station car park', 'conversation', 7);
await memoryManager.rememberFact('The owner waters the balcony tomatoes every evening', 'conversation', 7);
await sleep(300); // filed in the vault on the next tick (ingestFact)
const parkNote = noteWith('level three of the station car park');
ok('1. the fact is filed as a JARVIS note in the vault', !!parkNote, parkNote);
ok('1. a vault search finds it', /park/i.test(found('station car park level three')), found('station car park level three'));
const ownNote = path.join(vaultDir, 'My parking notes.md');
const ownText = '# My parking notes\n\nThe owner parks on level three of the station car park.\n';
fs.writeFileSync(ownNote, ownText);

console.log('\n--- 2. forget_memory ---');
const r = await forget('level three of the station car park');
ok('2. forgotten from the fact store, as before', r.success === true && r.removed?.length === 1, JSON.stringify(r).slice(0, 200));
const after = parkNote && fs.existsSync(parkNote) ? fs.readFileSync(parkNote, 'utf8') : '';
ok('2. the vault note is kept on disk', after.length > 0);
ok('2. …marked forgotten', /^status: forgotten$/m.test(after), after.split('\n').filter((l) => /status/.test(l)).join(' '));
ok('2. …with a history line', /forgotten at the owner's request/i.test(after), after.split('\n').slice(-3).join(' '));
ok('2. a vault search no longer finds it', !found('station car park level three').includes(path.basename(parkNote ?? 'x', '.md')), found('station car park level three'));
ok('2. other notes are still found', /tomatoes|balcony/i.test(found('balcony tomatoes evening')), found('balcony tomatoes evening'));
ok("2. the owner's own note is untouched", fs.readFileSync(ownNote, 'utf8') === ownText);
ok('2. the reply says the vault copy was marked', Array.isArray(r.vault) && /forgotten/.test(String(r.vault[0])) && /Obsidian|vault/i.test(String(r.message)), `${JSON.stringify(r.vault)} ${r.message}`);

console.log('\n--- 3. A fact with no vault note ---');
(memoryManager as any).db.data.longTerm.push({ id: 'nv-1', fact: 'The owner keeps spare keys in the red tin', source: 'test', timestamp: Date.now(), importance: 3, lastAccessed: Date.now(), accessCount: 0, confidence: 0.8, version: 1, origin: 'user' });
const r3 = await forget('spare keys in the red tin');
ok('3. forgotten, and the vault result says there was no note', r3.success === true && /no note/i.test(String(r3.vault?.[0])), JSON.stringify(r3.vault));

console.log('\n--- 4. No vault configured ---');
delete process.env['JARVIS_OBSIDIAN_VAULT'];
(memoryManager as any).db.data.longTerm.push({ id: 'nv-2', fact: 'The owner likes the blue mug', source: 'test', timestamp: Date.now(), importance: 3, lastAccessed: Date.now(), accessCount: 0, confidence: 0.8, version: 1, origin: 'user' });
const r4 = await forget('likes the blue mug');
ok('4. forgotten as before; the vault is reported as not configured', r4.success === true && /not configured/i.test(String(r4.vault?.[0])), JSON.stringify(r4).slice(0, 200));

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
