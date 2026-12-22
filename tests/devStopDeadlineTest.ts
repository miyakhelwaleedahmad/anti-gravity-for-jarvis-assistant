/**
 * tests/devStopDeadlineTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-21: with a 3 s budget and a 2 s grace, stop_server for two
 * servers gave no result in time ("outcome unknown"): each remaining step had its
 * own limit, and together they came to about 6.3 s. The same day a start was
 * "unverifiable" and nothing said which read had failed. (Containment design v3,
 * PR 2; tests T12 to T15 and T20 there.)
 *
 *  1. The stop grace: the dev tool reads it by the sandbox's own rule. The rule
 *     is taken from core/toolExecutionSandbox.ts (protected, not exported), so
 *     this fails when the two differ.
 *  2. One deadline for a whole stop: every step hangs, two servers: a definite
 *     result within budget and grace; its outcome is "timeout", never a success.
 *  3. PowerShell as slow as on that PC (2.2 s) and slower (12 s), Windows
 *     simulated: a result in time, honest, and no process list started after the
 *     time ran out. With the default grace the server is stopped as well.
 *  4. A grace of 0 (a blank JARVIS_TOOL_STOP_GRACE_MS): JARVIS stops waiting at
 *     once, but the stop still ends the server.
 *  5. The outcome of a stop: "unverifiable" when all is confirmed but nothing
 *     contains the processes, "failed" when a process cannot be stopped in time
 *     that was there, "timeout" when the time ran out.
 *  6. A start whose port owner is unknown names the read that failed, how, and
 *     how long it took; never the program's own output.
 *
 * Real processes: small node servers in temporary projects. Where Windows is
 * simulated (Linux only), stand-ins for powershell.exe and netstat answer; the
 * stand-in stops only this test's own processes, after checking their start time.
 */

import { spawnSync } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { freePort } from './chromeHelper.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devstop-')));
const workspace = path.join(base, 'jarvis');
const projects = path.join(base, 'projects');
for (const dir of [workspace, path.join(workspace, 'memory'), path.join(workspace, 'data'), projects]) fs.mkdirSync(dir, { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PROJECT_DIRS'] = base;
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
process.env['JARVIS_DEV_SERVER_START_MS'] = '15000';
process.env['JARVIS_TOOL_RATE_LIMITS'] = '0,0,0,0,0';
process.env['JARVIS_TEST_DEPS'] = '1';
// This file is about a server that runs without a Windows job (with one: tests/serverContainmentTest.ts).
process.env['JARVIS_DEV_CONTAINMENT'] = 'off';
delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');
const devTools: Record<string, any> = await import('../tools/devTools.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
(approvalGate as any).requestApproval = async () => true;
async function run(args: Record<string, unknown>) {
  const r = await toolRegistryV2.execute('dev', args);
  let body: any = null;
  try { body = JSON.parse(r.output); } catch { /* a failed check: its text is in the output */ }
  return { ...r, body };
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const evidence = (x: any) => String(x.verification?.evidence ?? x.output ?? '');
const linux = process.platform === 'linux';
const deps: Record<string, any> = devTools['devToolDeps'];
const replace: (parts: Record<string, unknown>) => () => void = devTools['replaceDevToolDeps'];

/** On every command line of this test: its cleanup looks for it. */
const TOKEN = `jarvis-devstop-${process.pid}-${Date.now().toString(36)}`;
const isAlive = (pid: number) => {
  try { process.kill(pid, 0); } catch { return false; }
  if (!linux) return true;
  try { const st = fs.readFileSync(`/proc/${pid}/stat`, 'utf8'); return st.slice(st.lastIndexOf(')') + 2, st.lastIndexOf(')') + 3) !== 'Z'; } catch { return false; }
};
const endsWithin = async (pid: number, ms = 5_000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) if (!isAlive(pid)) return true;
  return !isAlive(pid);
};
function project(name: string, js: string): string {
  const dir = path.join(projects, name);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', private: true, scripts: { dev: `node server.js ${TOKEN}` } }));
  fs.writeFileSync(path.join(dir, 'server.js'), js);
  return dir;
}
const LISTEN = "require('fs').writeFileSync('server-' + process.env.PORT + '.pid', String(process.pid)); require('http').createServer((q, a) => a.end('hi')).listen(Number(process.env.PORT), '127.0.0.1', () => console.log('ready on http://localhost:' + process.env.PORT));";
/** A server that ignores SIGTERM: only a forced stop ends it. */
const STUBBORN = `process.on('SIGTERM', () => {}); ${LISTEN}`;
/** Starts a server; `node` is the server's own process (under npm). */
async function start(dir: string): Promise<{ root: number; node: number; port: number; r: any }> {
  const port = await freePort();
  const r = await run({ action: 'start_server', project: dir, script: 'dev', port });
  const file = path.join(dir, `server-${port}.pid`);
  if (!r.body?.pid || !fs.existsSync(file)) throw new Error(`the test server did not start: ${r.output.slice(0, 400)}`);
  return { root: r.body.pid, node: Number(fs.readFileSync(file, 'utf8')), port, r };
}
async function withLimits<T>(budget: number | undefined, grace: string | undefined, fn: () => Promise<T>): Promise<T> {
  if (budget !== undefined) process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'] = String(budget);
  if (grace !== undefined) process.env['JARVIS_TOOL_STOP_GRACE_MS'] = grace;
  try { return await fn(); } finally { delete process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS']; delete process.env['JARVIS_TOOL_STOP_GRACE_MS']; }
}
/** The per-server part of a stop's report; a failed check keeps the tool's own output in `details`. */
function stopsOf(r: any): any[] {
  try { return JSON.parse(r.details ?? r.output).stops ?? []; } catch { return []; }
}
/**
 * Ends what a failed check left of this test's servers (by token and start time, through a
 * pidfd on Linux and a handle on Windows; never a bare id).
 * A stop that ran out of time can leave a server whose npm wrapper has ended: JARVIS no longer lists it then.
 */
async function sweep(only?: number): Promise<void> {
  if (process.platform === 'win32') {
    const ps = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
      `Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -like '*${TOKEN}*' } | ForEach-Object { $s = ''; try { $s = [System.Diagnostics.Process]::GetProcessById([int]$_.ProcessId).StartTime.ToFileTimeUtc() } catch {}; "$($_.ProcessId),$($_.ParentProcessId),$s" }`],
    { encoding: 'utf8', timeout: 60_000, windowsHide: true });
    const found = `${ps.stdout ?? ''}`.split(/\r?\n/).map((l) => /^(\d+),(\d+),(\d+)$/.exec(l.trim())).filter((m): m is RegExpExecArray => !!m)
      .map((m) => ({ pid: Number(m[1]), ppid: Number(m[2]), start: m[3]! })).filter((x) => only === undefined || x.pid === only);
    if (found.length) await deps['terminate'](found);
    return;
  }
  if (!linux) return;
  const own: Array<{ pid: number; start: number }> = [];
  for (const d of fs.readdirSync('/proc')) {
    if (!/^\d+$/.test(d) || Number(d) === process.pid || (only !== undefined && Number(d) !== only)) continue;
    try {
      if (!fs.readFileSync(`/proc/${d}/cmdline`, 'latin1').includes(TOKEN)) continue;
      const st = fs.readFileSync(`/proc/${d}/stat`, 'utf8');
      own.push({ pid: Number(d), start: Number(st.slice(st.lastIndexOf(')') + 2).split(' ')[19]) });
    } catch { /* it ended */ }
  }
  const binder = own.length ? await devTools['openProcessBinder']() : undefined;
  if (!binder) return;
  try {
    const bound = await binder.bind(own);
    await binder.kill([...bound].filter(([, o]) => o === 'bound').map(([k]) => k));
  } finally { binder.close(); }
}
const asWindows = async <T>(fn: () => Promise<T>): Promise<T> => {
  const saved = Object.getOwnPropertyDescriptor(process, 'platform')!;
  Object.defineProperty(process, 'platform', { value: 'win32', configurable: true });
  try { return await fn(); } finally { Object.defineProperty(process, 'platform', saved); }
};
const withPath = async <T>(dir: string, fn: () => Promise<T>): Promise<T> => {
  const saved = process.env['PATH'];
  process.env['PATH'] = `${dir}:${saved}`;
  try { return await fn(); } finally { process.env['PATH'] = saved; }
};
function standIn(name: string, js: string): string {
  const dir = fs.mkdtempSync(path.join(base, 'bin-'));
  fs.writeFileSync(path.join(dir, `${name}.cjs`), js);
  fs.writeFileSync(path.join(dir, name), `#!/bin/sh\nexec ${JSON.stringify(process.execPath)} ${JSON.stringify(path.join(dir, `${name}.cjs`))} "$@"\n`, { mode: 0o755 });
  return dir;
}

try {
  // ── 1. The grace, by the sandbox's own rule ─────────────────────────────────
  console.log('\n--- 1. The stop grace is the sandbox\'s ---');
  {
    const source = fs.readFileSync(path.join(repo, 'core', 'toolExecutionSandbox.ts'), 'utf8').replace(/\r\n/g, '\n'); // Windows checkouts have CRLF
    const rule = /function stopGraceMs\(\): number \{\n([\s\S]*?)\n\}/.exec(source)?.[1];
    ok('1. the sandbox still has the rule this test compares with (stopGraceMs)', !!rule);
    const mine = devTools['stopGraceMs'];
    ok('1. the dev tool has its own copy of the rule', typeof mine === 'function');
    if (rule && typeof mine === 'function') {
      const theirs = new Function('process', rule) as (p: { env: Record<string, string | undefined> }) => number;
      for (const v of [undefined, '', '0', '700', '2000', '5000', '-5', 'abc', '1e3', ' 900 ', 'Infinity']) {
        if (v === undefined) delete process.env['JARVIS_TOOL_STOP_GRACE_MS']; else process.env['JARVIS_TOOL_STOP_GRACE_MS'] = v;
        const [a, b] = [mine(), theirs(process as any)];
        ok(`1. JARVIS_TOOL_STOP_GRACE_MS=${v === undefined ? '(not set)' : JSON.stringify(v)}: the same`, a === b, `${a} and ${b}`);
      }
      delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
    }
  }

  // ── 2. One deadline, every step hanging ─────────────────────────────────────
  console.log('\n--- 2. One deadline for the whole stop ---');
  {
    const dir = project('hanging', STUBBORN);
    const two = [await start(dir), await start(dir)];
    const never = () => new Promise<never>(() => { /* never returns, and ignores its signal */ });
    for (const [what, parts] of [
      ['every step hangs', { killTree: never, processTree: never, relatedProcesses: never, terminate: never }],
      ['only the forced stop hangs', { terminate: never }],
    ] as const) {
      const restore = replace(parts as any);
      const t0 = Date.now();
      let r: any;
      try { r = await withLimits(1_500, '2500', () => run({ action: 'stop_server', project: dir })); } finally { restore(); }
      const took = Date.now() - t0;
      ok(`2. ${what}, two servers: a definite result within budget and grace, never "outcome unknown"`, !/outcome unknown/i.test(r.output) && took < 4_000, `${took} ms: ${r.output.slice(0, 160)}`);
      ok('2. …never a success', !r.success && r.verification?.status !== 'verified', `${r.success}, ${r.verification?.status}`);
      const stops = stopsOf(r);
      ok('2. …each server\'s outcome is "timeout"', stops.length === 2 && stops.every((s) => s.outcome === 'timeout'), JSON.stringify(stops.map((s) => s.outcome)));
      ok('2. …and the steps it took are listed with their times', stops.length === 2 && stops.every((s) => Array.isArray(s.steps) && s.steps.some((x: string) => /\d+ ms, cut off/.test(x))), JSON.stringify(stops[0]?.steps));
    }
    await sweep();
    ok('2. (cleanup) both servers are ended', (await Promise.all(two.map((s) => endsWithin(s.node)))).every(Boolean));
  }

  // ── 3. Slow PowerShell (Windows simulated) ──────────────────────────────────
  console.log('\n--- 3. PowerShell as slow as on the owner\'s PC ---');
  if (linux) {
    // Answers the two scripts the dev tool sends, from /proc, after DELAY ms: the process list ("NOW" in it), and the
    // stop, which ends a listed process only when it carries this test's token and its start time matches.
    // Its settings are files: JARVIS gives these programs only the variables it knows (childEnv).
    const log = path.join(base, 'powershell.log');
    const delayFile = path.join(base, 'powershell.delay');
    const powershell = standIn('powershell.exe', `
      const fs = require('fs'); const script = process.argv.slice(2).join(' ');
      const list = script.includes('NOW,'); fs.appendFileSync(${JSON.stringify(log)}, (list ? 'list ' : 'stop ') + Date.now() + '\\n');
      const row = (d) => { try { const s = fs.readFileSync('/proc/' + d + '/stat', 'utf8'); const f = s.slice(s.lastIndexOf(')') + 2).split(' '); return f[0] === 'Z' ? null : { ppid: f[1], start: f[19] }; } catch { return null; } };
      setTimeout(() => {
        if (list) {
          console.log('NOW,9999999999999999');
          for (const d of fs.readdirSync('/proc')) if (/^\\d+$/.test(d)) { const r = row(d); if (r) console.log(d + ',' + r.ppid + ',' + r.start); }
          return;
        }
        for (const m of script.matchAll(/,@\\((\\d+),'(\\d+)',(\\d+)\\)/g)) {
          const r = row(m[1]); let mine = false;
          try { mine = fs.readFileSync('/proc/' + m[1] + '/cmdline', 'latin1').includes('${TOKEN}'); } catch {}
          if (!r) { console.log(m[1] + ',gone'); continue; }
          if (r.start !== m[2]) { console.log(m[1] + ',reused'); continue; }
          if (!mine) { console.log(m[1] + ',unknown'); continue; }
          process.kill(Number(m[1]), 'SIGKILL'); console.log(m[1] + ',stopped');
        }
      }, Number(fs.readFileSync(${JSON.stringify(delayFile)}, 'utf8')));`);
    const slowStop = async (delay: number, budget: number, grace: string | undefined) => {
      const dir = project(`slow-${delay}-${grace ?? 'default'}`, STUBBORN);
      const s = await start(dir);
      fs.writeFileSync(log, '');
      fs.writeFileSync(delayFile, String(delay));
      const t0 = Date.now();
      const r = await withLimits(budget, grace, () => withPath(powershell, () => asWindows(() => run({ action: 'stop_server', project: dir }))));
      const took = Date.now() - t0;
      const calls = fs.readFileSync(log, 'utf8').trim().split('\n').filter(Boolean).map((l) => ({ what: l.split(' ')[0]!, at: Number(l.split(' ')[1]) - t0 }));
      return { s, r, took, late: calls.filter((c) => c.what === 'list' && c.at > budget + 100), calls };
    };
    for (const [delay, budget, grace, allowed] of [[2_200, 3_000, '2000', 5_000], [2_200, 3_000, undefined, 8_000], [12_000, 2_000, '2000', 4_000]] as const) {
      const { s, r, took, late, calls } = await slowStop(delay, budget, grace);
      const what = `${delay} ms a call, budget ${budget}, grace ${grace ?? '5000 (default)'}`;
      ok(`3. ${what}: a definite result in time`, !/outcome unknown/i.test(r.output) && took < allowed, `${took} ms, ${JSON.stringify(calls)}, ${JSON.stringify(stopsOf(r)[0]?.steps)}`);
      ok('3. …no process list is started after the time ran out', late.length === 0, JSON.stringify(late));
      const outcome = stopsOf(r)[0]?.outcome;
      const gone = !isAlive(s.node);
      ok('3. …the outcome says what is true: "timeout" unless every process was confirmed ended', r.verification?.status !== 'verified' && (gone ? ['timeout', 'unverifiable'].includes(outcome) : outcome === 'timeout' && !r.success), `${outcome}, server ${gone ? 'gone' : 'running'}`);
      if (grace === undefined) ok('3. …with the default grace the server is stopped too', gone && outcome === 'unverifiable', `${outcome} after ${took} ms, ${JSON.stringify(stopsOf(r)[0]?.steps)}, ${JSON.stringify(calls)}, ${JSON.stringify(stopsOf(r)[0]?.processes)}`);
      if (!gone) { await sweep(s.node); ok('3. (cleanup) stopped afterwards', await endsWithin(s.node)); }
    }

    // A stop that begins after the time ran out (a start JARVIS cancels ends that way): the first process list is
    // what says which processes to stop, so it is always read, also after reads as slow as those above.
    for (const grace of [undefined, '2000']) {
      const dir = project(`late-${grace ?? 'default'}`, STUBBORN);
      const s = await start(dir);
      fs.writeFileSync(log, ''); fs.writeFileSync(delayFile, '700');
      const over = new AbortController(); over.abort();
      const t0 = Date.now();
      const out = JSON.parse(await withLimits(undefined, grace, () => withPath(powershell, () => asWindows(() => devTools['devTool'].execute({ action: 'stop_server', project: dir }, over.signal)))));
      const took = Date.now() - t0;
      const gone = !isAlive(s.node);
      ok(`3. the stop begins after the time ran out, grace ${grace ?? '5000 (default)'}: the server is ended all the same, within the grace`, gone && took < Number(grace ?? 5_000), `${took} ms, server ${gone ? 'gone' : 'running'}, ${JSON.stringify(out.stops?.[0]?.steps)}`);
      if (!gone) await sweep(s.node);
    }
  } else console.log('  SKIP: 3, the Windows simulation runs on Linux only (it replaces process.platform)');

  // ── 4. No grace at all ──────────────────────────────────────────────────────
  console.log('\n--- 4. A grace of 0: the stop still happens ---');
  {
    const dir = project('no-grace', STUBBORN);
    const s = await start(dir);
    // The first kill never returns, so the budget runs out during the stop.
    const restore = replace({ killTree: () => new Promise<void>(() => { /* never returns */ }) });
    let r: any;
    try {
      // On Windows the first process list (PowerShell) has to end before the time runs out.
      r = await withLimits(process.platform === 'win32' ? 4_000 : 1_000, '', () => run({ action: 'stop_server', project: dir }));
      ok('4. JARVIS stops waiting at once and does not call it a success', !r.success, r.output.slice(0, 160));
      ok('4. …but the server is ended all the same', await endsWithin(s.node, 12_000), `process ${s.node}`);
    } finally { restore(); }
    await sleep(500);
  }

  // ── 5. The outcome of a stop ────────────────────────────────────────────────
  console.log('\n--- 5. The outcome of a stop ---');
  {
    const dir = project('outcomes', LISTEN);
    let s = await start(dir);
    let r = await run({ action: 'stop_server', project: dir });
    const clean = stopsOf(r)[0];
    // On Windows and macOS a slow runner may leave a process unconfirmed; the outcome is the same.
    ok('5. a stop that worked: "unverifiable" (nothing contains the processes yet), never more', r.success && clean?.outcome === 'unverifiable' && r.verification?.status === 'unverifiable' && clean?.containment === 'none', `${clean?.outcome}, ${r.verification?.status}`);
    ok('5. …with the time of each step', Array.isArray(clean?.steps) && clean.steps.some((x: string) => /^process list: \d+ ms$/.test(x)), JSON.stringify(clean?.steps));

    s = await start(dir);
    const restore = replace({ killTree: async () => { /* does nothing */ }, terminate: async () => new Map() });
    try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
    ok('5. a process that cannot be stopped, with time left: "failed", not "timeout"', !r.success && stopsOf(r)[0]?.outcome === 'failed', JSON.stringify(stopsOf(r)[0]?.outcome));
    await run({ action: 'stop_server', project: dir });
    ok('5. (cleanup) stopped afterwards', await endsWithin(s.node));
  }

  {
    // The processes end, then the time runs out while the port is still answered (by this test, on the same port).
    const dir = project('port-stays', LISTEN);
    const s = await start(dir);
    const { createServer } = await import('net');
    const other = createServer((c) => c.end());
    const restore = replace({
      killTree: async (pid: number) => {
        await deps['killTree'](pid);
        await endsWithin(s.node);
        // On a busy machine the port may not be free at once.
        for (let i = 0; i < 100 && !other.listening; i++) {
          await new Promise<void>((done) => {
            other.once('error', () => done());
            other.listen(s.port, '127.0.0.1', () => done());
          });
          other.removeAllListeners('error');
          if (!other.listening) await sleep(20);
        }
      },
    });
    let r: any;
    try { r = await withLimits(process.platform === 'win32' ? 8_000 : 1_500, '2000', () => run({ action: 'stop_server', project: dir })); } finally { restore(); await new Promise<void>((done) => { other.close(() => done()); }); }
    if (process.platform === 'win32') console.log('  SKIP: 5, the port kept open (on Windows the server outlives its npm wrapper)');
    else ok('5. the time runs out while waiting for the port: "timeout"', !r.success && stopsOf(r)[0]?.outcome === 'timeout' && stopsOf(r)[0]?.portClosed === false && /timed out/.test(evidence(r)), `${stopsOf(r)[0]?.outcome}: ${evidence(r).slice(-160)}`);
    await sweep(s.node);
  }

  // ── 6. Which read failed ────────────────────────────────────────────────────
  console.log('\n--- 6. A start whose port owner is unknown names the read that failed ---');
  {
    const describe = devTools['readProblem'];
    ok('6. readProblem exists', typeof describe === 'function');
    if (typeof describe === 'function') {
      const secret = 'SECRET-in-the-output';
      const fail = (extra: object) => Object.assign(new Error(`Command failed: x ${secret}`), { stderr: secret, stdout: secret }, extra);
      for (const [what, err, want] of [
        ['its time limit', fail({ killed: true, signal: 'SIGTERM', code: null }), /^timed out after 10\.0 s$/],
        ['cut off by the call', fail({ name: 'AbortError', code: 'ABORT_ERR' }), /^cut off after 10\.0 s: the call's time ran out$/],
        ['missing', fail({ code: 'ENOENT' }), /^could not run \(ENOENT\)$/],
        ['an exit code', fail({ code: 1, killed: false }), /^failed after 10\.0 s \(exit code 1\)$/],
        ['too much output', fail({ code: 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER' }), /^failed after 10\.0 s \(ERR_CHILD_PROCESS_STDIO_MAXBUFFER\)$/],
        ['anything else', fail({}), /^failed after 10\.0 s$/],
      ] as Array<[string, Error, RegExp]>) {
        const text = describe(err, 10_000);
        ok(`6. ${what}: said, without the program's output`, want.test(text) && !text.includes('SECRET'), text);
      }
    }
    if (linux) {
      // The real reads, with stand-ins that fail.
      for (const [name, js, read, want] of [
        ['netstat', 'console.error("SECRET"); process.exit(3)', 'listeners', /^port list \(netstat, TCP\) failed after \d+\.\d s \(exit code 3\)$/],
        ['netstat', 'if (process.argv.includes("TCPv6")) process.exit(4); console.log("  TCP    0.0.0.0:80    0.0.0.0:0    LISTENING    4")', 'listeners', /^port list \(netstat, TCPv6\) failed after \d+\.\d s \(exit code 4\)$/],
        ['powershell.exe', 'process.exit(5)', 'processTree', /^process list \(PowerShell\) failed after \d+\.\d s \(exit code 5\)$/],
      ] as Array<[string, string, string, RegExp]>) {
        const said: string[] = [];
        const problem = (p: string) => said.push(p);
        const got = await withPath(standIn(name, js), () => asWindows(() => (read === 'listeners' ? deps['listeners'](undefined, problem) : deps['processTree'](process.pid, undefined, undefined, { problem }))));
        ok(`6. ${name} fails: no answer, and the read is named`, got === undefined && said.length === 1 && want.test(said[0]!), JSON.stringify(said));
      }
    } else console.log('  SKIP: 6, the stand-ins for netstat and PowerShell run on Linux only');

    const dir = project('unknown-owner', LISTEN);
    for (const [what, parts, want] of [
      ['the port list', { listeners: async (_s: any, problem?: (p: string) => void) => { problem?.('port list (netstat, TCP) timed out after 10.0 s'); return undefined; } }, /could not tell which process holds it: port list \(netstat, TCP\) timed out after 10\.0 s/],
      ['the port list, no owners in it', { listeners: async () => new Map([[1, []]]) }, /could not tell which process holds it: the port list names no process/],
      ['the process list', { processTree: async (_r: any, _s: any, _f: any, extra?: any) => { extra?.problem?.('process list (PowerShell) timed out after 10.0 s'); return undefined; } }, /could not tell which process holds it: process list \(PowerShell\) timed out after 10\.0 s/],
      ['a read that gives no reason', { processTree: async () => undefined }, /could not tell which process holds it: the process list could not be read/],
    ] as Array<[string, Record<string, unknown>, RegExp]>) {
      const restore = replace(parts);
      let s: any;
      try { s = await start(dir); } finally { restore(); }
      ok(`6. ${what}: unverifiable, naming it`, s.r.verification?.status === 'unverifiable' && want.test(evidence(s.r)), evidence(s.r).slice(0, 220));
      await run({ action: 'stop_server', project: dir });
      await endsWithin(s.node);
    }
    const s = await start(dir);
    ok('6. a normal start is still verified', s.r.verification?.status === 'verified', evidence(s.r));
    await run({ action: 'stop_server', project: dir });
    ok('6. …and stopped', await endsWithin(s.node));
  }
} catch (err) {
  console.error('  FAIL: the test stopped:', err);
  failed++;
} finally {
  for (const s of (await run({ action: 'servers' })).body?.servers ?? []) await run({ action: 'stop_server', pid: s.pid }).catch(() => undefined);
  await sweep();
  const left = () => {
    if (linux) return fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d) && Number(d) !== process.pid).filter((d) => { try { return fs.readFileSync(`/proc/${d}/cmdline`, 'latin1').includes(TOKEN); } catch { return false; } });
    const r = process.platform === 'win32'
      ? spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -like '*${TOKEN}*' } | ForEach-Object { $_.ProcessId }`], { encoding: 'utf8', timeout: 60_000, windowsHide: true })
      : spawnSync('ps', ['-A', '-o', 'pid=,command='], { encoding: 'utf8' });
    return `${r.stdout ?? ''}`.split(/\r?\n/).filter((l) => (process.platform === 'win32' ? /^\d+$/.test(l.trim()) : l.includes(TOKEN)));
  };
  let still = left();
  for (let i = 0; i < 30 && still.length; i++) { await sleep(200); still = left(); }
  ok('no process of this test is left running', still.length === 0, JSON.stringify(still));
  try { fs.rmSync(base, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: a child may still hold it */ }
}

console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
