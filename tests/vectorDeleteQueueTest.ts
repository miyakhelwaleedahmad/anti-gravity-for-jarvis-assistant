/**
 * tests/vectorDeleteQueueTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC (2026-12-03): at start-up the memory tidy-up removed faded facts,
 * but the vector service was still loading, and each removal from its search
 * index failed:
 *   [Memory] deleteVector failed: Error: Vector API not ready yet (the supervisor reports it is still starting).
 * Nothing retried them, so the removed facts stayed in the index for good.
 * They are never recalled (search results are checked against the fact
 * store), but they take search slots and can hide a real duplicate.
 *
 * A removal asked for while the service is still starting is now queued and
 * done when the service is up.
 *
 *   1. While it starts: no request, no error line, one "queued" line; the
 *      forget report says "queued", never "deleted".
 *   2. When it is up: each queued text is removed once; a text saved again
 *      meanwhile is not removed; later healthy checks send nothing more.
 *   3. A service that is up but failing: reported as before, not queued.
 *
 * The vector service is a stand-in (fetch), and so is its supervisor.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-vector-delete-queue-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.chdir(root);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// The stand-in vector service: records each request.
let ready = false;
let broken = false;
const requests: { action: string; body: any }[] = [];
const realFetch = globalThis.fetch;
globalThis.fetch = (async (url: any, init?: any) => {
  const u = String(url);
  if (!u.startsWith('http://127.0.0.1:8000/')) return realFetch(url, init);
  const action = u.slice('http://127.0.0.1:8000/'.length);
  const body = init?.body ? JSON.parse(String(init.body)) : {};
  requests.push({ action, body });
  if (broken) throw new TypeError('fetch failed');
  const json = action === 'health' ? { status: 'ready' } : action === 'delete' ? { remaining: 0 } : action === 'stats' ? { count: 0 } : {};
  return new Response(JSON.stringify(json), { status: 200, headers: { 'Content-Type': 'application/json' } });
}) as typeof fetch;

// Captured log lines.
const lines: string[] = [];
for (const level of ['log', 'warn', 'error'] as const) {
  const orig = console[level].bind(console);
  console[level] = (...a: unknown[]) => { lines.push(`${level}: ${a.map(String).join(' ')}`); orig(...a); };
}

const { memoryManager } = await import('../memory/memoryManager.js');
await memoryManager.init();
const mm = memoryManager as any;
mm._supervisorRef = { isStartupReady: () => ready, waitUntilReady: async () => ready, isHealthy: () => ready, isRunning: () => true };
const fact = (id: string, text: string) => ({ id, fact: text, source: 'test', timestamp: Date.now(), importance: 5, lastAccessed: Date.now(), accessCount: 0, confidence: 0.8, version: 1, origin: 'user' });
mm.db.data.longTerm.push(fact('f1', 'The owner parks on level three'), fact('f2', 'The owner likes green tea'), fact('f3', 'The owner has a dentist visit on Friday'));
const deletes = () => requests.filter((r) => r.action === 'delete').map((r) => r.body.text);

console.log('\n=== Index removals while the vector service starts ===\n');

console.log('--- 1. While the service is starting ---');
lines.length = 0;
const report = await memoryManager.forgetFacts({ text: 'level three' });
await memoryManager.deleteVector('The owner used to drink coffee');   // a faded fact (decay)
await memoryManager.deleteVector('The owner likes green tea');       // removed, then saved again below
ok('1. no request was sent to the starting service', deletes().length === 0, JSON.stringify(deletes()));
ok('1. no "deleteVector failed" error line', !lines.some((l) => /deleteVector failed/.test(l)), lines.filter((l) => /deleteVector/.test(l)).join(' | '));
ok('1. one line says the removals are queued', lines.filter((l) => /queued/i.test(l) && /vector/i.test(l)).length === 1, lines.filter((l) => /queued/i.test(l)).join(' | '));
const status = 'vectorIndex' in (report as any) ? (report as any).vectorIndex[0] : '';
ok('1. the forget report says queued, not deleted', /^queued/.test(status), status);

console.log('\n--- 2. When the service is up ---');
ready = true;
lines.length = 0;
memoryManager.onVectorServiceHealthy();
await sleep(300);
const sent = deletes();
ok('2. the forgotten fact is removed from the index', sent.includes('The owner parks on level three'), JSON.stringify(sent));
ok('2. the faded fact too', sent.includes('The owner used to drink coffee'), JSON.stringify(sent));
ok('2. a fact still in the store (saved again) is not removed', !sent.includes('The owner likes green tea'), JSON.stringify(sent));
ok('2. each once', sent.length === 2, JSON.stringify(sent));
ok('2. the log says how many were removed, and why one was kept', lines.some((l) => /removed 2 of 3 queued fact\(s\).*1 kept: saved again/.test(l)), lines.filter((l) => /queued/i.test(l)).join(' | '));
memoryManager.onVectorServiceHealthy();
await sleep(200);
ok('2. a later healthy check sends nothing more', deletes().length === 2, JSON.stringify(deletes()));

console.log('\n--- 3. The service is up but failing ---');
broken = true;
lines.length = 0;
const r3 = await memoryManager.deleteVectorReported('The owner once lived in Leeds');
ok('3. reported as not reachable, as before', /^not reachable/.test(r3), r3);
broken = false;
const before = deletes().length;
memoryManager.onVectorServiceHealthy();
await sleep(300);
ok('3. it was not queued (nothing sent for it later)', deletes().length === before, JSON.stringify(deletes().slice(before)));

globalThis.fetch = realFetch;
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
