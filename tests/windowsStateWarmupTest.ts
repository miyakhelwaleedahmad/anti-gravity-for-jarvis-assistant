/**
 * tests/windowsStateWarmupTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-04 09:33, a cold start: the first window query of the
 * persistent PowerShell session (it starts PowerShell and compiles a C#
 * helper) timed out at 15 s while Whisper and the memory model were loading.
 * 30 s later the session was taken as stuck, killed and restarted. The new
 * session had to start and compile again, under the same load, and timed out
 * too. Each restart counts towards the 5 after which the session is given up
 * for the whole run.
 *
 * The first query (the warm-up) now gets its own, longer limit before the
 * session counts as stuck (default 120 s); a later stuck query restarts the
 * session after the normal limit, as before.
 *
 *   1. A slow warm-up times out, but the session is not killed or restarted.
 *   2. When it finishes, the next query answers on the same session, and the
 *      log says how long the warm-up took.
 *   3. A warm-up that never finishes is restarted after the warm-up limit.
 *   4. A later query that hangs still restarts after the normal limit.
 *
 * A stand-in "PowerShell" (a Node script) replaces powershell.exe.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { PersistentPSSession, PSBusyError } from '../perception/windowsState.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// One command per line (base64-framed, as the session sends them), run in order.
const fakePs = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-fakeps-warmup-')), 'fake-ps.mjs');
fs.writeFileSync(fakePs, `
let partial = '';
let chain = Promise.resolve();
process.stdin.setEncoding('utf8');
process.stdin.on('data', (d) => {
  partial += d;
  let nl;
  while ((nl = partial.indexOf('\\n')) >= 0) {
    const line = partial.slice(0, nl);
    partial = partial.slice(nl + 1);
    const end = line.match(/Write-Output '__JARVIS_END__:(\\d+)'/);
    const encoded = line.match(/FromBase64String\\('([A-Za-z0-9+/=]*)'\\)/);
    if (!end || !encoded) continue;
    const command = Buffer.from(encoded[1], 'base64').toString('utf8').trim();
    chain = chain.then(async () => {
      if (command.includes('HANG')) return new Promise(() => {});
      await new Promise((r) => setTimeout(r, command.includes('WARMUP') ? 2500 : 20));
      process.stdout.write('RESULT ' + command + '\\n__JARVIS_END__:' + end[1] + '\\n');
    });
  }
});
`);

const logs: string[] = [];
const origWarn = console.warn;
const origLog = console.log;
console.warn = (...a: unknown[]) => { logs.push(a.join(' ')); origWarn(...a); };
console.log = (...a: unknown[]) => { logs.push(a.join(' ')); origLog(...a); };
const pidOf = (s: PersistentPSSession): number | undefined => (s as any).proc?.pid;

console.log('\n=== Windows state: the first query may take long on a busy PC ===\n');

// first-query timeout 0.5 s, later queries 0.3 s, stuck after 1 s; warm-up stuck after 4 s.
const Session = PersistentPSSession as unknown as new (...args: unknown[]) => PersistentPSSession;

console.log('--- 1. A slow warm-up (2.5 s) ---');
const s1 = new Session(process.execPath, [fakePs], 500, 300, 1_000, 4_000);
s1.start();
await sleep(200);
const pid1 = pidOf(s1);
let err: Error | null = null;
try { await s1.query('WARMUP'); } catch (e) { err = e as Error; }
ok('1. it times out at the first-query limit', !!err?.message.includes('timed out'), err?.message);
await sleep(1_200); // 1.2 s after its timeout: past the normal 1 s stuck limit
err = null;
try { await s1.query('Q:early'); } catch (e) { err = e as Error; }
ok('1. a query meanwhile is refused as busy', err instanceof PSBusyError, err?.message);
await sleep(300);
ok('1. the session is not killed or restarted while it warms up',
  s1.isAlive() && pidOf(s1) === pid1 && !logs.some((l) => /restarting the session|PS session restarting/.test(l)), logs.filter((l) => /restart/.test(l)).join(' | '));

console.log('\n--- 2. When the warm-up finishes ---');
await sleep(800); // the warm-up ends 2.5 s after it was sent
ok('2. the next query answers on the same session', (await s1.query('Q:after').catch((e: Error) => `ERR ${e.message}`)) === 'RESULT Q:after' && pidOf(s1) === pid1);
const took = logs.find((l) => /first window query/i.test(l)) ?? '';
ok('2. the log says how long the warm-up took', /after 2\.\ds/.test(took), took);
s1.stop();

console.log('\n--- 3. A warm-up that never finishes ---');
logs.length = 0;
const s2 = new Session(process.execPath, [fakePs], 500, 300, 1_000, 2_000);
s2.start();
await sleep(200);
const pid2 = pidOf(s2);
try { await s2.query('WARMUP HANG'); } catch { /* times out */ }
await sleep(1_000); // 1 s after its timeout: at the normal limit, within the warm-up limit
try { await s2.query('Q:x'); } catch { /* busy */ }
ok('3. not restarted within the warm-up limit', pidOf(s2) === pid2 && !logs.some((l) => /restarting the session/.test(l)));
await sleep(1_300); // 2.3 s after its timeout: past the 2 s warm-up limit
try { await s2.query('Q:y'); } catch { /* busy: this call restarts it */ }
ok('3. restarted after the warm-up limit', logs.some((l) => /restarting the session/.test(l)), logs.filter((l) => /restart/.test(l)).join(' | '));
await sleep(2_500); // restart delay
ok('3. the new session answers', (await s2.query('Q:fresh').catch((e: Error) => `ERR ${e.message}`)) === 'RESULT Q:fresh' && pidOf(s2) !== pid2);
s2.stop();

console.log('\n--- 4. A later query that hangs: the normal limit, as before ---');
logs.length = 0;
const s3 = new Session(process.execPath, [fakePs], 500, 300, 1_000, 10_000);
s3.start();
await sleep(200);
ok('4. the first query answers', (await s3.query('Q:first').catch((e: Error) => `ERR ${e.message}`)) === 'RESULT Q:first');
try { await s3.query('Q:HANG'); } catch { /* times out */ }
await sleep(1_200);
try { await s3.query('Q:z'); } catch { /* busy: this call restarts it */ }
ok('4. restarted after the normal 1 s limit, not the 10 s warm-up one', logs.some((l) => /restarting the session/.test(l)));
s3.stop();

console.warn = origWarn;
console.log = origLog;
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
