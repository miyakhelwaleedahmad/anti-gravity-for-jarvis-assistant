/**
 * tests/winStartTimeDiagnosticsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Windows start-time diagnostics (owner-approved, 2026-12-20). The Windows
 * process list sometimes gave a process a parent but no start time (Windows
 * CI, devServerOwnershipTest section 18, 2 of about 10 runs). Without a start
 * time a stop safely leaves the process alone, but why the time was missing
 * was not recorded: the script swallowed the error. Now it records the
 * error's type (and Win32 error code), never its message.
 *
 *   1. the parser keeps a start time, or the reason it is missing
 *   2. a reason is reduced to safe characters; a line without one parses as before
 *   3. the script writes the innermost exception's type and code, or "null",
 *      and never the exception's message
 *   4. Windows only: the real script, every process listed has a start time or
 *      a reason, and this test's own process has a start time
 *
 * No network. Part 4 runs Windows PowerShell; elsewhere it is skipped.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { execFile } from 'child_process';
import { promisify } from 'util';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-win-start-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;

let passed = 0;
let failed = 0;
function ok(name: string, cond: boolean, detail = ''): void {
  if (cond) { passed++; console.log(`  PASS: ${name}`); }
  else { failed++; console.log(`  FAIL: ${name}${detail ? ` (${detail})` : ''}`); }
}

console.log('=== Windows start-time diagnostics ===');
const dev: Record<string, any> = await import('../tools/devTools.js');
const parse = dev['parseWin32ProcessTable'] as ((text: string) => Map<number, { ppid: number; start?: string; startError?: string }>) | undefined;
const script = dev['WIN32_PROCESSES'] as string | undefined;
ok('(setup) parseWin32ProcessTable and WIN32_PROCESSES are exported', typeof parse === 'function' && typeof script === 'string');

if (typeof parse === 'function') {
  console.log('\n--- 1. The parser ---');
  const t = parse('NOW,100\n10,4,123\n11,4,,Win32Exception:5\n12,4,,null\n13,4,\n');
  ok('1. a start time is kept, with no reason', t.get(10)?.start === '123' && t.get(10)?.startError === undefined, JSON.stringify(t.get(10)));
  ok('1. a missing start time keeps its reason (exception type and code)', t.get(11)?.start === undefined && t.get(11)?.startError === 'Win32Exception:5', JSON.stringify(t.get(11)));
  ok('1. …or "null" when the property gave nothing', t.get(12)?.startError === 'null', JSON.stringify(t.get(12)));
  ok('1. the parent is kept either way', t.get(11)?.ppid === 4 && t.get(12)?.ppid === 4);

  console.log('\n--- 2. Safe reasons, old lines ---');
  ok('2. a line without a reason parses as before (no start, no reason)', t.has(13) && t.get(13)?.start === undefined && t.get(13)?.startError === undefined, JSON.stringify(t.get(13)));
  const odd = parse(`14,4,,Bad reason; with "quotes" and ${'x'.repeat(200)}\n`);
  const reason = odd.get(14)?.startError ?? '';
  ok('2. an unexpected reason is reduced to letters, digits and . : - (at most 80)', odd.has(14) && /^[\w.:-]{1,80}$/.test(reason), reason);
  ok('2. the readAt time is still read', (t as unknown as { readAt?: string }).readAt === '100');
}

if (typeof script === 'string') {
  console.log('\n--- 3. The script ---');
  ok('3. the start time is read in a try with a catch that records the reason', /try\s*\{[^}]*StartTime[^}]*\}\s*catch\s*\{[^}]*\$why/.test(script), script.slice(0, 120));
  ok('3. the reason is the innermost exception\'s type name', /InnerException/.test(script) && /GetType\(\)\.Name/.test(script));
  ok('3. …with the Win32 error code where there is one', /NativeErrorCode/.test(script));
  ok('3. an empty result is recorded as "null"', /'null'/.test(script));
  ok('3. the exception\'s message is never written', !/\.Message\b/.test(script));
}

if (process.platform === 'win32' && typeof script === 'string' && typeof parse === 'function') {
  console.log('\n--- 4. The real script (Windows) ---');
  const { stdout } = await promisify(execFile)('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { windowsHide: true, timeout: 30_000, maxBuffer: 16 * 1024 * 1024 });
  const table = parse(stdout);
  const blank = [...table].filter(([, e]) => e.start === undefined && e.startError === undefined).map(([pid]) => pid);
  ok('4. (setup) the list has processes', table.size > 10, `${table.size}`);
  ok('4. every process listed has a start time or a reason', blank.length === 0, blank.slice(0, 10).join(','));
  ok('4. this test\'s own process has a start time', table.get(process.pid)?.start !== undefined, JSON.stringify(table.get(process.pid)));
  const reasons = new Map<string, number>();
  for (const [, e] of table) if (e.startError) reasons.set(e.startError, (reasons.get(e.startError) ?? 0) + 1);
  console.log(`  (processes without a start time, by reason: ${JSON.stringify(Object.fromEntries(reasons))})`);
} else {
  console.log('\n  SKIP: 4, needs Windows PowerShell');
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* ignore */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
