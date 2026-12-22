/**
 * Containment evidence spike (owner-approved, 2026-12-22). Diagnostics only, not for main.
 *
 * It checks the behaviour the containment design (v2) relies on: T1, T2, T5, T6, T7 and T23 on
 * Windows, T5 and T23 on Linux. It starts only its own processes. The one process it kills is its
 * own stand-in for JARVIS (host.mjs), through Node's handle; the rest end through the job, their
 * group, or a stop file, and every one of them ends by itself after at most 150 s.
 *
 * PASS: the claim held. FAIL: it did not. INCONCLUSIVE: a control did not behave as needed.
 */
import { spawn } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { createRequire } from 'module';
import { fileURLToPath } from 'url';
import koffi from 'koffi';
import { launch, treeRequest, w32 } from './gate.mjs';

if (!process.env.CI && !process.env.CONTAINMENT_SPIKE_LOCAL) {
  console.error('This experiment runs in CI only (or with CONTAINMENT_SPIKE_LOCAL=1).');
  process.exit(2);
}

const win = process.platform === 'win32';
const here = path.dirname(fileURLToPath(import.meta.url));
const RUNS = 10; const CONTROL_RUNS = 3; const AT_ONCE = 3; const GONE_WITHIN_MS = 10_000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const note = (id, verdict, claim, data) => { results.push({ id, verdict }); console.log(`\n[${verdict}] ${id}: ${claim}\n${JSON.stringify(data, null, 1)}`); };
async function until(done, ms, what) {
  for (const t0 = Date.now(); ;) {
    if (await done()) return Date.now() - t0;
    if (Date.now() - t0 > ms) { if (what) throw new Error(`timed out waiting for ${what}`); return undefined; }
    await sleep(20);
  }
}

const dirs = [];
function newDir(...flags) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'containment-'));
  for (const f of flags) fs.writeFileSync(path.join(dir, f), '');
  dirs.push(dir);
  return dir;
}
const readMember = (dir, name) => JSON.parse(fs.readFileSync(path.join(dir, `${name}.json`), 'utf8'));
async function members(dir, names) {
  const absent = () => names.filter((n) => !fs.existsSync(path.join(dir, `${n}.json`)));
  if (await until(() => absent().length === 0, 30_000) === undefined) throw new Error(`these members never reported: ${absent().join(', ')}`);
  return Object.fromEntries(names.map((n) => [n, readMember(dir, n).pid]));
}

/** Watches a process by identity: a held handle (Windows), or id plus start time (Linux). */
function watch(pid) {
  if (win) {
    const h = w32.openProcess(pid, w32.ACCESS.synchronize | w32.ACCESS.queryLimited);
    return { running: () => w32.handleState(h) === 'running', close: () => w32.closeHandle(h) };
  }
  const stat = () => {
    try { const s = fs.readFileSync(`/proc/${pid}/stat`, 'utf8'); const f = s.slice(s.lastIndexOf(')') + 2).split(' '); return { state: f[0], start: f[19] }; } catch { return undefined; }
  };
  const first = stat();
  if (!first) throw new Error(`process ${pid} is not there`);
  return { running: () => { const now = stat(); return !!now && now.start === first.start && now.state !== 'Z'; }, close: () => {} };
}
const watchAll = (pids) => Object.fromEntries(Object.entries(pids).map(([n, pid]) => [n, watch(pid)]));
const running = (w) => Object.keys(w).filter((n) => w[n].running());
const closeAll = (w) => { for (const x of Object.values(w)) x.close(); };
const stop = (dir) => fs.writeFileSync(path.join(dir, 'stop'), '');

async function attempt(id, claim, fn) {
  console.log(`\n=== ${id}`);
  try { await fn(); } catch (e) { note(id, 'FAIL', claim, { error: e.message, stack: e.stack?.split('\n').slice(1, 4) }); }
}

// ── T7 (first part: before this process has started any child, when libuv makes its own job) ──
const surroundings = win ? { startedThrough: process.env.SPIKE_VIA ?? '?', inAJobBeforeAnySpawn: w32.selfInAnyJob() } : {};
if (win && surroundings.inAJobBeforeAnySpawn) surroundings.thatJob = w32.ownJobLimits();

console.log(JSON.stringify({ platform: process.platform, release: os.release(), node: process.version, uv: process.versions.uv, koffi: koffi.version, ...surroundings }, null, 1));

await attempt('T23', 'koffi loads under pnpm 10 without its install script', async () => {
  const dir = path.dirname(createRequire(import.meta.url).resolve('koffi')); // the package's index file is at its root
  if (!fs.existsSync(path.join(dir, 'cnoke.cjs'))) throw new Error(`not koffi's package folder: ${dir}`);
  const pid = win ? w32.currentPid() : koffi.load('libc.so.6').func('int getpid()')();
  process.report.excludeNetwork = true;
  const binary = process.report.getReport().sharedObjects.filter((x) => /koffi[^/\\]*\.node$/i.test(x));
  const builtHere = fs.existsSync(path.join(dir, 'build'));
  const ok = pid === process.pid && !builtHere && binary.length === 1 && /@koromix/.test(binary[0]);
  note('T23', ok ? 'PASS' : 'FAIL', 'koffi loads under pnpm 10 without its install script', { nativeCallCorrect: pid === process.pid, builtHere, binary });
});

if (win) {
  await attempt('T2', 'the job handle is not inheritable and the job has no name', async () => {
    const job = w32.createJob();
    const inheritable = w32.isInheritable(job); const name = w32.objectName(job);
    // Controls: both checks can also say yes.
    const named = w32.createNamedJob(`Local\\containment-spike-${process.pid}`);
    w32.makeInheritable(named);
    const controls = { inheritable: w32.isInheritable(named), name: w32.objectName(named) !== '' };
    w32.closeHandle(named); w32.closeHandle(job);
    const verdict = !controls.inheritable || !controls.name ? 'INCONCLUSIVE' : !inheritable && name === '' ? 'PASS' : 'FAIL';
    note('T2', verdict, 'the job handle is not inheritable and the job has no name', { inheritable, name, controls });
  });

  await attempt('T1', 'every descendant is in the job and counted', async () => {
    const dir = newDir('with-detached');
    const job = w32.createJob();
    const l = await launch(treeRequest(dir), job);
    const pids = { launcher: l.pid, command: l.started, ...await members(dir, ['A', 'B', 'C', 'D', 'X', 'E']) };
    delete pids.X; // it exits at once, by design
    const w = watchAll(pids);
    // Settled when X has left the count.
    await until(() => !w32.jobPids(job).includes(readMember(dir, 'X').pid), 10_000, 'X to leave the job');
    const listed = w32.jobPids(job); const count = w32.accounting(job);
    const inJob = Object.fromEntries(Object.entries(pids).map(([n, pid]) => [n, w32.pidInJob(pid, job)]));
    const others = listed.filter((p) => !Object.values(pids).includes(p)).map((p) => w32.imageName(p));
    const alive = running(w);
    const selfOut = !w32.pidInJob(process.pid, job);
    const t0 = Date.now();
    w32.terminateJob(job);
    const callMs = Date.now() - t0;
    const zeroMs = await until(() => w32.accounting(job).active === 0, GONE_WITHIN_MS);
    const leftAtZero = running(w); // first run: the count was 0 while processes still ran
    const listedAtZero = w32.jobPids(job).length;
    await until(() => running(w).length === 0, GONE_WITHIN_MS);
    const allEndedMs = Date.now() - t0;
    const left = running(w);
    const ok = alive.length === Object.keys(pids).length && Object.values(inJob).every(Boolean) && Object.values(pids).every((p) => listed.includes(p))
      && count.active === listed.length && selfOut && zeroMs !== undefined && left.length === 0;
    note('T1', ok ? 'PASS' : 'FAIL', 'every descendant is in the job and counted; TerminateJobObject ends them all', {
      alive, inJob, active: count.active, listed: listed.length, others, thisProcessOutside: selfOut,
      terminate: { callMs, activeReachedZeroMs: zeroMs, stillRunningWhenZero: leftAtZero, listedAtZero, allEndedMs, left },
    });
    stop(dir); closeAll(w); w32.closeHandle(job);
  });

  await attempt('T6', 'a process cannot leave the job with CREATE_BREAKAWAY_FROM_JOB', async () => {
    const dir = newDir('breakaway');
    const job = w32.createJob();
    const l = await launch({ ...treeRequest(dir), breakaway: true }, job);
    await members(dir, ['A']);
    const judge = (r) => (r?.created === false ? { outcome: 'refused', error: r.error } : { outcome: 'created', stillInJob: w32.pidInJob(r.pid, job) });
    const fromLauncher = judge(l.breakaway); // its immediate job is ours
    const fromServer = judge(readMember(dir, 'A').breakaway); // its immediate job is one of libuv's, inside ours
    const contained = [fromLauncher, fromServer].every((r) => r.outcome === 'refused' || r.stillInJob);
    note('T6', contained ? 'PASS' : 'FAIL', 'a process cannot leave the job with CREATE_BREAKAWAY_FROM_JOB', { fromLauncher, fromServer });
    w32.terminateJob(job); stop(dir); w32.closeHandle(job);
  });

  await attempt('T7', 'the job works nested under the jobs already there', async () => {
    const dir = newDir();
    const afterSpawn = w32.ownJobLimits(); // libuv has put this process in its own job by now
    const job = w32.createJob();
    const l = await launch(treeRequest(dir), job);
    note('T7', l.verified ? 'PASS' : 'FAIL', 'the job works nested under the jobs already there', { ...surroundings, ownJobAfterFirstSpawn: afterSpawn, assignedAndVerified: l.verified });
    await members(dir, ['A']);
    w32.terminateJob(job); stop(dir); w32.closeHandle(job);
  });
}

/** One T5 run: host.mjs starts a tree, is killed, and the tree is watched. */
async function crash(mode, detached) {
  const dir = newDir(...(detached ? ['with-detached'] : []));
  const host = spawn(process.execPath, [path.join(here, 'host.mjs'), dir, mode], { stdio: ['ignore', 'pipe', 'inherit'], windowsHide: true });
  try { return await crashOf(host, dir, detached); } catch (e) { host.kill('SIGKILL'); stop(dir); throw e; }
}
async function crashOf(host, dir, detached) {
  const line = await new Promise((resolve, reject) => {
    let t = ''; host.stdout.on('data', (d) => { t += d; if (t.includes('\n')) resolve(JSON.parse(t)); });
    host.once('exit', (c) => reject(new Error(`host exited early (${c})`)));
  });
  const tree = watchAll({ launcher: line.launcher, ...await members(dir, ['A', 'B', 'D', 'E', ...(detached ? ['C'] : [])]) });
  const others = watchAll(await members(dir, ['before', 'after']));
  if (running(tree).length !== Object.keys(tree).length) throw new Error('part of the tree was not running before the crash');
  const exited = new Promise((r) => host.once('exit', (code, signal) => r({ code, signal })));
  const t0 = Date.now();
  host.kill('SIGKILL'); // TerminateProcess on Windows
  await exited;
  await until(() => running(tree).length === 0, GONE_WITHIN_MS);
  const out = { ms: Date.now() - t0, survivors: running(tree), bystandersRunning: running(others).length };
  stop(dir);
  await until(() => running(tree).length + running(others).length === 0, 10_000, 'the leftovers to see the stop file');
  closeAll(tree); closeAll(others);
  return out;
}
/** `n` separate runs, AT_ONCE at a time: each has its own host, job and folder. */
async function times(n, ...a) {
  const out = []; let next = 0;
  await Promise.all(Array.from({ length: AT_ONCE }, async () => { while (next < n) { next++; out.push(await crash(...a)); } }));
  return out;
}

/**
 * T5's cause, separately: only our job's handle is closed and nothing is killed, so libuv's own
 * kill-on-close job (which our job is nested in, and which ends the tree in every crash run, even
 * with a leaked handle) cannot be what ends the tree.
 */
async function closeOnly(leak) {
  const dir = newDir('with-detached'); const holderDir = newDir();
  const job = w32.createJob();
  const l = await launch(treeRequest(dir), job);
  const tree = watchAll({ launcher: l.pid, command: l.started, ...await members(dir, ['A', 'B', 'C', 'D', 'E']) });
  if (running(tree).length !== 7) throw new Error('part of the tree was not running before the close');
  if (leak) {
    w32.makeInheritable(job);
    spawn(process.execPath, [path.join(here, 'member.mjs'), holderDir, 'holder'], { stdio: 'ignore', detached: true, windowsHide: true });
    await members(holderDir, ['holder']);
  }
  const ended = async (ms) => { const t0 = Date.now(); await until(() => running(tree).length === 0, ms); return { ms: Date.now() - t0, survivors: running(tree) }; };
  w32.closeHandle(job);
  const out = { afterOurHandleClosed: await ended(leak ? 3_000 : GONE_WITHIN_MS) };
  if (leak) { stop(holderDir); out.afterTheOtherHolderExited = await ended(GONE_WITHIN_MS); }
  stop(dir); await ended(GONE_WITHIN_MS); closeAll(tree);
  return out;
}

await attempt('T5', 'when JARVIS is killed, what it started ends', async () => {
  if (win) {
    // One after the other, and before the crash runs: another spawn meanwhile would inherit the leaked handle.
    const ourHandle = await closeOnly(false); const leakedHandle = await closeOnly(true);
    const oursAlone = ourHandle.afterOurHandleClosed.survivors.length === 0
      && leakedHandle.afterOurHandleClosed.survivors.length === 7 && leakedHandle.afterTheOtherHolderExited.survivors.length === 0;
    const contained = await times(RUNS, 'contained', true);
    const today = await times(CONTROL_RUNS, 'uncontained', true);
    const leaked = await times(CONTROL_RUNS, 'leaked', true);
    const held = contained.every((r) => r.survivors.length === 0 && r.bystandersRunning === 2);
    // Without the job something must survive, or the clean result above would prove nothing.
    const controlled = today.every((r) => r.survivors.length > 0);
    note('T5', !held ? 'FAIL' : controlled && oursAlone ? 'PASS' : 'INCONCLUSIVE', 'the kernel ends the whole tree when JARVIS is killed, and nothing else', {
      closingOnlyOurHandle: ourHandle, sameButAnotherProcessHoldsIt: leakedHandle, contained, controlWithoutOurJob: today, crashWithLeakedHandle: leaked,
    });
  } else {
    const inGroup = await times(RUNS, 'group', false);
    const withDetached = await times(CONTROL_RUNS, 'group', true);
    const held = inGroup.every((r) => r.survivors.length === 0 && r.bystandersRunning === 2);
    const controlled = withDetached.every((r) => r.survivors.join() === 'C');
    note('T5', !held ? 'FAIL' : controlled ? 'PASS' : 'INCONCLUSIVE', "the launcher ends its process group when JARVIS is killed (a member in its own session escapes: the design's stated limit)", { inGroup, withDetachedMember: withDetached });
  }
});

for (const d of dirs) { stop(d); }
await sleep(1_000);
for (const d of dirs) { try { fs.rmSync(d, { recursive: true, force: true, maxRetries: 5 }); } catch (e) { console.log(`left behind: ${d} (${e.code})`); } }
console.log(`\nSUMMARY ${JSON.stringify(results)}`);
const expected = win ? ['T23', 'T2', 'T1', 'T6', 'T7', 'T5'] : ['T23', 'T5'];
const missing = expected.filter((id) => !results.some((r) => r.id === id));
if (missing.length) console.log(`NOT RUN: ${missing.join(', ')}`);
process.exit(missing.length || results.some((r) => r.verdict !== 'PASS') ? 1 : 0);
