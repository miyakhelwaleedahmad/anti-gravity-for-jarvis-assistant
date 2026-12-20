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
 * Setup (2026-12-20 correction): as tests/devServerOwnershipTest.ts sets it up:
 * a real-path scratch folder, the same JARVIS_* settings, the working folder in
 * the scratch workspace, all tools registered, and the dev tool called through
 * toolRegistryV2.execute() with approvals answered yes. E1 is INVALID unless
 * every configured server started, gave its id and was stopped: only then were
 * ids recorded as exited servers, and only then are children spawned for it.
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
import { isProtectedSystemPath } from '../../core/workspaceRoot.js';

const OUT = path.resolve(process.env['WIN_DIAG_OUT'] ?? 'win-process-identity');
const SERVERS = Math.max(1, Number(process.env['WIN_DIAG_SERVERS'] ?? 40));
const ROUNDS = Math.max(1, Number(process.env['WIN_DIAG_ROUNDS'] ?? 20));
const FORBIDDEN_PORT = 9000; // the real JARVIS's port: never used here

// A scratch JARVIS environment, set up as tests/devServerOwnershipTest.ts does: nothing of the real JARVIS is
// read or written. The real path (Windows can give the temp folder a short 8.3 name), as the test uses.
// On Windows the user's temp folder is under AppData, which JARVIS treats as a system folder and refuses to run
// scripts in (run #2: all 40 starts "project path rejected"). tests/runAll.ts then gives the tests a folder of
// their own in the home folder; the same one is used here. JARVIS's own rules are unchanged.
const tempRoot = isProtectedSystemPath(os.tmpdir()) ? path.join(os.homedir(), '.jarvis-test-tmp') : os.tmpdir();
fs.mkdirSync(tempRoot, { recursive: true });
const base = fs.realpathSync(fs.mkdtempSync(path.join(tempRoot, 'jarvis-win-identity-')));
const workspace = path.join(base, 'jarvis');
const projects = path.join(base, 'projects');
for (const dir of [workspace, path.join(workspace, 'memory'), path.join(workspace, 'data'), projects]) fs.mkdirSync(dir, { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_PROJECT_DIRS'] = base;
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
process.env['JARVIS_DEV_SERVER_START_MS'] = '15000';
// It calls the dev tool more than 20 times a minute (the level-2 limit), as the test does.
process.env['JARVIS_TOOL_RATE_LIMITS'] = '0,0,0,0,0';
// Not set: JARVIS_TEST_DEPS. The test sets it to replace lookups; nothing is replaced here, and it has no effect
// outside tests/ anyway (replaceDevToolDeps refuses).
fs.mkdirSync(OUT, { recursive: true });
process.chdir(workspace);

const { registerAllTools } = await import('../../core/tools/index.js');
const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js');
const { approvalGate } = await import('../../security/approvalGate.js');
const dev: Record<string, any> = await import('../../tools/devTools.js');
registerAllTools();
// A stop is level 2 and would wait for an answer; the test answers yes the same way.
(approvalGate as unknown as { requestApproval: (...a: unknown[]) => Promise<boolean> }).requestApproval = async () => true;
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
// The dev tool through the registry, as the test calls it. The body is the tool's JSON: in its output, or, when
// the registry's check failed (VERIFICATION_FAILED), in `details`.
async function devCall(args: Record<string, unknown>): Promise<{ success: boolean; status?: string; body: any; text: string }> {
  try {
    const r = await toolRegistryV2.execute('dev', args) as { success: boolean; output: string; details?: string; error?: string; verification?: { status?: string } };
    let body: any = null;
    for (const raw of [r.output, r.details]) { if (body || typeof raw !== 'string') continue; try { body = JSON.parse(raw); } catch { /* a sentence */ } }
    return { success: r.success, status: r.verification?.status, body, text: [body?.error, r.error, r.output].filter((x) => typeof x === 'string').join(' ') };
  } catch (err) {
    return { success: false, body: null, text: `thrown ${(err as Error).name}` };
  }
}

// Why a server start failed, as a category only: the message itself (paths, ports, ids) is never recorded.
type StartOutcome = 'started' | 'project path rejected' | 'package file missing' | 'script missing or rejected' | 'port already occupied'
  | 'process-list lookup failed' | 'process spawn failed' | 'started but verification failed' | 'unexpected error';
function startOutcome(r: Awaited<ReturnType<typeof devCall>>): { outcome: StartOutcome; detail?: string; pid?: number } {
  const pid = typeof r.body?.pid === 'number' ? r.body.pid : undefined;
  if (pid !== undefined && r.status !== 'failed' && r.success) return { outcome: 'started', detail: r.status ?? 'unknown', pid };
  if (pid !== undefined) {
    return { outcome: 'started but verification failed', detail: /stopped at once/.test(r.text) ? 'exited at once' : /no port of its own/.test(r.text) ? 'no port of its own' : 'other' };
  }
  const s = r.text;
  if (/only in the project folders|characters a folder name/.test(s)) return { outcome: 'project path rejected' };
  if (/has no package\.json/.test(s)) return { outcome: 'package file missing' };
  if (/script|second copy/i.test(s)) return { outcome: 'script missing or rejected' };
  if (/already in use/.test(s)) return { outcome: 'port already occupied' };
  if (/process list|list processes|listeners|netstat/i.test(s)) return { outcome: 'process-list lookup failed' };
  if (/did not start|spawn|ENOENT|EACCES/.test(s)) return { outcome: 'process spawn failed' };
  return { outcome: 'unexpected error', detail: /ran out|TIMEOUT/.test(s) ? 'time ran out' : /Refused by safety policy/.test(s) ? 'registry refused' : /thrown/.test(s) ? 'exception' : 'other' };
}

const summary: Record<string, unknown> = { platform: process.platform, servers: SERVERS, rounds: ROUNDS };
let leftovers = 0;
try {
  // ── E1: reused ids (H1) ──
  console.log(`E1: ${SERVERS} servers started and stopped, then (only if all were) ${ROUNDS} rounds of children`);
  const serverIds = new Set<number>();
  const startOutcomes = new Map<string, number>();
  const stopOutcomes = new Map<string, number>();
  let fullyCycled = 0;
  for (let i = 0; i < SERVERS; i++) {
    const dir = path.join(projects, `s${i}`);
    fs.mkdirSync(dir, { recursive: true });
    const port = await freePort();
    fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name: `s${i}`, version: '1.0.0', private: true, scripts: { dev: 'node server.js' } }, null, 2));
    fs.writeFileSync(path.join(dir, 'server.js'), `require('http').createServer((q, s) => s.end('ok')).listen(${port}, '127.0.0.1', () => console.log('ready on http://localhost:${port}'));`);
    const s = startOutcome(await devCall({ action: 'start_server', project: dir, script: 'dev', port }));
    const key = s.detail ? `${s.outcome} (${s.detail})` : s.outcome;
    startOutcomes.set(key, (startOutcomes.get(key) ?? 0) + 1);
    let stopResult = 'not attempted (nothing started)';
    if (s.outcome === 'started' || s.outcome === 'started but verification failed') {
      const st = await devCall({ action: 'stop_server', project: dir });
      stopResult = st.success ? `stopped (${st.status ?? 'unknown'})` : /started no server/.test(st.text) ? 'already gone' : 'stop failed';
    }
    stopOutcomes.set(stopResult, (stopOutcomes.get(stopResult) ?? 0) + 1);
    // The id comes from the start's own result. It counts only when the start succeeded and the stop worked, and the
    // server is no longer among the running ones (a stopped server leaves that list): then its id is free for reuse.
    const pid = s.pid;
    const listed = await devCall({ action: 'servers' });
    const stillListed = Array.isArray(listed.body?.servers) && listed.body.servers.some((x: { pid?: number }) => x.pid === pid);
    const ok = s.outcome === 'started' && stopResult.startsWith('stopped') && pid !== undefined && !stillListed;
    if (ok) { serverIds.add(pid!); fullyCycled++; }
    record({ kind: 'server', i, start: s.outcome, startDetail: s.detail ?? null, stop: stopResult, idRecorded: pid !== undefined, stillListed, cycled: ok });
  }
  const e1Valid = fullyCycled === SERVERS && serverIds.size === SERVERS;
  Object.assign(summary, {
    e1Status: e1Valid ? 'VALID' : 'INVALID', e1ServersFullyCycled: fullyCycled, e1ServersRequired: SERVERS, e1DistinctIds: serverIds.size,
    e1StartOutcomes: Object.fromEntries(startOutcomes), e1StopOutcomes: Object.fromEntries(stopOutcomes),
  });

  if (!e1Valid) {
    console.log(`E1 INVALID: ${fullyCycled} of ${SERVERS} servers started, gave an id and stopped; the reused-id rounds were not run`);
  } else {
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
  }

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
  const running = Array.isArray(servers.body?.servers) ? servers.body.servers.filter((s: { running?: boolean }) => s.running).length : 0;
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
  const verdict = s.e1Status !== 'VALID'
    ? `INVALID: the prerequisite failed (${s.e1ServersFullyCycled ?? 0} of ${SERVERS} servers started, gave an id and stopped); the reused-id experiment was not conducted`
    : s.collisions === undefined ? 'INVALID: E1 did not finish'
    : s.collisions === 0 ? 'INCONCLUSIVE: the experiment ran, but no child id collided with a recorded server id'
    : s.treeMissWithoutCollision === 0 && s.collisionStartPresent === 0 ? 'H1 SUPPORTED: every collision lost its start time through processTree, and nothing else did'
    : 'H1 REFUTED: a start time was lost without a collision, or a collision kept its start time';
  const md = [
    '# Windows process-identity experiment', '',
    `Platform: ${process.platform}. Duration: ${s.seconds} s.`, '',
    `**E1 verdict:** ${verdict}`, '',
    '```json', JSON.stringify(summary, null, 2), '```', '',
  ].join('\n');
  fs.writeFileSync(path.join(OUT, 'summary.md'), md);
  console.log(md);
  process.chdir(os.tmpdir()); // Windows refuses to remove the current folder (EBUSY)
  try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* scratch folder */ }
}
// Fails only when the experiment itself is unsafe or broken: a process it started still runs.
process.exit(leftovers > 0 || (summary['leftoverServers'] as number) > 0 ? 1 : 0);
