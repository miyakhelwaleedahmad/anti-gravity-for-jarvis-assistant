/**
 * tests/serverContainmentTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Containment design v3, PR 3: a dev server JARVIS starts on Windows runs in a
 * job (an object Windows itself keeps) whose only handle JARVIS holds, so
 * Windows ends the server and everything it started when JARVIS ends, also in
 * a crash. Numbers in brackets are the design's tests.
 *
 *  1. The launcher (T3): starts nothing before it is told to; JARVIS gone
 *     before that: it exits, having started nothing. After it: the command's
 *     output and exit code are the launcher's.
 *  2. When a job cannot be used (T4, T13; owner's choice, 2026-12-22): the
 *     server starts without one and the answer says it is not protected and
 *     why. JARVIS_DEV_CONTAINMENT=require: nothing starts. off: no job is tried.
 *  3. A stop (T8, T11, T12): "forced", verified, only when the job counts no
 *     process AND every process JARVIS held a handle on has ended. A count of
 *     0 alone is not enough (PR 1: it came up to 34 ms early).
 *  4. A server that ends by itself leaves nothing in its job (F3), and another
 *     program on the port is never taken for the server, nor stopped (T16).
 *  5. Windows only, real jobs: T1 every descendant is inside, T2 the handle is
 *     private, T5 a crash of JARVIS ends them all, T5b also during a launch,
 *     T6 no breaking away, T4 an outer job that forbids nesting, T18 repeated
 *     starts and stops leak nothing, T24 a normal exit ends them, T25 no
 *     console host is left.
 *
 * On Linux sections 2 to 4 use a stand-in job (a process group). Real processes
 * either way: small node servers in temporary projects, found by a token of
 * this run and stopped only by this test's own handles.
 */

import { spawn, spawnSync, type ChildProcess } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { freePort } from './chromeHelper.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const token = `jarvis-contain-${process.pid}-${Math.random().toString(36).slice(2, 10)}`;
const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), `${token}-`)));
const workspace = path.join(base, 'jarvis');
for (const dir of [workspace, path.join(workspace, 'memory'), path.join(workspace, 'data')]) fs.mkdirSync(dir, { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PROJECT_DIRS'] = base;
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
process.env['JARVIS_DEV_SERVER_START_MS'] = '20000';
process.env['JARVIS_TOOL_RATE_LIMITS'] = '0,0,0,0,0';
process.env['JARVIS_TEST_DEPS'] = '1';
Object.assign(process.env, { GEMINI_API_KEY: 'test-secret-gemini', GITHUB_TOKEN: 'test-secret-github', JARVIS_BRIDGE_TOKEN: 'test-bridge-token' });
delete process.env['JARVIS_DEV_CONTAINMENT'];
delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');
const devTools = await import('../tools/devTools.js');
const { DEV_LAUNCHER } = await import('../system/processContainer.js');
const { windowsJobs } = await import('../system/windowsJob.js');
type ProcessJob = import('../system/windowsJob.js').ProcessJob;
type JobDriver = import('../system/windowsJob.js').JobDriver;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
(approvalGate as any).requestApproval = async () => true;
async function run(args: Record<string, unknown>, ctx?: Record<string, unknown>) {
  const r = await (toolRegistryV2 as any).execute('dev', args, ctx);
  let body: any = null;
  try { body = JSON.parse(r.output); } catch { /* a failed check: its text is in the output */ }
  return { ...r, body };
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const until = async (done: () => boolean | Promise<boolean>, ms: number) => {
  const end = Date.now() + ms;
  while (Date.now() < end) { if (await done()) return true; await sleep(50); }
  return done();
};
const evidence = (x: any) => String(x.verification?.evidence ?? x.output ?? '');
const win = process.platform === 'win32';
const linux = process.platform === 'linux';
const runs = (pid: number): boolean => {
  try { process.kill(pid, 0); } catch (e) { return (e as NodeJS.ErrnoException).code === 'EPERM'; }
  if (!linux) return true;
  try { return !/\) Z /.test(fs.readFileSync(`/proc/${pid}/stat`, 'utf8')); } catch { return false; }
};
const answers = (port: number) => fetch(`http://127.0.0.1:${port}/`, { signal: AbortSignal.timeout(1_000) }).then(() => true, () => false);

/**
 * A project whose server starts a child (which starts another) and writes their ids to pids.json, then answers on
 * PORT. /leave: it exits with code 3 and leaves its detached child running.
 */
function project(name: string): string {
  const dir = path.join(base, name);
  fs.mkdirSync(dir);
  fs.writeFileSync(path.join(dir, 'kid.js'), `
    const { spawn } = require('child_process'); const fs = require('fs');
    if (process.argv[2] === 'one') {
      const two = spawn(process.execPath, [__filename, 'two', process.argv[3]], { stdio: 'ignore', windowsHide: true, detached: ${win} });
      fs.writeFileSync('kids.tmp', JSON.stringify([process.pid, two.pid])); fs.renameSync('kids.tmp', 'kids.json');
    }
    setTimeout(() => process.exit(0), 240000);`);
  fs.writeFileSync(path.join(dir, 'server.js'), `
    const { spawn } = require('child_process'); const fs = require('fs'); const http = require('http');
    try { fs.unlinkSync('kids.json'); } catch {}
    spawn(process.execPath, ['kid.js', 'one', '${token}'], { stdio: 'ignore', windowsHide: true, detached: ${win} });
    const port = Number(process.env.PORT);
    const go = () => http.createServer((q, s) => { s.end('ok'); if (q.url === '/leave') setTimeout(() => process.exit(3), 50); })
      .listen(port, '127.0.0.1', () => console.log('ready on http://localhost:' + port));
    const wait = setInterval(() => { if (fs.existsSync('kids.json')) { clearInterval(wait); go(); } }, 20);
    fs.writeFileSync('env.json', JSON.stringify(Object.keys(process.env)));
    fs.writeFileSync('server.pid', String(process.pid));
    setTimeout(() => process.exit(0), 240000);`);
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', private: true, scripts: { dev: `node server.js ${token}` } }));
  return dir;
}
const idsOf = (dir: string): number[] => [Number(fs.readFileSync(path.join(dir, 'server.pid'), 'utf8')), ...JSON.parse(fs.readFileSync(path.join(dir, 'kids.json'), 'utf8')) as number[]];

/** Linux: a process group stands in for the job. */
function groupJob(): ProcessJob {
  let group = 0;
  const pids = () => (group ? fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).map(Number).filter((p) => {
    try { const s = fs.readFileSync(`/proc/${p}/stat`, 'utf8'); const f = s.slice(s.lastIndexOf(')') + 2).split(' '); return Number(f[2]) === group && f[0] !== 'Z'; } catch { return false; }
  }) : []);
  const kill = () => { if (group) try { process.kill(-group, 'SIGKILL'); } catch { /* none left */ } };
  return { assign: (pid) => { group = pid; }, pids, active: () => pids().length, hold: (pid) => (runs(pid) ? { ended: () => !runs(pid), close: () => {} } : 'gone'), terminate: kill, close: kill };
}
const real = await windowsJobs();
if (win) ok('(setup) Windows jobs can be used here (T23)', !('unavailable' in real), 'unavailable' in real ? real.unavailable : '');
const newJob = (): ProcessJob => ('unavailable' in real ? groupJob() : real.create());

let made = 0; let closed = 0;
/** A driver whose jobs count themselves and may misbehave in one way. */
const driver = (change: (job: ProcessJob) => Partial<ProcessJob> = () => ({})): JobDriver => ({
  create() {
    const job = newJob();
    made++;
    let open = true;
    return { ...job, ...change(job), close: () => { if (open) closed++; open = false; job.close(); } };
  },
});
const using = (jobDriver: () => Promise<JobDriver | { unavailable: string }>) => devTools.replaceDevToolDeps({ jobDriver } as any);

const spawned: ChildProcess[] = [];
try {
  console.log('\n--- 1. The launcher ---');
  {
    const mark = path.join(base, 'ran.txt');
    const go = JSON.stringify({ file: process.execPath, args: ['-e', `require('fs').writeFileSync(${JSON.stringify(mark)}, 'x'); console.log('out'); console.error('err'); process.exit(7)`] });
    const start = () => { const c = spawn(process.execPath, [DEV_LAUNCHER], { stdio: 'pipe', windowsHide: true }); spawned.push(c); return c; };
    const end = (c: ChildProcess) => new Promise<number | null>((r) => c.once('close', r));

    const a = start(); const aEnd = end(a);
    a.stdin!.write(go); // no end of line: not yet told
    await sleep(1_000);
    ok('1. not told yet: it waits, and has started nothing', a.exitCode === null && !fs.existsSync(mark));
    a.stdin!.end();
    ok('1. JARVIS gone before it was told: it exits, having started nothing', (await Promise.race([aEnd, sleep(10_000)])) === 0 && !fs.existsSync(mark));

    const b = start(); let out = ''; let err = '';
    b.stdout!.on('data', (d) => { out += d; }); b.stderr!.on('data', (d) => { err += d; });
    const bEnd = end(b);
    b.stdin!.end(`${go}\n`);
    const code = await Promise.race([bEnd, sleep(10_000)]);
    ok('1. told: it runs the command; output and exit code are the command\'s', code === 7 && out.trim() === 'out' && err.trim() === 'err' && fs.existsSync(mark), JSON.stringify({ code, out, err }));

    const c = start(); let cErr = ''; c.stderr!.on('data', (d) => { cErr += d; });
    const cEnd = end(c);
    c.stdin!.end(`${JSON.stringify({ file: path.join(base, 'no-such-program'), args: [] })}\n`);
    const cCode = await Promise.race([cEnd, sleep(10_000)]);
    ok('1. a command that cannot be started: said, and a failing exit code', typeof cCode === 'number' && cCode !== 0 && /could not start/i.test(cErr), JSON.stringify({ cCode, cErr }));
  }

  console.log('\n--- 2. When a job cannot be used ---');
  {
    const dir = project('policy');
    const cases: Array<[string, () => Promise<JobDriver | { unavailable: string }>, RegExp]> = [
      ['the package cannot be loaded', async () => ({ unavailable: 'koffi could not be loaded (test)' }), /koffi could not be loaded/],
      ['the job cannot be made', async () => ({ create() { throw new Error('CreateJobObjectW failed (error 5)'); } }), /CreateJobObjectW failed/],
      ['the launcher cannot be put in it', async () => driver(() => ({ assign: () => { throw new Error('AssignProcessToJobObject failed (error 5)'); } })), /AssignProcessToJobObject failed/],
    ];
    for (const [what, dep, why] of cases) {
      const restore = using(dep);
      try {
        const port = await freePort();
        const r = await run({ action: 'start_server', project: dir, script: 'dev', port });
        ok(`2. ${what}: the server starts all the same`, r.success && r.body?.port === port && r.body?.containment === 'none', `${r.verification?.status}: ${evidence(r).slice(0, 260)}`);
        ok(`2. …and the answer says it is not protected, and why`, /not protected/i.test(evidence(r)) && /crash/i.test(evidence(r)) && why.test(evidence(r)), evidence(r).slice(0, 260));
        const s = await run({ action: 'stop_server', project: dir });
        ok('2. …its stop is as before: never verified', s.verification?.status !== 'verified' && s.body?.stops?.[0]?.containment === 'none' && s.body?.stops?.[0]?.workloadCleanupVerified === false, `${s.verification?.status}`);
        for (const p of idsOf(dir)) if (runs(p) && win) process.kill(p); // no job: a detached child may be left; it is this test's own

        fs.rmSync(path.join(dir, 'server.pid'), { force: true });
        process.env['JARVIS_DEV_CONTAINMENT'] = 'require';
        const q = await run({ action: 'start_server', project: dir, script: 'dev', port });
        await sleep(300);
        ok(`2. …with "require": refused, saying why; nothing was started`, !q.success && why.test(q.output) && /nothing was started/i.test(q.output) && !fs.existsSync(path.join(dir, 'server.pid')), q.output.slice(0, 220));
      } finally { delete process.env['JARVIS_DEV_CONTAINMENT']; restore(); }
    }
    let asked = 0;
    const restore = using(async () => { asked++; return driver(); });
    process.env['JARVIS_DEV_CONTAINMENT'] = 'off';
    try {
      const r = await run({ action: 'start_server', project: dir, script: 'dev', port: await freePort() });
      ok('2. "off": no job is tried, and the answer says it is not protected', r.success && asked === 0 && r.body?.containment === 'none' && /not protected/i.test(evidence(r)), evidence(r).slice(0, 220));
      await run({ action: 'stop_server', project: dir });
      for (const p of idsOf(dir)) if (runs(p) && win) process.kill(p);
    } finally { delete process.env['JARVIS_DEV_CONTAINMENT']; restore(); }
  }

  if (!win && !linux) console.log('  SKIP: 3 and 4 (no stand-in job on this system)');
  else {
    console.log(`\n--- 3. A stop (${win ? 'a real job' : 'a process group stands in for the job'}) ---`);
    const dir = project('stops');
    const startIn = async (d: JobDriver) => {
      const restore = using(async () => d);
      try {
        const port = await freePort();
        const r = await run({ action: 'start_server', project: dir, script: 'dev', port });
        return { r, port, ids: r.success ? idsOf(dir) : [] };
      } finally { restore(); }
    };
    const stopOf = (r: any) => r.body?.stops?.[0] ?? (() => { try { return JSON.parse(/\{[\s\S]*\}/.exec(r.output)?.[0] ?? '{}').stops?.[0]; } catch { return undefined; } })();

    let s = await startIn(driver());
    ok('3. contained: the port\'s owner is in the job, so the start is verified', s.r.success && s.r.verification?.status === 'verified' && s.r.body?.containment === 'job' && !/not protected/i.test(evidence(s.r)), evidence(s.r).slice(0, 200));
    const seen = JSON.parse(fs.readFileSync(path.join(dir, 'env.json'), 'utf8')) as string[];
    ok('3. …it gets its port and start marker, and none of JARVIS\'s keys (SEC-101)', seen.includes('PORT') && seen.includes(devTools.DEV_SERVER_MARKER) && !seen.some((n) => ['GEMINI_API_KEY', 'GITHUB_TOKEN', 'JARVIS_BRIDGE_TOKEN'].includes(n)), `${seen.length} names`);
    let list = await run({ action: 'servers' });
    ok('3. …the list says so too', list.body?.servers?.[0]?.containment === 'job');
    let t0 = Date.now();
    let r = await run({ action: 'stop_server', project: dir });
    ok('3. it and its descendants are stopped: "forced", verified', r.success && r.verification?.status === 'verified' && stopOf(r)?.outcome === 'forced' && stopOf(r)?.workloadCleanupVerified === true && stopOf(r)?.containment === 'job'
      && s.ids.length === 3 && s.ids.every((p) => !runs(p)) && !(await answers(s.port)), `${Date.now() - t0} ms; ${evidence(r).slice(0, 260)}`);
    ok('3. …every one of them is in the report, confirmed through a handle', s.ids.every((p) => stopOf(r)?.processes?.some((x: any) => x.pid === p && x.terminated === 'confirmed' && x.evidence === 'win-handle')), JSON.stringify(stopOf(r)?.processes));
    ok('3. …and the job is closed', await until(() => made === closed, 2_000), `${made} made, ${closed} closed`);

    // The count says 0 at once, a handle says "running" for 600 ms more (what PR 1 saw, made longer).
    let since = 0;
    s = await startIn(driver((job) => ({
      terminate: () => { since ||= Date.now(); job.terminate(); },
      active: () => (since ? 0 : job.active()),
      hold: (pid) => { const h = job.hold(pid); return typeof h === 'string' ? h : { ended: () => since > 0 && Date.now() - since > 600 && h.ended(), close: () => h.close() }; },
    })));
    r = await run({ action: 'stop_server', project: dir });
    ok('3. a count of 0 while a process still runs is not success: it waits for the handles', r.verification?.status === 'verified' && Date.now() - since >= 600, `${Date.now() - since} ms`);

    const budget = async (ms: number) => { const ac = new AbortController(); setTimeout(() => ac.abort(), ms); const at = Date.now(); const out = JSON.parse(await devTools.devTool.execute({ action: 'stop_server', project: dir }, ac.signal) as string); return { out, late: Date.now() - at - ms }; };
    process.env['JARVIS_TOOL_STOP_GRACE_MS'] = '2000';
    s = await startIn(driver((job) => ({ terminate: () => {}, close: () => job.close() })));
    let b = await budget(300);
    ok('3. it never ends: "timeout", failed, within the call\'s time and grace', b.out.stops?.[0]?.outcome === 'timeout' && b.out.check?.status === 'failed' && b.out.stops[0].workloadCleanupVerified === false && b.late < 2_250, `${b.late} ms after the time ran out; ${b.out.check?.evidence?.slice(0, 200)}`);
    delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
    const again = await run({ action: 'servers' });
    ok('3. …and it is still in the list: it can be stopped again', again.body?.servers?.some((x: any) => x.project === dir));
    for (const p of [...s.ids, s.r.body.pid]) if (runs(p)) process.kill(p, 'SIGKILL');
    await until(async () => !(await run({ action: 'servers' })).body?.servers?.length, 5_000);

    s = await startIn(driver((job) => { let told = false; return { terminate: () => { told = true; job.terminate(); }, active: () => { if (told) throw new Error('QueryInformationJobObject failed (error 6)'); return job.active(); } }; }));
    r = await run({ action: 'stop_server', project: dir });
    ok('3. the job cannot be read after the stop: never verified, saying so', r.verification?.status === 'unverifiable' && stopOf(r)?.workloadCleanupVerified === false && /QueryInformationJobObject failed/.test(evidence(r)), `${stopOf(r)?.outcome}: ${evidence(r).slice(0, 260)}`);

    s = await startIn(driver(() => ({ terminate: () => { throw new Error('TerminateJobObject failed (error 5)'); } })));
    r = await run({ action: 'stop_server', project: dir });
    ok('3. Windows refuses the stop: the job is closed (that ends them too), checked the old way, never verified', r.verification?.status !== 'verified' && stopOf(r)?.containment !== 'job' && s.ids.every((p) => !runs(p)), `${r.verification?.status}; ${evidence(r).slice(0, 260)}`);

    const two = [project('two-a'), project('two-b')];
    {
      const restore = using(async () => driver());
      try { for (const d of two) await run({ action: 'start_server', project: d, script: 'dev', port: await freePort() }); } finally { restore(); }
      const [a, bIds] = two.map(idsOf) as [number[], number[]];
      await run({ action: 'stop_server', project: two[0] });
      ok('3. stopping one server leaves the other alone', a.every((p) => !runs(p)) && bIds.every(runs));
      await run({ action: 'stop_server', project: two[1] });
    }

    console.log('\n--- 4. A server that ends by itself; another program on the port ---');
    s = await startIn(driver());
    const kids = s.ids.slice(1);
    ok('(setup) its children run', kids.length === 2 && kids.every(runs));
    await fetch(`http://127.0.0.1:${s.port}/leave`).catch(() => {});
    ok('4. it exits: what it left running is ended as well', await until(() => kids.every((p) => !runs(p)), 5_000), `${kids.filter(runs).length} left`);
    list = await run({ action: 'servers' });
    ok('4. …its own exit code is kept', list.body?.stopped?.find((k: any) => k.port === s.port)?.exit?.code === 3 && list.body?.stopped?.find((k: any) => k.port === s.port)?.exit?.by === 'itself', JSON.stringify(list.body?.stopped?.find((k: any) => k.port === s.port)?.exit));
    ok('4. …and its job is closed', await until(() => made === closed, 3_000), `${made} made, ${closed} closed`);

    const names = path.join(base, 'names');
    fs.mkdirSync(names);
    const other = await freePort();
    const theirs = spawn(process.execPath, ['-e', `setTimeout(() => require('http').createServer((q, s) => s.end('theirs')).listen(${other}, '127.0.0.1'), 2500); setTimeout(() => process.exit(0), 120000)`, token], { stdio: 'ignore', windowsHide: true });
    spawned.push(theirs);
    fs.writeFileSync(path.join(names, 'server.js'), `console.log('ready on http://localhost:${other}'); setTimeout(() => process.exit(0), 120000);`);
    fs.writeFileSync(path.join(names, 'package.json'), JSON.stringify({ name: 'names', version: '1.0.0', private: true, scripts: { dev: `node server.js ${token}` } }));
    process.env['JARVIS_DEV_SERVER_START_MS'] = '9000';
    const restore = using(async () => driver());
    try {
      r = await run({ action: 'start_server', project: names, script: 'dev' });
    } finally { restore(); process.env['JARVIS_DEV_SERVER_START_MS'] = '20000'; }
    ok('4. another program answers on the port it named: the start failed, naming that program', !r.success && r.verification?.status !== 'verified' && new RegExp(`process ${theirs.pid} holds it`).test(r.output), r.output.slice(0, 260));
    ok('4. …which still runs and answers', runs(theirs.pid!) && await answers(other));
    ok('4. …and JARVIS\'s own started server was stopped, its job closed', await until(() => made === closed, 3_000), `${made} made, ${closed} closed`);
  }

  if (!win) console.log('\n  SKIP: 5, real jobs (Windows only)');
  else if ('unavailable' in real) ok('5. real jobs', false, real.unavailable);
  else {
    const { windowsSections } = await import('./containment/windows.js');
    await windowsSections({ ok, run, project, idsOf, runs, until, sleep, base, repo, token, freePort, evidence, driver: real });
  }
} finally {
  for (const s of (await run({ action: 'servers' })).body?.servers ?? []) await run({ action: 'stop_server', pid: s.pid }).catch(() => undefined);
  for (const c of spawned) if (c.exitCode === null && c.signalCode === null) c.kill('SIGKILL');
  // Anything of this run still there is a failure of its own, whatever the sections said.
  const left = win
    ? spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.ProcessId -ne ${process.pid} -and $_.CommandLine -like '*${token}*' } | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }`], { encoding: 'utf8', windowsHide: true, timeout: 60_000 })
    : spawnSync('ps', ['-eo', 'pid=,args='], { encoding: 'utf8' });
  const lines = left.stdout.split('\n').filter((l) => l.includes(token) && !l.trim().startsWith(`${process.pid} `));
  ok('nothing of this test is left running (T19)', left.status === 0 && lines.length === 0, lines.join(' | ').slice(0, 400) || left.stderr?.slice(0, 200));
}
process.chdir(repo);
try { fs.rmSync(base, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }); } catch { /* Windows: still in use; the runner clears its temp folder */ }
console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
