/**
 * tests/obscuraBootReadTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The start-up read of Obscura's program file (owner-approved 2026-12-13).
 *
 * On the owner's PC, starting Obscura froze JARVIS for 9-16 s: cross-spawn
 * opens obscura.exe and Windows creates the process synchronously, and both
 * read the 76 MB file from a busy disk. A measurement showed that reading the
 * file in the background first takes 4.6 s without blocking, and the launch
 * afterwards blocks for 16 ms. JARVIS reads it once, about 15 s after it
 * starts; Windows may drop it from its cache later, so this helps the starts
 * that follow while it is still cached.
 *
 *  1. The reader: whole file, in 1 MiB chunks, over many event-loop turns.
 *  2. Scheduling: once, 15 s after start-up, without keeping JARVIS running.
 *  3. Not set up: skipped, one line, nothing thrown.
 *  4. A read error: a warning naming only the file; never thrown; not counted
 *     as a failed start.
 *  5. A read that takes too long: cancelled at its limit, a warning.
 *  6. Obscura asked for during the read: the launch waits for it; the read
 *     is not started again.
 *  7. Obscura asked for after the read: no wait, no second read.
 *  8. Stopped while waiting: "stopped while starting", no process, not counted.
 *  9. The wait does not use up the 30 s start limit.
 * 10. Two requests during the read: one process, one read.
 * 11. jarvis.ts: the approved import and one call, nothing else.
 * 12. Limits: the three-start limit, cooldown, idle stop and time limits unchanged.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..');
const FAKE = path.join(here, 'fixtures', 'fakeObscuraMcp.mjs');
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-obscura-boot-'));
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
delete process.env['JARVIS_OBSCURA_PATH'];

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Lines JARVIS logged while `fn` ran. */
async function logged<T>(fn: () => Promise<T>): Promise<{ value: T; lines: string[] }> {
  const lines: string[] = [];
  const log = console.log;
  const warn = console.warn;
  console.log = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); };
  console.warn = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); };
  try { return { value: await fn(), lines }; } finally { console.log = log; console.warn = warn; }
}

let n = 0;
function stand() {
  const file = path.join(work, `control-${++n}.json`);
  fs.writeFileSync(file, '{}');
  const starts = (): any[] => {
    try {
      return fs.readFileSync(`${file}.log`, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((e) => e.type === 'start');
    } catch { return []; }
  };
  const command = () => ({ command: process.execPath, args: [FAKE, file, 'mcp'] });
  return { starts, command };
}

/** A reader the test finishes by hand; it records its calls and the abort signal. */
function heldReader() {
  const calls: Array<{ file: string; signal?: AbortSignal }> = [];
  let finish!: (bytes: number) => void;
  let fail!: (e: Error) => void;
  const done = new Promise<number>((res, rej) => { finish = res; fail = rej; });
  const read = (file: string, signal?: AbortSignal) => {
    calls.push({ file, signal });
    return new Promise<number>((res, rej) => {
      done.then(res, rej);
      signal?.addEventListener('abort', () => rej(Object.assign(new Error('aborted'), { name: 'AbortError' })));
    });
  };
  return { calls, read, finish: (b = 1) => finish(b), fail: (e: Error) => fail(e) };
}

const { ObscuraSupervisor, readProgramFile, scheduleObscuraBootRead, PROGRAM_READ_CHUNK_BYTES } = await import('../control/obscura/obscuraSupervisor.js');
const { OBSCURA_LIMITS, ObscuraConfigError } = await import('../control/obscura/obscuraConfig.js');
const sups: Array<InstanceType<typeof ObscuraSupervisor>> = [];
const make = (opts: Record<string, unknown>) => { const sup = new ObscuraSupervisor(opts); sups.push(sup); return sup; };

try {
  // ── 1. The reader ───────────────────────────────────────────────────────────
  console.log('\n--- 1. The reader ---');
  {
    const big = path.join(work, 'obscura.exe');
    const size = 40 * 1024 * 1024 + 12345;
    fs.writeFileSync(big, Buffer.alloc(size, 7));
    ok('chunks are 1 MiB', PROGRAM_READ_CHUNK_BYTES === 1024 * 1024, String(PROGRAM_READ_CHUNK_BYTES));
    let turns = 0;
    let stopTurns = false;
    const turn = () => { if (stopTurns) return; turns++; setImmediate(turn); };
    let last = performance.now();
    let maxGap = 0;
    const tick = setInterval(() => { const t = performance.now(); maxGap = Math.max(maxGap, t - last); last = t; }, 10);
    const t0 = performance.now();
    const reading = readProgramFile(big);
    const callMs = performance.now() - t0;
    setImmediate(turn);
    const bytes = await reading;
    stopTurns = true;
    clearInterval(tick);
    ok('the whole file is read', bytes === size, `${bytes} of ${size}`);
    ok('the call returns at once (the reading happens afterwards)', callMs < 50, `${Math.round(callMs)} ms`);
    ok('the read spans many event-loop turns (it does not block)', turns >= 5, `${turns} turns`);
    ok('a 10 ms timer kept ticking during the read', maxGap < 250, `largest gap ${Math.round(maxGap)} ms`);

    const src = fs.readFileSync(path.join(repo, 'control', 'obscura', 'obscuraSupervisor.ts'), 'utf8');
    const reader = src.slice(src.indexOf('export function readProgramFile'), src.indexOf('export function readProgramFile') + 1500);
    ok('the reader streams with highWaterMark = PROGRAM_READ_CHUNK_BYTES', /createReadStream\([^)]*highWaterMark:\s*PROGRAM_READ_CHUNK_BYTES/.test(reader));
    ok('…and never loads the whole file (no readFile / readFileSync)', !/readFile(Sync)?\(/.test(reader));

    const ac = new AbortController();
    const aborted = readProgramFile(big, ac.signal);
    ac.abort();
    const abortErr = await aborted.then(() => undefined, (e) => e as Error);
    ok('an aborted read rejects (the stream is closed)', !!abortErr, abortErr?.name ?? 'resolved');
    const missing = await readProgramFile(path.join(work, 'nope', 'obscura.exe')).then(() => undefined, (e) => e as Error);
    ok('a missing file rejects', !!missing && /ENOENT/.test(String((missing as any).code ?? missing.message)));

    // The supervisor's default reader reads the configured program.
    const sup = make({ command: () => ({ command: big, args: ['mcp'] }) });
    const { value: r, lines } = await logged(() => sup.readProgramOnce());
    ok('readProgramOnce: the configured program is read in full', r.outcome === 'read' && r.bytes === size, JSON.stringify(r));
    ok('…logged with the file name and size, not the folder', lines.some((l) => /\[Obscura\] Read obscura\.exe \(40 MB\) in the background in \d+ ms/.test(l)) && !lines.some((l) => l.includes(work)), lines.join(' | '));
    ok('…and the log does not claim the freeze is gone for good', lines.some((l) => /may drop it/i.test(l)) && !lines.some((l) => /never freeze|permanent/i.test(l)), lines.join(' | '));
    fs.rmSync(big);
  }

  // ── 2. Scheduling ───────────────────────────────────────────────────────────
  console.log('\n--- 2. Scheduling ---');
  {
    ok('the start-up delay is 15 s', OBSCURA_LIMITS.bootReadDelayMs === 15_000, String(OBSCURA_LIMITS.bootReadDelayMs));
    ok('the read limit is 30 s', OBSCURA_LIMITS.bootReadTimeoutMs === 30_000, String(OBSCURA_LIMITS.bootReadTimeoutMs));
    const h = heldReader();
    const s = stand();
    const sup = make({ command: s.command, readProgram: h.read });
    const scheduled: Array<{ ms: number; fn: () => void }> = [];
    scheduleObscuraBootRead(sup, undefined, (fn: () => void, ms: number) => { scheduled.push({ fn, ms }); return { unref() { /* test */ } }; });
    ok('scheduled once, 15 s after start-up', scheduled.length === 1 && scheduled[0]!.ms === 15_000, JSON.stringify(scheduled.map((x) => x.ms)));
    ok('…nothing is read before then', h.calls.length === 0);
    scheduled[0]!.fn();
    await sleep(20);
    ok('when the time comes, the program is read once', h.calls.length === 1, String(h.calls.length));
    ok('…and no Obscura process is started by the read', s.starts().length === 0 && !sup.running());
    h.finish(1);
    await sup.readProgramOnce();

    const real = make({ command: s.command, readProgram: h.read });
    const timer = scheduleObscuraBootRead(real, 60_000) as NodeJS.Timeout;
    ok('the real timer does not keep JARVIS running', typeof timer.hasRef === 'function' && !timer.hasRef());
    clearTimeout(timer);
  }

  // ── 3. Not set up ───────────────────────────────────────────────────────────
  console.log('\n--- 3. Not set up ---');
  {
    const h = heldReader();
    const sup = make({
      command: () => { throw new ObscuraConfigError(`Obscura was not found at ${path.join(work, 'secret folder', 'obscura.exe')} (JARVIS_OBSCURA_PATH).`); },
      readProgram: h.read,
    });
    const { value: r, lines } = await logged(() => sup.readProgramOnce());
    ok('skipped, without reading', r.outcome === 'skipped' && h.calls.length === 0, JSON.stringify(r));
    ok('one log line, without the folder', lines.length === 1 && /skipped/i.test(lines[0]!) && !lines[0]!.includes('secret folder'), lines.join(' | '));
  }

  // ── 4. A read error ─────────────────────────────────────────────────────────
  console.log('\n--- 4. A read error ---');
  {
    const s = stand();
    const secret = path.join(work, 'private stuff', 'obscura.exe');
    const sup = make({
      command: s.command,
      crashLimit: 1,
      readProgram: async () => { throw Object.assign(new Error(`EACCES: permission denied, open '${secret}'`), { code: 'EACCES' }); },
    });
    const { value: r, lines } = await logged(() => sup.readProgramOnce());
    ok('a failed read resolves as "failed" (never thrown)', r.outcome === 'failed', JSON.stringify(r));
    ok('…with a warning that names the error but not the folder', lines.some((l) => /\[Obscura\].*EACCES/.test(l)) && !lines.some((l) => l.includes('private stuff')), lines.join(' | '));
    const tools = await sup.tools().then((t) => t.length, (e) => (e as Error).message);
    ok('…and it is not counted as a failed start (crash limit 1, Obscura still starts)', tools === 38, String(tools));
    ok('…without waiting for anything', !sup.lastStart?.bootReadWaitMs, String(sup.lastStart?.bootReadWaitMs));
    await sup.stop();
  }

  // ── 5. Too slow ─────────────────────────────────────────────────────────────
  console.log('\n--- 5. A read that takes too long ---');
  {
    const h = heldReader();
    const sup = make({ command: stand().command, readProgram: h.read, bootReadTimeoutMs: 200 });
    const t0 = Date.now();
    const { value: r, lines } = await logged(() => sup.readProgramOnce());
    const took = Date.now() - t0;
    ok('stopped at its limit, as "timeout"', r.outcome === 'timeout' && took >= 180 && took < 2_000, `${r.outcome} after ${took} ms`);
    ok('…the read was cancelled (its signal aborted)', h.calls[0]?.signal?.aborted === true);
    ok('…and a warning says so', lines.some((l) => /\[Obscura\].*did not finish within 0\.2 s/.test(l)), lines.join(' | '));
  }

  // ── 6. Obscura asked for during the read ───────────────────────────────────
  console.log('\n--- 6. Obscura asked for during the read ---');
  {
    const h = heldReader();
    const s = stand();
    const sup = make({ command: s.command, readProgram: h.read });
    const reading = sup.readProgramOnce();
    await sleep(20);
    const { value: started, lines } = await logged(async () => {
      const asking = sup.tools();
      await sleep(400);
      const before = s.starts().length;
      h.finish(5);
      const tools = await asking;
      return { before, tools: tools.length };
    });
    await reading;
    ok('no process was started while the read ran', started.before === 0, String(started.before));
    ok('after it finished, Obscura started', started.tools === 38 && s.starts().length === 1, `${started.tools} tools, ${s.starts().length} start(s)`);
    ok('the read was not started again', h.calls.length === 1, String(h.calls.length));
    ok('the wait is recorded', (sup.lastStart?.bootReadWaitMs ?? 0) >= 350, String(sup.lastStart?.bootReadWaitMs));
    ok('…and logged on the start line', lines.some((l) => /\[Obscura\] Started .*waited \d+ ms for the start-up read, spawn \d+ ms/.test(l)), lines.find((l) => l.includes('Started')) ?? lines.join(' | '));
    ok('spawn is counted from the end of the wait', (sup.lastStart?.spawnedAt ?? 0) - (sup.lastStart?.requestedAt ?? 0) >= (sup.lastStart?.bootReadWaitMs ?? 0));
    await sup.stop();
  }

  // ── 7. Obscura asked for after the read ─────────────────────────────────────
  console.log('\n--- 7. Obscura asked for after the read ---');
  {
    const h = heldReader();
    const sup = make({ command: stand().command, readProgram: h.read });
    const reading = sup.readProgramOnce();
    h.finish(5);
    const first = await reading;
    const again = await sup.readProgramOnce();
    ok('a second call returns the same result and does not read again', again === first && h.calls.length === 1, String(h.calls.length));
    const { lines } = await logged(() => sup.tools());
    ok('starting afterwards does not wait', !sup.lastStart?.bootReadWaitMs && !lines.some((l) => /waited/.test(l)), String(sup.lastStart?.bootReadWaitMs));
    await sup.stop();
  }

  // ── 8. Stopped while waiting ────────────────────────────────────────────────
  console.log('\n--- 8. Stopped while waiting ---');
  {
    const h = heldReader();
    const s = stand();
    const sup = make({ command: s.command, readProgram: h.read, crashLimit: 1 });
    const reading = sup.readProgramOnce();
    const asking = sup.tools().then(() => undefined, (e) => e as Error);
    await sleep(100);
    const stopAt = Date.now();
    await sup.stop();
    const err = await asking;
    const endedAfter = Date.now() - stopAt;
    ok('the start ends as "stopped while it was starting"', !!err && /stopped while it was starting/i.test(err.message), err?.message);
    ok('…at once, not when the read ends (stop() ends the wait)', endedAfter < 2_000, `${endedAfter} ms after stop()`);
    ok('…no process was started', s.starts().length === 0, String(s.starts().length));
    ok('…recorded as stopped', sup.lastStart?.outcome === 'stopped', String(sup.lastStart?.outcome));
    h.finish(5);
    await reading;
    const tools = await sup.tools().then((t) => t.length, (e) => (e as Error).message);
    ok('…not counted as a failed start (crash limit 1, the next start works)', tools === 38, String(tools));
    await sup.stop();
  }

  // ── 9. The start limit ──────────────────────────────────────────────────────
  console.log('\n--- 9. The wait does not use up the start limit ---');
  {
    const h = heldReader();
    const sup = make({ command: stand().command, readProgram: h.read, startTimeoutMs: 3_000 });
    const reading = sup.readProgramOnce();
    const asking = sup.tools().then((t) => t.length, (e) => (e as Error).message);
    await sleep(3_500);
    h.finish(5);
    await reading;
    const tools = await asking;
    ok('a wait longer than the start limit: Obscura still starts', tools === 38, String(tools));
    await sup.stop();
  }

  // ── 10. Two requests during the read ────────────────────────────────────────
  console.log('\n--- 10. Two requests during the read ---');
  {
    const h = heldReader();
    const s = stand();
    const sup = make({ command: s.command, readProgram: h.read });
    const reading = sup.readProgramOnce();
    const a = sup.tools();
    const b = sup.tools();
    await sleep(200);
    h.finish(5);
    const [ta, tb] = await Promise.all([a, b]);
    await reading;
    ok('both requests are answered', ta.length === 38 && tb.length === 38);
    ok('…by one process, after one read', s.starts().length === 1 && h.calls.length === 1, `${s.starts().length} start(s), ${h.calls.length} read(s)`);
    await sup.stop();
  }

  // ── 11. jarvis.ts ───────────────────────────────────────────────────────────
  console.log('\n--- 11. jarvis.ts ---');
  {
    const src = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
    const imports = src.match(/^import \{ scheduleObscuraBootRead \} from '\.\/control\/obscura\/obscuraSupervisor\.js';$/gm) ?? [];
    const calls = src.match(/scheduleObscuraBootRead\(\)/g) ?? [];
    const mentions = src.match(/scheduleObscuraBootRead/g) ?? [];
    ok('jarvis.ts imports scheduleObscuraBootRead once', imports.length === 1, String(imports.length));
    ok('…and calls it once, with no arguments', calls.length === 1 && mentions.length === 2, `${calls.length} call(s), ${mentions.length} mention(s)`);
    const at = src.indexOf('scheduleObscuraBootRead()');
    ok('…after the health checks start, before the start-up summary', at > src.indexOf('fsWatcher.start(__dirname)') && at < src.indexOf('JARVIS STARTUP TIMING SUMMARY'));
  }

  // ── 12. Limits unchanged ────────────────────────────────────────────────────
  console.log('\n--- 12. Limits unchanged ---');
  ok('three-start limit, 5-minute cooldown, 5-minute idle stop, 30 s start, 40 s call',
    OBSCURA_LIMITS.crashLimit === 3 && OBSCURA_LIMITS.crashWindowMs === 300_000 && OBSCURA_LIMITS.idleMs === 300_000
      && OBSCURA_LIMITS.startTimeoutMs === 30_000 && OBSCURA_LIMITS.callTimeoutMs === 40_000,
    JSON.stringify(OBSCURA_LIMITS));
} catch (err) {
  console.error('  FAIL: the test stopped:', err);
  failed++;
} finally {
  for (const s of sups) await s.stop().catch(() => undefined);
  fs.rmSync(work, { recursive: true, force: true });
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
