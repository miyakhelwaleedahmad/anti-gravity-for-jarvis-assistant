/**
 * tests/rustMemoryFileTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 5 of the Rust brain (docs/implementation/JARVIS_RUST_BRAIN.md): both
 * brains use the same memory file. Today's brain goes on with a file the Rust
 * brain wrote (tests/recordings/memory-file.json: interface/memory writes it
 * back as it was, field for field, and its own test holds it to that).
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-both-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
Object.assign(process.env, { JARVIS_WORKSPACE_ROOT: work, JARVIS_DATA_ROOT: work, REDIS_URL: 'redis://127.0.0.1:1', JARVIS_OBSIDIAN_VAULT: '', JARVIS_VECTOR_SEARCH_BUDGET_MS: '100' });
const file = path.join(work, 'memory', 'jarvis_memory.json');
const given = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), 'recordings', 'memory-file.json'), 'utf8');
fs.writeFileSync(file, given);

console.log('\n=== One memory file, two brains ===\n');
const { memoryManager } = await import('../memory/memoryManager.js');
await memoryManager.init();
const facts = memoryManager.getLongTermFacts();
ok('every fact is there', facts.length === 3 && facts.some((f) => f.fact === 'User LIVES_IN Lahore'), JSON.stringify(facts.map((f) => f.fact)));
ok('what the owner confirmed is still confirmed', facts.find((f) => f.fact === 'User LIKES tea')?.confirmed === true);
ok('what was true before is found', memoryManager.pastFacts('where did I live')[0]?.fact === 'User LIVES_IN Karachi');
ok('the talk goes on', memoryManager.getConversationHistory(1)[0]?.tags?.[0] === 'from_tool_output');
await memoryManager.rememberFact('User OWNS a car');
await memoryManager.flush();
const now = JSON.parse(fs.readFileSync(file, 'utf8'));
const before = JSON.parse(given);
ok('and what only the other brain knows stays in the file', JSON.stringify(now.laterVersion) === JSON.stringify(before.laterVersion) && JSON.stringify(now.longTerm.find((f: { id: string }) => f.id === '5-e')) === JSON.stringify(before.longTerm[2]));
ok('with the new fact in it', now.longTerm.length === 4);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(work, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
