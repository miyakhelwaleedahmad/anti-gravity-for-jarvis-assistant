/**
 * scripts/diagnostics/winProcessIdentityStress.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Windows process-identity experiment (owner-approved, 2026-12-20). Not a test:
 * it measures, writes its measurements to a folder (uploaded by
 * .github/workflows/windows-process-identity.yml, also when nothing fails), and
 * prints a summary. Background: devServerOwnershipTest section 18 lost a start
 * time in about 1 of 4 Windows CI runs. Each part tests one hypothesis
 * (investigation report, 2026-12-20):
 *
 *   E1  H1, reused ids: servers are started and stopped through the dev tool,
 *       so their ids stay recorded as exited servers; then disposable children
 *       are spawned. For each child: is its id a recorded server id, and is its
 *       start time found through processTree() (the test helpers' path) and in
 *       the process list read directly?
 *   E2  H2, Windows start-time reads: the list is read 0, 50, 300 and 1000 ms
 *       after spawning batches of 1, 5 and 20, alone or with 2 reads at once.
 *   E3  H3, the list read itself: every read's duration, completeness, timeout.
 *   E4  Processes that ended: spawned, stopped through their own handle, then
 *       looked up (exit code and signal recorded).
 *
 * Safety: only processes it starts (scratch `node` servers on free local ports,
 * never 9000, and idle `node` children); each is stopped through its own Node
 * handle or the dev tool's checked stop_server, never by a bare id; leftovers are
 * checked at the end. Recorded: ids, booleans, reason codes, timings, exit codes.
 * Never command lines, environment, paths, tokens.
 *
 * Usage: npx tsx scripts/diagnostics/winProcessIdentityStress.ts
 *   WIN_DIAG_OUT      folder for events.jsonl, summary.json, summary.md (default ./win-process-identity)
 *   WIN_DIAG_SERVERS  servers started and stopped in E1 (default 40)
 *   WIN_DIAG_ROUNDS   E1 rounds (default 20)
 */
import * as fs from 'fs';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { execFile, spawn, type ChildProcess } from 'child_process';
import { promisify } from 'util';

const OUT = path.resolve(process.env['WIN_DIAG_OUT'] ?? 'win-process-identity');
const SERVERS = Math.max(1, Number(process.env['WIN_DIAG_SERVERS'] ?? 40));
const ROUNDS = Math.max(1, Number(process.env['WIN_DIAG_ROUNDS'] ?? 20));
const FORBIDDEN_PORT = 9000; // the real JARVIS's port: never used here

// A scratch JARVIS environment, as the tests set one up: nothing of the real JARVIS is read or written.
const base = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-win-identity-'));
const workspace = path.join(base, 'jarvis');
const projects = path.join(base, 'projects');
for (const dir of [workspace, path.join(workspace, 'memory'), path.join(workspace, 'data'), projects]) fs.mkdirSync(dir, { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PROJECT_DIRS'] = base;
process.env['JARVIS_DEV_SERVER_START_MS'] = '15000';
fs.mkdirSync(OUT, { recursive: true });

const dev: Record<string, any> = await import('../../tools/devTools.js');
const processTree = dev['devToolDeps'].processTree as (pid: number) => Promise<(Set<number> & { starts?: Map<number, unknown>; table?: Map<number, { ppid: number; start?: unknown; startError?: string }> }) | undefined>;
const parse = dev['parseWin32ProcessTable'] as (text: string) => Map<number, { ppid: number; start?: string; startError?: string }>;
const WIN32_PROCESSES = dev['WIN32_PROCESSES'] as string;
const isWindows = process.platform === 'win32';

const events = fs.createWriteStream(path.join(OUT, 'events.jsonl'));
const t0 = Date.now();
const record = (e: Record<string, unknown>) => events.write(`${JSON.stringify({ t: Date.now() - t0, ...e })}\n`);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ── The process list, read directly (Windows: the dev tool's own script) ──
type Table = Map<number, { ppid: number; start?: unknown; startError?: string }>;
const reads: Array<{ ms: number; ok: boolean; entries: number; readAt: boolean; timedOut: boolean; part: string }> = [];
async function readTable(part: string): Promise<Table | undefined> {
  const began = Date.now();
  try {
    let table: Table | undefined;
    if (isWindows) {
      const { stdout } = await promisify(execFile)('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', WIN32_PROCESSES], { windowsHide: true, timeout: 10_000, maxBuffer: 16 * 1024 * 1024 });
      table = parse(stdout);
    } else {
      table = (await processTree(process.pid))?.table; // elsewhere: the dev tool's own table read
    }
    const r = { ms: Date.now() - began, ok: !!table, entries: table?.size ?? 0, readAt: !!(table as { readAt?: unknown } | undefined)?.readAt, timedOut: false, part };
    reads.push(r); record({ kind: 'read', ...r });
    return table;
  } catch (err) {
    const timedOut = (err as { killed?: boolean }).killed === true;
    const r = { ms: Date.now() - began, ok: false, entries: 0, readAt: false, timedOut, part };
    reads.push(r); record({ kind: 'read', ...r, error: (err as Error).name });
    return undefined;
  }
}

// ── Disposable processes, stopped only through their own handles ──
const children: ChildProcess[] = [];
function idle(): ChildProcess {
  const c = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore', windowsHide: true });
  children.push(c);
  return c;
}
async function stop(c: ChildProcess): Promise<{ code: number | null; signal: string | null }> {
  if (c.exitCode === null && c.signalCode === null) {
    const ended = new Promise<void>((r) => c.once('exit', () => r()));
    c.kill();
    await Promise.race([ended, sleep(5_000)]);
  }
  return { code: c.exitCode, signal: c.signalCode };
}
const reason = (table: Table | undefined, pid: number | undefined) =>
  pid === undefined ? 'no id' : !table ? 'no table' : !table.has(pid) ? 'not listed' : table.get(pid)!.start !== undefined ? undefined : table.get(pid)!.startError ?? 'no reason given';

const usedPorts = new Set<number>();
async function freePort(): Promise<number> {
  for (;;) {
    const s = net.createServer();
    await new Promise<void>((r) => s.listen(0, '127.0.0.1', () => r()));
    const p = (s.address() as net.AddressInfo).port;
    await new Promise<void>((r) => s.close(() => r()));
    if (p !== FORBIDDEN_PORT && !usedPorts.has(p)) { usedPorts.add(p); return p; }
  }
}
async function devCall(args: Record<string, unknown>): Promise<any> {
  try { return JSON.parse(await dev['devTool'].execute(args)); } catch (err) { return { success: false, error: (err as Error).name }; }
}

const summary: Record<string, unknown> = { platform: process.platform, servers: SERVERS, rounds: ROUNDS };
let leftovers = 0;
try {
  // ── E1: reused ids (H1) ──
  console.log(`E1: ${SERVERS} servers started and stopped, then ${ROUNDS} rounds of children`);
  const serverIds = new Set<number>();
  let startsFailed = 0;
  for (let i = 0; i < SERVERS; i++) {
    const dir = path.join(projects, `s${i}`);
    fs.mkdirSync(dir, { recursive: true });
    const port = await freePort();
    fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name: `s${i}`, version: '1.0.0', private: true, scripts: { dev: 'node server.js' } }));
    fs.writeFileSync(path.join(dir, 'server.js'), `require('http').createServer((q, s) => s.end('ok')).listen(${port}, '127.0.0.1', () => console.log('ready on http://localhost:${port}'));`);
    const s = await devCall({ action: 'start_server', project: dir, script: 'dev', port });
    const pid = typeof s.pid === 'number' ? s.pid : undefined;
    if (pid !== undefined) serverIds.add(pid); else startsFailed++;
    const st = await devCall({ action: 'stop_server', project: dir });
    record({ kind: 'server', i, started: s.success === true, recorded: pid !== undefined, stopped: st.success === true });
  }
  summary['e1ServersRecorded'] = serverIds.size;
  summary['e1ServerStartsWithoutId'] = startsFailed;

  let e1Children = 0, collisions = 0, treeMissWithCollision = 0, treeMissWithoutCollision = 0, collisionStartPresent = 0;
  const e1TableMiss = new Map<string, number>();
  for (let round = 0; round < ROUNDS; round++) {
    const size = [1, 5, 20][round % 3]!;
    const batch = Array.from({ length: size }, () => idle());
    const spawnedAt = Date.now();
    await sleep(300);
    const table = await readTable('E1');
    for (const c of batch) {
      e1Children++;
      const pid = c.pid;
      const collided = pid !== undefined && serverIds.has(pid);
      const tree = pid === undefined ? undefined : await processTree(pid);
      const treeStart = pid === undefined ? undefined : tree?.starts?.get(pid);
      const tableReason = reason(table, pid);
      if (tableReason) e1TableMiss.set(tableReason, (e1TableMiss.get(tableReason) ?? 0) + 1);
      if (collided) { collisions++; if (treeStart === undefined) treeMissWithCollision++; else collisionStartPresent++; }
      else if (treeStart === undefined) treeMissWithoutCollision++;
      record({ kind: 'e1', round, size, pid, collided, treeStart: treeStart !== undefined, tableStart: !tableReason, tableReason: tableReason ?? null, msAfterSpawn: Date.now() - spawnedAt });
    }
    for (const c of batch) record({ kind: 'e1-exit', pid: c.pid, ...(await stop(c)) });
  }
  Object.assign(summary, { e1Children, collisions, treeMissWithCollision, treeMissWithoutCollision, collisionStartPresent, e1TableMiss: Object.fromEntries(e1TableMiss) });

  // ── E2: start-time reads by delay, batch size and parallel reads (H2) ──
  console.log('E2: delays 0/50/300/1000 ms, batches 1/5/20, 0 or 2 reads at once');
  let e2Looked = 0;
  const e2Miss = new Map<string, number>();
  for (const delay of [0, 50, 300, 1000]) for (const size of [1, 5, 20]) for (const parallel of [0, 2]) {
    const batch = Array.from({ length: size }, () => idle());
    await sleep(delay);
    const [table] = await Promise.all([readTable('E2'), ...Array.from({ length: parallel }, () => readTable('E2-extra'))]);
    for (const c of batch) {
      e2Looked++;
      const why = reason(table, c.pid);
      if (why) e2Miss.set(`${why} @${delay}ms`, (e2Miss.get(`${why} @${delay}ms`) ?? 0) + 1);
      record({ kind: 'e2', delay, size, parallel, pid: c.pid, start: !why, reason: why ?? null });
    }
    for (const c of batch) record({ kind: 'e2-exit', pid: c.pid, ...(await stop(c)) });
  }
  Object.assign(summary, { e2Looked, e2Miss: Object.fromEntries(e2Miss) });

  // ── E4: processes that ended before the read ──
  console.log('E4: stopped, then looked up');
  const e4 = new Map<string, number>();
  for (let round = 0; round < 10; round++) {
    const batch = Array.from({ length: 5 }, () => idle());
    await sleep(300);
    const exits = await Promise.all(batch.map((c) => stop(c)));
    const table = await readTable('E4');
    batch.forEach((c, i) => {
      const why = reason(table, c.pid) ?? 'still listed with a start';
      e4.set(why, (e4.get(why) ?? 0) + 1);
      record({ kind: 'e4', round, pid: c.pid, ...exits[i], reason: why });
    });
  }
  summary['e4'] = Object.fromEntries(e4);
} finally {
  // ── Leftovers: every child stopped through its own handle; every server stopped through stop_server ──
  for (const c of children) await stop(c);
  leftovers = children.filter((c) => c.exitCode === null && c.signalCode === null).length;
  const servers = await devCall({ action: 'servers' });
  const running = Array.isArray(servers.servers) ? servers.servers.filter((s: { running?: boolean }) => s.running).length : 0;
  summary['leftoverChildren'] = leftovers;
  summary['leftoverServers'] = running;
  // ── E3: the list reads (H3) ──
  const okReads = reads.filter((r) => r.ok);
  Object.assign(summary, {
    reads: reads.length, readsFailed: reads.length - okReads.length, readsTimedOut: reads.filter((r) => r.timedOut).length,
    readMsMax: Math.max(0, ...reads.map((r) => r.ms)), readMsMedian: okReads.map((r) => r.ms).sort((a, b) => a - b)[Math.floor(okReads.length / 2)] ?? null,
    readsWithoutTime: okReads.filter((r) => isWindows && !r.readAt).length, seconds: Math.round((Date.now() - t0) / 1000),
  });
  await new Promise<void>((r) => events.end(() => r()));
  fs.writeFileSync(path.join(OUT, 'summary.json'), JSON.stringify(summary, null, 2));
  const s = summary as Record<string, any>;
  const verdict = s.collisions === undefined ? 'E1 did not finish'
    : s.collisions === 0 ? 'H1 inconclusive: no id collided with a recorded server id'
    : s.treeMissWithoutCollision === 0 && s.collisionStartPresent === 0 ? 'H1 supported: every collision lost its start through processTree, and nothing else did'
    : 'H1 refuted or incomplete: see treeMissWithoutCollision and collisionStartPresent';
  const md = [
    '# Windows process-identity experiment', '',
    `Platform: ${process.platform}. Duration: ${s.seconds} s.`, '',
    `**E1 verdict:** ${verdict}`, '',
    '```json', JSON.stringify(summary, null, 2), '```', '',
  ].join('\n');
  fs.writeFileSync(path.join(OUT, 'summary.md'), md);
  console.log(md);
  try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* scratch folder */ }
}
// Fails only when the experiment itself is unsafe or broken: a process it started still runs.
process.exit(leftovers > 0 || (summary['leftoverServers'] as number) > 0 ? 1 : 0);
