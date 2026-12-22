/**
 * tests/devServerOwnershipTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-15: a typed "pnpm run dev" reached the dev tool, which
 * started `pnpm run dev` in JARVIS's own folder (a second JARVIS) and reported
 * "it answers on port 9000 (HTTP 426)": port 9000 is the running JARVIS's own
 * bridge, mentioned in the new process's output. Any port the output named
 * counted once something answered on it.
 *
 *  1. JARVIS's own folder: its server scripts (and any script that runs
 *     jarvis.ts) are refused; nothing is started. Its test script still runs.
 *  2. A port that answered before the start does not count, even when the new
 *     process names it; the result says it was already in use.
 *  3. A new port held by another process (not the started one or its
 *     children) does not count.
 *  4. A real server on a new port: verified, the process holding it is the
 *     started one or one of its children.
 *  5. When the system cannot say which process holds the port: not verified
 *     (unverifiable), never "verified".
 *  6. A race: a port listed with no owner (its socket closed between the two
 *     reads) is never accepted, whether it still answers or has closed. The
 *     test closes the port on cue (no timer) and holds a listener of its own,
 *     so it runs the same where other sockets' owners cannot be read.
 *  7. A socket held by several processes: the server's when any holder is the
 *     started process or its child; not when all holders are elsewhere.
 *  8. The call's time budget: a start that finds no port of its own ends as a
 *     clean failure when the budget runs out, never "outcome unknown", and the
 *     started process is gone.
 *  9. The test hook: devToolDeps can be replaced only by a test, started from
 *     the tests folder with JARVIS_TEST_DEPS=1; the variable alone (a program
 *     started elsewhere, as JARVIS from jarvis.ts) enables nothing.
 * 10. Windows: listening ports read from netstat's structure, not the word
 *     LISTENING (translated on non-English Windows): English, German, French
 *     and Japanese output give the same ports and processes.
 * 11. Stopping: the first kill (the started process through Node's handle, or
 *     its process group) is bounded in time, and the
 *     whole started tree is checked afterwards; a child that survived is
 *     stopped; one that cannot be stopped is reported; when the tree cannot be
 *     read, the stop is unverifiable, never verified. A stop that worked is
 *     verified on Linux only; elsewhere unverifiable (owner's decision,
 *     2026-12-17: processes that detached themselves cannot be ruled out).
 * 12. Processes that detached themselves (review, 2026-12-17): a child started
 *     in the SIGTERM handler, a grandchild whose parent had exited, one in the
 *     server's group that ignores SIGTERM (with and without an environment).
 *     Never "verified" while one runs; on
 *     Linux each start_server child carries a marker, one per start, and they
 *     are found by it and stopped, also one the first search missed (the
 *     search runs again after the stop). The marker search: exact entry only, same
 *     user, started after the server, nothing printed or returned; incomplete
 *     → unverifiable. "run" children do not get the marker.
 * 13. A child JARVIS may not stop (EPERM) is still running, never "stopped";
 *     one whose state cannot be read makes the stop unverifiable; an
 *     unreadable process entry makes the tree unreadable.
 * 14. A call cancelled while the start is checked is not reported as started,
 *     and the server is stopped; one already cancelled starts nothing.
 * 15. stop_server reacts to the call's budget: a definite result, never
 *     "outcome unknown", even for two servers whose kill never returns.
 * 16. Server scripts that reach jarvis.ts through other scripts (npm/pnpm/yarn
 *     aliases, run-p/npm-run-all/concurrently, pre/post scripts) are refused.
 * 17. A process id given again: once the started process has exited, its id is
 *     not signalled; on Windows a process named as a child is the server's only
 *     if it is younger than its parent.
 * 18. Only the recorded process is stopped: a stop names a process by id and
 *     start time and acts through a handle (Linux pidfd, Windows .NET handle).
 *     A running one is stopped; an ended one is not; A's record with B holding
 *     the id is refused (simulated, and on Linux as root a real reuse in a new
 *     process-id namespace); no start time: not stopped; the started process
 *     only through Node's handle; another user's: denied. The test's own
 *     cleanup finds its processes by a token and stops them the same way.
 * 19. Ownership and identity (review, 2026-12-18): a stale parent id older
 *     than the server, a reused id whose new owner starts processes, and
 *     missing creation times never make a process the server's; a process
 *     group is attributed only while the server is verified; Windows creation
 *     times compared in full (100 ns) with the parent id, no tolerance; on
 *     Linux an id and start ticks alone never allow a stop (a same-tick reuser
 *     shares them): pidfds held from discovery do, also across a real
 *     same-tick reuse. Genuine descendants are still found.
 *
 * Real processes: small node servers in temporary projects. Nothing else runs.
 */

import { spawn, spawnSync } from 'child_process';
import * as fs from 'fs';
import { createRequire } from 'module';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath, pathToFileURL } from 'url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devown-')));
const workspace = path.join(base, 'jarvis');
const projects = path.join(base, 'projects');
for (const dir of [workspace, path.join(workspace, 'memory'), path.join(workspace, 'data'), projects]) fs.mkdirSync(dir, { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
// The project folders hold JARVIS's own folder too, as on a PC where the repo sits among the projects.
process.env['JARVIS_PROJECT_DIRS'] = base;
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
process.env['JARVIS_DEV_SERVER_START_MS'] = '15000';
// This test calls the dev tool more than 20 times a minute (the level-2 limit); it tests the tool, not the limit.
process.env['JARVIS_TOOL_RATE_LIMITS'] = '0,0,0,0,0';
// The dev tool's lookups may be replaced only when this is set (section 9).
process.env['JARVIS_TEST_DEPS'] = '1';
// This file is about a server that runs without a Windows job (with one: tests/serverContainmentTest.ts).
process.env['JARVIS_DEV_CONTAINMENT'] = 'off';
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
  try { body = JSON.parse(r.output); } catch { /* not JSON */ }
  return { ...r, body };
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const listen = async (port = 0): Promise<net.Server> => {
  const s = net.createServer((c) => c.end());
  await new Promise<void>((r) => s.listen(port, '127.0.0.1', () => r()));
  return s;
};
const portOf = (s: net.Server) => (s.address() as net.AddressInfo).port;
// A port is free only when picked; the kernel can give the same port to two picks in a row
// (seen in CI: one test server then listened twice on it and exited with EADDRINUSE), so a port
// already handed out in this run is never handed out again.
const handedOut = new Set<number>();
const freePort = async (): Promise<number> => {
  for (;;) {
    const s = await listen(); const p = portOf(s); await new Promise((r) => s.close(r));
    if (!handedOut.has(p)) { handedOut.add(p); return p; }
  }
};
function project(name: string, scripts: Record<string, string>, files: Record<string, string> = {}): string {
  const dir = path.join(projects, name);
  fs.mkdirSync(dir, { recursive: true });
  const tagged = Object.fromEntries(Object.entries(scripts).map(([k, v]) => [k, /^node\s/.test(v) ? `${v} ${TOKEN}` : v]));
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', private: true, scripts: tagged }, null, 2));
  for (const [file, text] of Object.entries(files)) fs.writeFileSync(path.join(dir, file), text);
  return dir;
}
const servers = async () => (await run({ action: 'servers' })).body?.servers ?? [];
const startedPids: number[] = [];
const isAlive = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };
// Ended: gone, or on Linux a zombie (an orphan's new parent, process 1, collected
// them 1.3-1.6 s after the kill here). A process still running never counts.
const ended = (pid: number) => {
  if (!isAlive(pid)) return true;
  if (process.platform !== 'linux') return false;
  try { const st = fs.readFileSync(`/proc/${pid}/stat`, 'utf8'); return st.slice(st.lastIndexOf(')') + 2, st.lastIndexOf(')') + 3) === 'Z'; } catch { return true; }
};
const endsWithin = async (pid: number, ms = 5_000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) if (ended(pid)) return true;
  return ended(pid);
};
/**
 * What a stop that worked reports (owner's decision, 2026-12-18, replacing the
 * one of 2026-12-17): unverifiable on every platform until a server's processes
 * are contained (Linux cgroups, Windows Job Objects). Every process JARVIS found
 * and tracked is confirmed terminated; complete cleanup cannot be verified.
 */
const stopStatus = 'unverifiable';

/**
 * Every process this test starts carries TOKEN on its command line (2026-12-17,
 * after a Windows CI runner was lost): the cleanup stops only processes it can
 * show are this test's, by that token and the start time read with it, through
 * the dev tool's identity-checked stop. It never kills a bare process id: on
 * Windows an id that ended is soon another program's.
 */
const TOKEN = `jarvis-devown-${process.pid}-${Date.now().toString(36)}`;
const procStart = (pid: number): number | undefined => {
  try { const st = fs.readFileSync(`/proc/${pid}/stat`, 'utf8'); return st.slice(st.lastIndexOf(')') + 2, st.lastIndexOf(')') + 3) === 'Z' ? undefined : Number(st.slice(st.lastIndexOf(')') + 2).split(' ')[19]); } catch { return undefined; }
};
/** This test's processes still running: id and start time (none on macOS, which cannot give one). */
async function ownProcesses(): Promise<Array<{ pid: number; start?: number | string; ppid?: number }>> {
  if (process.platform === 'linux') {
    const out: Array<{ pid: number; start?: number | string; ppid?: number }> = [];
    for (const d of fs.readdirSync('/proc')) {
      if (!/^\d+$/.test(d) || Number(d) === process.pid) continue;
      let cmd = '';
      try { cmd = fs.readFileSync(`/proc/${d}/cmdline`, 'latin1'); } catch { continue; }
      const start = cmd.includes(TOKEN) ? procStart(Number(d)) : undefined;
      if (start !== undefined) out.push({ pid: Number(d), start });
    }
    return out;
  }
  if (process.platform === 'win32') {
    const r = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
      `Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -like '*${TOKEN}*' } | ForEach-Object { $s = ''; try { $s = [System.Diagnostics.Process]::GetProcessById([int]$_.ProcessId).StartTime.ToFileTimeUtc() } catch {}; "$($_.ProcessId),$($_.ParentProcessId),$s" }`],
      { encoding: 'utf8', timeout: 60_000, windowsHide: true });
    return `${r.stdout ?? ''}`.split(/\r?\n/).map((l) => /^(\d+),(\d+),(\d*)$/.exec(l.trim())).filter((m): m is RegExpExecArray => !!m)
      .map((m) => ({ pid: Number(m[1]), ppid: Number(m[2]), ...(m[3] ? { start: m[3] } : {}) }));
  }
  const r = spawnSync('ps', ['-A', '-o', 'pid=,command='], { encoding: 'utf8' });
  return `${r.stdout ?? ''}`.split('\n').filter((l) => l.includes(TOKEN)).map((l) => ({ pid: Number(l.trim().split(/\s+/)[0]) })).filter((p) => p.pid !== process.pid);
}
/**
 * Stops this test's processes (only `only`, when given), identity-checked; never
 * a bare id. Linux: a pidfd is taken for each (its start ticks checked as it is
 * taken) and the stop goes through it; Windows: creation time and parent id
 * checked on a handle.
 */
async function sweep(only?: Array<number | undefined>): Promise<void> {
  const own = (await ownProcesses()).filter((p) => p.start !== undefined && (!only || only.includes(p.pid)));
  if (!own.length) return;
  try {
    if (process.platform === 'linux') {
      const binder = typeof devTools['openProcessBinder'] === 'function' ? await devTools['openProcessBinder']() : undefined;
      if (!binder) return;
      try {
        const bound = await binder.bind(own.map((p) => ({ pid: p.pid, start: p.start as number })));
        const keys = own.map((p) => `${p.pid}:${p.start}`).filter((k) => bound.get(k) === 'bound');
        if (keys.length) await binder.kill(keys);
      } finally {
        binder.close();
      }
    } else if (typeof devTools['devToolDeps']?.terminate === 'function') {
      await devTools['devToolDeps'].terminate(own);
    }
  } catch { /* reported by the leftover check */ }
}
// A test process's start time and parent, as section 18 reads them (2026-12-21): from the process table that
// processTree() returns, not from its `starts`. `starts` holds only the tree's members, and when Windows gives a
// test process the id of a server this run started and stopped, processTree() treats the id as that exited server
// and leaves it out (Windows experiment run #3: 3 of 3 such ids lost their start time there, and no other
// process did; section 18 failed this way in about 1 Windows run in 4). Section 18 reads the entry while the
// process runs and this test holds its handle, so the id is still that process's.
type TreeRead = (Set<number> & { starts?: Map<number, number | string>; table?: Map<number, { ppid: number; start?: number | string; startError?: string }> }) | undefined;
function processEntry(tree: TreeRead, pid: number): { start?: number | string; ppid?: number; startError?: string; listed: boolean } {
  const entry = tree?.table?.get(pid);
  return { start: entry?.start, ppid: entry?.ppid, startError: entry?.startError, listed: !!entry };
}
/** Whether a child this test holds has exited within `ms` (its handle: no id is looked up). */
const exitedWithin = (c: { exitCode: number | null; signalCode: string | null; once: (e: 'exit', f: () => void) => unknown }, ms: number) =>
  new Promise<boolean>((resolve) => {
    if (c.exitCode !== null || c.signalCode !== null) { resolve(true); return; }
    const t = setTimeout(() => resolve(false), ms);
    c.once('exit', () => { clearTimeout(t); resolve(true); });
  });

try {
  // ── 1. JARVIS's own folder ────────────────────────────────────────────────
  console.log('\n--- 1. JARVIS\'s own folder ---');
  fs.writeFileSync(path.join(workspace, 'package.json'), JSON.stringify({
    name: 'jarvis', private: true,
    // "serve" names no jarvis file: only the own-folder rule refuses it.
    scripts: { dev: 'tsx jarvis.ts', start: 'node jarvis.js', serve: 'node server.js', test: 'node -e "console.log(\'own tests ok\')"' },
  }, null, 2));
  for (const script of ['dev', 'start', 'serve']) {
    const r = await run({ action: 'start_server', project: workspace, script });
    ok(`start_server "${script}" in JARVIS's own folder: refused`, !r.success && /second (?:copy|JARVIS)/i.test(r.output), r.output.slice(0, 160));
  }
  ok('…nothing was started', (await servers()).length === 0, JSON.stringify(await servers()));
  const own = typeof devTools['scriptProblem'] === 'function' ? devTools['scriptProblem'](workspace, 'dev', 'server') : 'no scriptProblem';
  ok('scriptProblem says so too (the risk engine uses it)', typeof own === 'string' && /second (?:copy|JARVIS)/i.test(own), String(own));
  const other = project('runs-jarvis', { dev: 'tsx ../../jarvis/jarvis.ts' });
  const viaScript = await run({ action: 'start_server', project: other, script: 'dev' });
  ok('a server script in another folder that runs jarvis.ts: refused', !viaScript.success && /second (?:copy|JARVIS)/i.test(viaScript.output), viaScript.output.slice(0, 160));
  const ownTest = await run({ action: 'run', project: workspace, script: 'test' });
  ok('JARVIS\'s own test script still runs', ownTest.success && /own tests ok/.test(ownTest.body?.output ?? ''), ownTest.output.slice(0, 160));

  // ── 2. A port that answered before the start ──────────────────────────────
  console.log('\n--- 2. A port that answered before the start ---');
  const existing = await listen();
  const taken = portOf(existing);
  const liar = project('liar', { dev: 'node liar.js' }, {
    'liar.js': `console.log('ready on http://127.0.0.1:${taken}'); setInterval(() => {}, 1000);`,
  });
  let r = await run({ action: 'start_server', project: liar, script: 'dev' });
  if (r.body?.pid) startedPids.push(r.body.pid);
  ok('a server naming a port that already answered: not verified', r.verification?.status !== 'verified', `${r.verification?.status}: ${r.verification?.evidence}`);
  ok('…not reported as started', !r.success, r.output.slice(0, 200));
  ok('…the result says that port was already in use before the start', new RegExp(`${taken}.*(?:already|before)`).test(r.output), r.output.slice(0, 240));
  existing.close();

  // ── 3. A new port held by another process ─────────────────────────────────
  console.log('\n--- 3. A new port held by another process ---');
  const decoyPort = await freePort();
  const marker = path.join(base, 'decoy-started');
  const decoy = project('decoy', { dev: 'node decoy.js' }, {
    'decoy.js': `require('fs').writeFileSync(${JSON.stringify(marker)}, 'x'); console.log('ready on http://localhost:${decoyPort}'); setInterval(() => {}, 1000);`,
  });
  let impostor: net.Server | undefined;
  const opening = (async () => {
    for (let i = 0; i < 300 && !fs.existsSync(marker); i++) await sleep(50);
    impostor = await listen(decoyPort); // this test process: not the started process or its child
  })();
  r = await run({ action: 'start_server', project: decoy, script: 'dev' });
  await opening;
  if (r.body?.pid) startedPids.push(r.body.pid);
  ok('a new port opened by another process: not verified', r.verification?.status !== 'verified', `${r.verification?.status}: ${r.verification?.evidence}`);
  ok('…not reported as started', !r.success, r.output.slice(0, 200));
  impostor?.close();

  // ── 4. A real server on a new port ────────────────────────────────────────
  console.log('\n--- 4. A real server on a new port ---');
  const web = project('web', { dev: 'node server.js' }, {
    'server.js': `const http = require('http');
      const s = http.createServer((q, a) => a.end('hi')).listen(0, '127.0.0.1', () => console.log('ready on http://localhost:' + s.address().port));`,
  });
  r = await run({ action: 'start_server', project: web, script: 'dev' });
  if (r.body?.pid) startedPids.push(r.body.pid);
  ok('a server on a port of its own: started and verified', r.success && r.verification?.status === 'verified', `${r.verification?.status}: ${r.verification?.evidence ?? r.output.slice(0, 160)}`);
  ok('…the check names the process that holds the port', /process \d+/.test(r.verification?.evidence ?? ''), r.verification?.evidence);
  ok('…and it answers', !!r.body?.port && (await fetch(`http://127.0.0.1:${r.body.port}/`).then((x) => x.text()).catch(() => '')) === 'hi', String(r.body?.port));
  await run({ action: 'stop_server', project: web });

  // ── 5. The system cannot say which process holds the port ─────────────────
  console.log('\n--- 5. Owner unknown ---');
  const replace = devTools['replaceDevToolDeps'];
  ok('replaceDevToolDeps exists (the test hook)', typeof replace === 'function');
  if (typeof replace === 'function') {
    const restore = replace({ listeners: async () => undefined });
    try {
      r = await run({ action: 'start_server', project: web, script: 'dev' });
      if (r.body?.pid) startedPids.push(r.body.pid);
      ok('owner unknown: not "verified"', r.verification?.status !== 'verified', `${r.verification?.status}: ${r.verification?.evidence}`);
      ok('…unverifiable, saying why', r.verification?.status === 'unverifiable' && /could not (?:confirm|tell)/i.test(r.verification?.evidence ?? ''), r.verification?.evidence);
    } finally {
      restore();
    }
    await run({ action: 'stop_server', project: web });
  }

  // ── 6. A race: listed with no owner ───────────────────────────────────────
  console.log('\n--- 6. A port listed with no owner ---');
  if (typeof replace === 'function') {
    // Deterministic (2026-12-17 review): no timer decides when the port closes,
    // and the run does not depend on other listeners. A listener this test holds
    // has a known owner wherever the test runs; without one, a machine where no
    // other socket's owner can be read (a non-root CI user; an empty network)
    // looked unable to report owners at all, and the port was accepted as
    // unverifiable (seen in an empty network namespace: 40/42).
    const sentinel = await listen();
    const sentinelPort = portOf(sentinel);
    const real = devTools['devToolDeps'].listeners;
    const closeVia = (control: number) => new Promise<void>((resolve) => {
      const c = net.connect(control, '127.0.0.1');
      c.once('data', () => { c.destroy(); resolve(); });
      c.once('error', () => resolve());
    });
    for (const closesOnLookup of [true, false]) {
      const flickerPort = await freePort();
      const controlPort = await freePort();
      const dir = project(closesOnLookup ? 'flicker' : 'ownerless', { dev: 'node flicker.js' }, {
        // Listens until told (a connection to its control port), then closes the port and keeps running.
        'flicker.js': `const net = require('net');
          const s = net.createServer((c) => c.end()).listen(${flickerPort}, '127.0.0.1', () => {
            net.createServer((c) => { s.close(); c.end('closed'); }).listen(${controlPort}, '127.0.0.1', () => console.log('ready on http://localhost:${flickerPort}'));
          });
          setInterval(() => {}, 1000);`,
      });
      let listed = 0;
      // Only when the real list has the port (so not in the snapshot before the start):
      // listed with no owner; in the first case its socket closes between the two reads.
      const restore = replace({ listeners: async (signal?: AbortSignal) => {
        const m = await real(signal);
        if (m?.has(flickerPort)) {
          listed++;
          if (closesOnLookup && listed === 1) await closeVia(controlPort);
          m.set(flickerPort, []);
        }
        m?.set(sentinelPort, [process.pid]);
        return m;
      } });
      try {
        r = await run({ action: 'start_server', project: dir, script: 'dev' });
        if (r.body?.pid) startedPids.push(r.body.pid);
        if (closesOnLookup) {
          ok('a port listed with no owner, while it answers and after it closed: never accepted', !r.success && r.verification?.status !== 'verified' && r.verification?.status !== 'unverifiable',
            `${r.verification?.status}: ${(r.verification?.evidence ?? r.output).slice(0, 160)}`);
          ok('…for that reason, not because the port was in use before the start', /no port of its own answered/.test(r.output) && !/already in use before/.test(r.output), r.output.slice(0, 200));
          ok('…and the race really ran: a lookup saw the port listed, then it closed', listed >= 1, `lookups that listed it: ${listed}`);
        } else {
          ok('a port that stays listed with no owner, while it answers: never accepted', !r.success && r.verification?.status !== 'verified' && r.verification?.status !== 'unverifiable' && /no port of its own answered/.test(r.output),
            `${r.verification?.status}: ${(r.verification?.evidence ?? r.output).slice(0, 160)}`);
          ok('…looked at again, not given up after one read', listed >= 2, `lookups that listed it: ${listed}`);
        }
      } finally {
        restore();
      }
    }
    sentinel.close();
  }

  // ── 7. A socket held by several processes ─────────────────────────────────
  console.log('\n--- 7. A socket held by several processes ---');
  if (typeof replace === 'function') {
    const shared = project('shared', { dev: 'node shared.js' }, {
      'shared.js': `const s = require('http').createServer((q, a) => a.end('hi')).listen(Number(process.env.PORT), '127.0.0.1', () => console.log('ready on http://localhost:' + process.env.PORT));`,
    });
    const real = devTools['devToolDeps'].listeners;
    let sharedPort = await freePort();
    // Also held by this test process (outside the started tree): the server's still.
    let restore = replace({ listeners: async () => { const m = await real(); const h = m?.get(sharedPort); if (h) m!.set(sharedPort, [process.pid, ...h]); return m; } });
    try {
      r = await run({ action: 'start_server', project: shared, script: 'dev', port: sharedPort });
      if (r.body?.pid) startedPids.push(r.body.pid);
      ok('held by the started server and by another process: verified', r.success && r.verification?.status === 'verified', `${r.verification?.status}: ${r.verification?.evidence ?? r.output.slice(0, 160)}`);
    } finally {
      restore();
    }
    await run({ action: 'stop_server', project: shared });
    sharedPort = await freePort();
    // Every holder elsewhere: not the server's.
    restore = replace({ listeners: async () => { const m = await real(); if (m?.get(sharedPort)) m.set(sharedPort, [process.pid]); return m; } });
    try {
      r = await run({ action: 'start_server', project: shared, script: 'dev', port: sharedPort });
      if (r.body?.pid) startedPids.push(r.body.pid);
      ok('every holder outside the started tree: not verified, not started', !r.success && r.verification?.status !== 'verified', `${r.verification?.status}: ${(r.verification?.evidence ?? r.output).slice(0, 160)}`);
    } finally {
      restore();
    }
  }

  // ── 8. The call's time budget ─────────────────────────────────────────────
  console.log('\n--- 8. The time budget ---');
  {
    const silent = project('silent', { dev: 'node silent.js' }, { 'silent.js': 'setInterval(() => {}, 1000);' });
    process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'] = '4000';
    const t0 = Date.now();
    try {
      r = await run({ action: 'start_server', project: silent, script: 'dev' });
    } finally {
      delete process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'];
    }
    const took = Date.now() - t0;
    // A failed check comes back as the registry's text; the process is named in it.
    // The started process is named either way: "JARVIS stopped it (process N)" or "JARVIS could not stop process(es) N, …".
    const silentPid: number | undefined = r.body?.pid ?? (Number((/process (\d+)\)/.exec(r.output) ?? /could not stop process(?:es)? (\d+)/.exec(r.output))?.[1]) || undefined);
    if (silentPid) startedPids.push(silentPid);
    ok('no port of its own before the budget ends: a clean failure, not "outcome unknown"', !r.success && !/outcome unknown/i.test(r.output) && took < 9_000, `${took} ms: ${r.output.slice(0, 200)}`);
    let gone = true;
    try { if (silentPid) { process.kill(silentPid, 0); gone = false; } } catch { /* gone */ }
    ok('…and the started process is gone', !!silentPid && gone, String(silentPid));
  }

  // ── 9. The test hook ──────────────────────────────────────────────────────
  console.log('\n--- 9. The test hook ---');
  if (typeof replace === 'function') {
    delete process.env['JARVIS_TEST_DEPS'];
    let refused = false;
    try { replace({ listeners: async () => undefined }); } catch { refused = true; }
    ok('outside tests, replaceDevToolDeps refuses', refused);
    const deps = devTools['devToolDeps'];
    const before = deps.listeners;
    try { deps.listeners = async () => undefined; } catch { /* frozen */ }
    ok('…and devToolDeps cannot be changed directly', deps.listeners === before);
    process.env['JARVIS_TEST_DEPS'] = '1';
    // Production: a program not started from the tests folder (JARVIS starts from
    // jarvis.ts), with the variable set. A separate process, started outside tests/.
    const entry = path.join(base, 'not-a-test.mts');
    const devToolsUrl = pathToFileURL(path.join(repo, 'tools', 'devTools.ts')).href;
    fs.writeFileSync(entry, `const { replaceDevToolDeps } = await import(${JSON.stringify(devToolsUrl)});
      try { replaceDevToolDeps({ listeners: async () => undefined }); console.log('HOOK:allowed'); } catch { console.log('HOOK:refused'); }
      process.exit(0);`);
    const tsxCli = createRequire(import.meta.url).resolve('tsx/cli');
    const child = spawnSync(process.execPath, [tsxCli, entry], {
      cwd: repo, encoding: 'utf8', timeout: 60_000,
      env: { ...process.env, JARVIS_TEST_DEPS: '1', JARVIS_WORKSPACE_ROOT: workspace, JARVIS_DATA_ROOT: workspace },
    });
    const said = /HOOK:(allowed|refused)/.exec(`${child.stdout}`)?.[1];
    ok('with JARVIS_TEST_DEPS=1 but not started from the tests folder: refused', said === 'refused', said ?? `${child.stdout} ${child.stderr}`.slice(0, 200));
  }

  // ── 10. Windows netstat, whatever its language ────────────────────────────
  console.log('\n--- 10. Windows netstat, whatever its language ---');
  {
    const parse = devTools['parseNetstatListeners'];
    ok('parseNetstatListeners exists', typeof parse === 'function');
    const rows = (state: Record<string, string>) => [
      `  Proto  ${state['head']}`,
      `  TCP    0.0.0.0:135            0.0.0.0:0              ${state['listen']}       1012`,
      `  TCP    127.0.0.1:9000         0.0.0.0:0              ${state['listen']}       4321`,
      `  TCP    127.0.0.1:9000         127.0.0.1:55001        ${state['est']}     4321`,
      `  TCP    192.168.1.5:50000      52.1.2.3:443           ${state['wait']}       0`,
      `  TCP    [::]:445               [::]:0                 ${state['listen']}       4`,
      `  TCP    [::1]:3000             [::]:0                 ${state['listen']}       777`,
      `  TCP    [::1]:3000             [::1]:60001            ${state['est']}     777`,
      '',
      'garbage line without columns',
    ].join('\r\n');
    const languages: Record<string, Record<string, string>> = {
      English: { head: 'Local Address          Foreign Address        State           PID', listen: 'LISTENING', est: 'ESTABLISHED', wait: 'TIME_WAIT' },
      German: { head: 'Lokale Adresse         Remoteadresse          Status          PID', listen: 'ABHÖREN', est: 'HERGESTELLT', wait: 'WARTEND' },
      French: { head: 'Adresse locale         Adresse distante       État            PID', listen: 'ÉCOUTE', est: 'ÉTABLI', wait: 'TIME_WAIT' },
      Japanese: { head: 'ローカル アドレス        外部アドレス           状態            PID', listen: '待ち受け中', est: '確立', wait: 'TIME_WAIT' },
    };
    const want = JSON.stringify([[135, [1012]], [445, [4]], [3000, [777]], [9000, [4321]]]);
    for (const [lang, words] of Object.entries(languages)) {
      const got = typeof parse === 'function' ? parse(rows(words)) : undefined;
      const flat = got ? JSON.stringify([...got.entries()].sort((a: any, b: any) => a[0] - b[0])) : 'none';
      ok(`${lang} netstat: the same listening ports and processes`, flat === want, flat);
    }
    const none = typeof parse === 'function' ? parse('  TCP    10.0.0.2:51000    10.0.0.9:443    ESTABLISHED    55\r\n') : undefined;
    ok('connections (remote port not 0) are never listening ports', !!none && none.size === 0, JSON.stringify(none && [...none]));
  }

  // ── 11. Stopping the whole started tree ───────────────────────────────────
  console.log('\n--- 11. Stopping the whole started tree ---');
  {
    const family = project('family', { dev: 'node family.js' }, {
      // A server that starts a detached child of its own, as some dev servers do,
      // and writes that child's process id for the test.
      'family.js': `const { spawn } = require('child_process');
        const kid = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', '${TOKEN}'], { detached: true, stdio: 'ignore' });
        kid.unref();
        require('fs').writeFileSync('kid.pid', String(kid.pid));
        require('http').createServer((q, a) => a.end('hi')).listen(Number(process.env.PORT), '127.0.0.1', () => console.log('ready on http://localhost:' + process.env.PORT));`,
    });
    const kidFile = path.join(family, 'kid.pid');
    const startFamily = async () => {
      fs.rmSync(kidFile, { force: true });
      const s = await run({ action: 'start_server', project: family, script: 'dev', port: await freePort() });
      if (s.body?.pid) startedPids.push(s.body.pid);
      for (let i = 0; i < 50 && !fs.existsSync(kidFile); i++) await sleep(100);
      const kid = Number(fs.readFileSync(kidFile, 'utf8'));
      startedPids.push(kid);
      return { s, kid };
    };

    // 11a. A detached child: stopped too, and the stop says it was checked.
    let { s, kid } = await startFamily();
    ok('11a. the family server started (verified)', s.success && s.verification?.status === 'verified', s.verification?.evidence ?? s.output.slice(0, 160));
    let r = await run({ action: 'stop_server', project: family });
    ok(`11a. stop_server: ${stopStatus}`, r.success && r.verification?.status === stopStatus, r.verification?.evidence ?? r.output.slice(0, 200));
    const kidEnded = await endsWithin(kid);
    ok('11a. …and the detached child is gone too', kidEnded, `child ${kid} ${kidEnded ? 'ended' : 'still running'}`);

    // 11b. The first kill never returns: bounded, then each process is stopped.
    const replace = devTools['replaceDevToolDeps'];
    const hasKill = typeof replace === 'function' && 'killTree' in (devTools['devToolDeps'] ?? {});
    ok('11b. the kill step can be replaced for this test (devToolDeps.killTree)', hasKill);
    if (hasKill) {
      ({ s, kid } = await startFamily());
      const root = s.body?.pid;
      let restore = replace({ killTree: () => new Promise<void>(() => { /* never returns */ }) });
      const t0 = Date.now();
      try { r = await run({ action: 'stop_server', project: family }); } finally { restore(); }
      const took = Date.now() - t0;
      ok('11b. a kill command that never returns: the stop still ends, within its limit', took < 12_000, `${took} ms`);
      const rootEnded = await endsWithin(root);
      const kidEnded = await endsWithin(kid);
      ok('11b. …and the server and its child are gone (each stopped directly)', rootEnded && kidEnded && r.success && r.verification?.status === stopStatus,
        `root ${rootEnded ? 'ended' : 'running'}, child ${kidEnded ? 'ended' : 'running'}: ${r.verification?.evidence ?? r.output.slice(0, 160)}`);

      // 11c. Nothing can stop it: reported, never verified.
      ({ s, kid } = await startFamily());
      restore = replace({ killTree: async () => {}, terminate: async () => new Map() });
      try { r = await run({ action: 'stop_server', project: family }); } finally { restore(); }
      ok('11c. a process that cannot be stopped: not verified, said to be still running', !r.success && /still running/.test(r.output), (r.verification?.evidence ?? r.output).slice(0, 200));
      r = await run({ action: 'stop_server', project: family });
      ok('11c. …stopped afterwards with the real kill (the test cleans up)', r.success && await endsWithin(kid), (r.verification?.evidence ?? r.output).slice(0, 160));

      // 11d. The tree cannot be read: the stop is not verified.
      ({ s, kid } = await startFamily());
      restore = replace({ processTree: async () => undefined });
      try { r = await run({ action: 'stop_server', project: family }); } finally { restore(); }
      // Windows CI (2026-12-19): stopping cmd.exe does not stop its children, so without a tree the server's own
      // process keeps the port: then the stop is failed ("port still open"), never unverifiable or verified.
      const ev11d = r.verification?.evidence ?? '';
      const honest11d = r.verification?.status === 'unverifiable' || (process.platform === 'win32' && r.verification?.status === 'failed' && /port still open/.test(ev11d));
      ok('11d. child processes cannot be checked: never verified; unverifiable (on Windows failed while the server\'s child keeps the port)', honest11d && /could not check/i.test(ev11d), `${r.verification?.status}: ${ev11d || r.output.slice(0, 160)}`);
      await sweep([kid]);
    }
  }

  // Shared by sections 12-17.
  const listenJs = `require('http').createServer((q, a) => a.end('hi')).listen(Number(process.env.PORT), '127.0.0.1', () => console.log('ready on http://localhost:' + process.env.PORT));`;
  const deps: Record<string, any> = devTools['devToolDeps'] ?? {};
  const MARK = devTools['DEV_SERVER_MARKER'];
  const readPid = async (file: string) => {
    for (let i = 0; i < 80 && !fs.existsSync(file); i++) await sleep(100);
    return fs.existsSync(file) ? Number(fs.readFileSync(file, 'utf8')) : undefined;
  };
  const tsxCli = createRequire(import.meta.url).resolve('tsx/cli');
  const startIn = async (dir: string) => {
    const s = await run({ action: 'start_server', project: dir, script: 'dev', port: await freePort() });
    if (s.body?.pid) startedPids.push(s.body.pid);
    return s;
  };
  const evidence = (x: any) => String(x.verification?.evidence ?? x.output ?? '');

  // ── 12. Processes that detached themselves ────────────────────────────────
  console.log('\n--- 12. Processes that detached themselves (start marker) ---');
  {
    ok('12. the start marker\'s name is exported (DEV_SERVER_MARKER)', MARK === 'JARVIS_DEV_SERVER_ID', String(MARK));
    /** Starts a server, waits until its child exists (and `ready` holds), stops it; how it went. */
    const escape = async (name: string, files: Record<string, string>, ready?: (dir: string) => Promise<void>) => {
      const dir = project(name, { dev: 'node server.js' }, files);
      const s = await startIn(dir);
      await ready?.(dir);
      const r = await run({ action: 'stop_server', project: dir });
      const kid = await readPid(path.join(dir, 'kid.pid'));
      if (kid) startedPids.push(kid);
      return { s, r, kid, kidEnded: kid !== undefined && await endsWithin(kid) };
    };
    const judge = async (label: string, x: Awaited<ReturnType<typeof escape>>) => {
      const st = x.r.verification?.status;
      const said = `child ${x.kid} ${x.kidEnded ? 'ended' : 'RUNNING'}; ${st}: ${evidence(x.r).slice(0, 220)}`;
      ok(`${label}: the server started`, x.s.success, evidence(x.s).slice(0, 160));
      ok(`${label}: never "verified" while the child still runs`, x.kid !== undefined && (st !== 'verified' || x.kidEnded), said);
      if (process.platform === 'linux') ok(`${label}: Linux, found (start marker or process group) and stopped: every tracked process confirmed terminated, the stop unverifiable`, x.kidEnded && st === 'unverifiable' && x.r.body?.stops?.[0]?.trackedCleanupVerified === true, said);
      else ok(`${label}: ${process.platform}, cannot be ruled out, so not verified`, st === 'unverifiable' || st === 'failed', said);
      if (x.kid && !x.kidEnded) await sweep([x.kid]);
    };
    /** The middle process of a double start: starts the child, writes both ids, exits. */
    const middle = (detached: boolean, kidCode: string, clearEnv = false) => JSON.stringify(
      `const k = require('child_process').spawn(process.execPath, ['-e', ${JSON.stringify(kidCode)}, ${JSON.stringify(TOKEN)}], { detached: ${detached}, stdio: 'ignore'${clearEnv ? ', env: {}' : ''} }); k.unref();
       require('fs').writeFileSync('kid.pid', String(k.pid)); require('fs').writeFileSync('mid.pid', String(process.pid));`);
    const middleGone = async (dir: string) => {
      const mid = await readPid(path.join(dir, 'mid.pid'));
      if (mid) await endsWithin(mid);
    };
    if (process.platform !== 'win32') {
      // 12a. Created after the tree was read: in the SIGTERM handler, in a new session.
      await judge('12a. a detached child started while the server was being stopped', await escape('late', { 'server.js': `${listenJs}
        process.on('SIGTERM', () => { const k = require('child_process').spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', '${TOKEN}'], { detached: true, stdio: 'ignore' }); k.unref(); require('fs').writeFileSync('kid.pid', String(k.pid)); process.exit(0); });` }));
    }
    // 12b. Its parent had exited before the stop (a double start): no parent chain leads to it.
    await judge('12b. a detached grandchild whose parent had already exited', await escape('orphan', { 'server.js': `${listenJs}
      require('child_process').spawn(process.execPath, ['-e', ${middle(true, 'setInterval(() => {}, 1000)')}, '${TOKEN}'], { stdio: 'ignore' });` }, middleGone));
    if (process.platform !== 'win32') {
      // 12c. Still in the server's process group, ignores SIGTERM, not in the tree read before the kill.
      await judge('12c. a grandchild in the server\'s group that ignores SIGTERM', await escape('stubborn', { 'server.js': `${listenJs}
        require('child_process').spawn(process.execPath, ['-e', ${middle(false, "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)")}, '${TOKEN}'], { stdio: 'ignore' });` }, middleGone));
      // 12c'. The same, with its environment cleared (no marker): only the group search finds it.
      await judge('12c\'. a grandchild in the server\'s group, with no environment, that ignores SIGTERM', await escape('stubborn-bare', { 'server.js': `${listenJs}
        require('child_process').spawn(process.execPath, ['-e', ${middle(false, "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)", true)}, '${TOKEN}'], { stdio: 'ignore' });` }, middleGone));
    }

    // 12h. A process that appeared just after the searches (simulated: the search before
    // the kill and the first after it miss it) is found by the search that runs again.
    if (typeof replace === 'function' && typeof deps.relatedProcesses === 'function') {
      const realRelated = deps.relatedProcesses;
      let searches = 0;
      const restore = replace({ relatedProcesses: async (...a: any[]) => (++searches <= 2 ? { pids: [], complete: true } : realRelated(...a)) });
      try {
        await judge('12h. a detached grandchild the first search missed', await escape('missed', { 'server.js': `${listenJs}
          require('child_process').spawn(process.execPath, ['-e', ${middle(true, 'setInterval(() => {}, 1000)')}, '${TOKEN}'], { stdio: 'ignore' });` }, middleGone));
      } finally {
        restore();
      }
    }

    // 12d. The search for marked processes is incomplete: unverifiable.
    ok('12d. the marker search can be replaced for this test (devToolDeps.relatedProcesses)', typeof replace === 'function' && typeof deps.relatedProcesses === 'function');
    if (typeof replace === 'function' && typeof deps.relatedProcesses === 'function') {
      const dir = project('blind', { dev: 'node server.js' }, { 'server.js': listenJs });
      await startIn(dir);
      const restore = replace({ relatedProcesses: async () => ({ pids: [], complete: false, reason: 'the test made the inspection incomplete' }) });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
      ok('12d. some processes could not be inspected: unverifiable, never verified, saying why', r.success && r.verification?.status === 'unverifiable'
        && /not fully checked/.test(evidence(r)) && /inspection incomplete/.test(evidence(r)), `${r.verification?.status}: ${evidence(r).slice(0, 220)}`);
    }

    // 12e/12f. The facts reported one by one; the marker: one per start, only for start_server.
    {
      const dir = project('facts', { dev: 'node server.js' }, { 'server.js': `require('fs').writeFileSync('marker.txt', process.env.JARVIS_DEV_SERVER_ID || 'unset'); ${listenJs}` });
      const markers: string[] = [];
      for (let round = 0; round < 2; round++) {
        fs.rmSync(path.join(dir, 'marker.txt'), { force: true });
        const s = await startIn(dir);
        for (let i = 0; i < 50 && !fs.existsSync(path.join(dir, 'marker.txt')); i++) await sleep(100);
        const m = fs.existsSync(path.join(dir, 'marker.txt')) ? fs.readFileSync(path.join(dir, 'marker.txt'), 'utf8') : 'missing';
        markers.push(m);
        const r = await run({ action: 'stop_server', project: dir });
        if (round === 0) {
          const st = r.body?.stops?.[0];
          ok('12e. the stop reports the root process, the port and the process tree separately', !!st && st.rootEnded === true && st.portClosed === true && typeof st.trackedCleanupVerified === 'boolean' && st.workloadCleanupVerified === false
            && /root process ended/.test(evidence(r)) && /port closed/.test(evidence(r)) && /confirmed terminated/.test(evidence(r)), `${JSON.stringify(st)} | ${evidence(r).slice(0, 220)}`);
          ok(`12e. …every tracked process confirmed terminated, complete cleanup not verified (${stopStatus})`, st?.trackedCleanupVerified === true && r.verification?.status === stopStatus, `${r.verification?.status}: ${evidence(r).slice(0, 200)}`);
        }
        ok(`12f. the marker is in no result (start ${round + 1})`, m.length > 8 && !s.output.includes(m) && !r.output.includes(m), m === 'missing' ? 'marker.txt missing' : 'checked');
      }
      ok('12f. a start_server child has the marker, a new one for each start', markers.every((m) => /^[0-9a-f]{32}$/.test(m)) && markers[0] !== markers[1], markers.map((m) => (m.length === 32 ? `${m.slice(0, 4)}…` : m)).join(', '));
      ok('12f. …and JARVIS\'s own environment does not', process.env['JARVIS_DEV_SERVER_ID'] === undefined);
      const runDir = project('runmark', { test: 'node mark.js' }, { 'mark.js': `require('fs').writeFileSync('run-marker.txt', process.env.JARVIS_DEV_SERVER_ID ? 'set' : 'unset');` });
      const rr = await run({ action: 'run', project: runDir, script: 'test' });
      const got = fs.existsSync(path.join(runDir, 'run-marker.txt')) ? fs.readFileSync(path.join(runDir, 'run-marker.txt'), 'utf8') : 'missing';
      ok('12f. a script run with "run" (tests, builds) does not get the marker', rr.success && got === 'unset', `${got}: ${rr.output.slice(0, 120)}`);
    }

    // 12g. How the search reads other processes (Linux): the safeguards.
    const envHas = devTools['envHasMarker'];
    ok('12g. envHasMarker exists', typeof envHas === 'function');
    if (typeof envHas === 'function') {
      const m = 'ab'.repeat(16);
      const b = Buffer.from(`A=1\0JARVIS_DEV_SERVER_ID=${m}\0B=2\0`);
      ok('12g. envHasMarker: the exact entry is found, and the buffer is cleared afterwards', envHas(b, 'JARVIS_DEV_SERVER_ID', m) === true && b.every((x: number) => x === 0));
      const cases: Array<[string, string, boolean]> = [
        ['the first entry, nothing after it', `JARVIS_DEV_SERVER_ID=${m}`, true],
        ['a longer value', `JARVIS_DEV_SERVER_ID=${m}ff\0`, false],
        ['another variable whose name ends with it', `XJARVIS_DEV_SERVER_ID=${m}\0`, false],
        ['inside another variable\'s value', `OTHER=JARVIS_DEV_SERVER_ID=${m}\0`, false],
        ['no marker at all', 'PATH=/bin\0HOME=/root\0', false],
      ];
      for (const [label, text, want] of cases) {
        const buf = Buffer.from(text);
        ok(`12g. envHasMarker, ${label}: ${want}`, envHas(buf, 'JARVIS_DEV_SERVER_ID', m) === want && buf.every((x: number) => x === 0));
      }
    }
    if (process.platform === 'linux' && typeof deps.relatedProcesses === 'function') {
      const { spawn } = await import('child_process');
      const crypto = await import('crypto');
      const marker = crypto.randomBytes(16).toString('hex');
      const secret = `planted-secret-${crypto.randomBytes(8).toString('hex')}`;
      const decoys: Array<{ kill: (s: NodeJS.Signals) => boolean }> = [];
      const spawnWith = (env: Record<string, string>, extra: Record<string, unknown> = {}) => {
        const c = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', TOKEN], { env, stdio: 'ignore', ...extra });
        decoys.push(c);
        return c.pid!;
      };
      const exact = spawnWith({ JARVIS_DEV_SERVER_ID: marker, SECRET_TOKEN: secret });
      const longer = spawnWith({ JARVIS_DEV_SERVER_ID: `${marker}ab` });
      const inside = spawnWith({ OTHER: `JARVIS_DEV_SERVER_ID=${marker}` });
      const suffix = spawnWith({ XJARVIS_DEV_SERVER_ID: marker });
      let foreign: number | undefined;
      if (process.getuid?.() === 0) {
        try { foreign = spawnWith({ JARVIS_DEV_SERVER_ID: marker }, { uid: 65534, gid: 65534 }); } catch { foreign = undefined; }
      }
      await sleep(400);
      const startOf = (pid: number) => Number(fs.readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')[1]!.split(' ')[19]);
      const since = Math.min(...[exact, longer, inside, suffix].map(startOf));
      const noGroup = 4_195_000; // no process group has this id
      // Everything written while the search runs, to show nothing of any environment is printed.
      const said: string[] = [];
      const saved = { log: console.log, error: console.error, warn: console.warn, info: console.info, debug: console.debug, out: process.stdout.write, err: process.stderr.write };
      const keep = (...a: unknown[]) => { said.push(a.map(String).join(' ')); };
      let found: any, later: any, blocked: any, vanished: any;
      Object.assign(console, { log: keep, error: keep, warn: keep, info: keep, debug: keep });
      (process.stdout as any).write = (c: unknown) => { said.push(String(c)); return true; };
      (process.stderr as any).write = (c: unknown) => { said.push(String(c)); return true; };
      try {
        found = await deps.relatedProcesses(noGroup, marker, since);
        later = await deps.relatedProcesses(noGroup, marker, startOf(exact) + 1);
        const failing = (pid: number, code: string) => (p: string) => {
          if (p === `/proc/${pid}/environ`) throw Object.assign(new Error(code), { code });
          return fs.readFileSync(p);
        };
        blocked = await deps.relatedProcesses(noGroup, marker, since, undefined, failing(exact, 'EACCES'));
        vanished = await deps.relatedProcesses(noGroup, marker, since, undefined, failing(longer, 'ENOENT'));
      } finally {
        Object.assign(console, { log: saved.log, error: saved.error, warn: saved.warn, info: saved.info, debug: saved.debug });
        (process.stdout as any).write = saved.out;
        (process.stderr as any).write = saved.err;
      }
      ok('12g. a same-user process started after the server, with the exact marker: found, search complete', found?.pids?.includes(exact) && found?.complete === true, JSON.stringify(found));
      ok('12g. …a longer value, another name, or the marker inside another value: not matched', ![longer, inside, suffix].some((p) => found?.pids?.includes(p)), JSON.stringify(found?.pids));
      ok('12g. …a process started before the server: not considered', !later?.pids?.includes(exact), JSON.stringify(later?.pids));
      ok('12g. …an environment that cannot be read: the search is incomplete', blocked?.complete === false, JSON.stringify(blocked));
      ok('12g. …a process that ended during the search: still complete', vanished?.complete === true, JSON.stringify(vanished));
      ok('12g. …nothing of any environment is printed or returned', !said.join('\n').includes(secret) && !said.join('\n').includes(marker)
        && ![found, later, blocked, vanished].some((x) => JSON.stringify(x).includes(secret) || JSON.stringify(x).includes(marker)), `${said.length} lines written during the search`);
      if (foreign !== undefined) {
        ok('12g. …another user\'s process with the marker: not inspected, not counted, the search still complete', !found?.pids?.includes(foreign) && found?.complete === true, JSON.stringify(found));
      } else {
        console.log('  SKIP: 12g, another user\'s process (needs root to start one)');
      }
      for (const c of decoys) c.kill('SIGKILL'); // through the handles this test holds
    } else if (process.platform !== 'linux') {
      console.log(`  SKIP: 12g, the marker search over real processes (Linux only; ${process.platform} reports unverifiable instead)`);
    }
  }

  // ── 13. Processes JARVIS may not stop, or cannot inspect ──────────────────
  console.log('\n--- 13. Processes JARVIS may not stop, or cannot inspect ---');
  {
    ok('13. devToolDeps.processState exists', typeof deps.processState === 'function');
    if (typeof deps.processState === 'function') {
      ok('13a. a process that does not exist: gone', deps.processState(4_195_001) === 'gone', String(deps.processState(4_195_001)));
      ok('13a. a running process: running', deps.processState(process.pid) === 'running', String(deps.processState(process.pid)));
      if (process.platform !== 'win32') {
        let state: string | undefined;
        if (process.getuid?.() !== 0) {
          state = deps.processState(1);
        } else {
          // Root may signal any process: ask from a program running as another user.
          const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devown-state-'));
          fs.chmodSync(dir, 0o755);
          fs.chownSync(dir, 65534, 65534); // its own folder: tsx writes its cache there
          const entry = path.join(dir, 'state.mts');
          fs.writeFileSync(entry, `const { devToolDeps } = await import(${JSON.stringify(pathToFileURL(path.join(repo, 'tools', 'devTools.ts')).href)});
            console.log('STATE:' + devToolDeps.processState(1)); process.exit(0);`);
          fs.chmodSync(entry, 0o644);
          const child = spawnSync(process.execPath, [tsxCli, entry], {
            cwd: dir, encoding: 'utf8', timeout: 60_000, uid: 65534, gid: 65534,
            env: { PATH: process.env['PATH'] ?? '', HOME: dir, TMPDIR: dir, JARVIS_WORKSPACE_ROOT: dir, JARVIS_DATA_ROOT: dir },
          });
          state = /STATE:(\w+)/.exec(`${child.stdout}`)?.[1] ?? `none: ${`${child.stdout}${child.stderr}`.slice(-200)}`;
          fs.rmSync(dir, { recursive: true, force: true });
        }
        ok('13a. a process of another user (EPERM): denied, still running, never gone', state === 'denied', String(state));
      }
    }
    if (typeof replace === 'function' && typeof deps.processState === 'function') {
      const family = project('family13', { dev: 'node family.js' }, {
        'family.js': `const { spawn } = require('child_process');
          const kid = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', '${TOKEN}'], { detached: true, stdio: 'ignore' });
          kid.unref();
          require('fs').writeFileSync('kid.pid', String(kid.pid));
          ${listenJs}`,
      });
      const realState = deps.processState;
      // Owner's decision (2026-12-18): a known owned process still running is a failure; one whose
      // end JARVIS cannot confirm is asked through the handle JARVIS holds (and stopped through it),
      // and only when no handle can answer is the stop unverifiable, naming it.
      // 13b: EPERM as it really is: its state reads "denied" and a stop through its handle is denied too
      // (step 7, 2026-12-19: since then the handle is asked first, so the kill is simulated as denied as well).
      // 13f: "denied" by its id, but its handle shows it ended (its id now names another user's process).
      const realTerminate13 = deps.terminate;
      const cases = [
        { name: '13b', as: 'denied' as const, noHelper: false, denyKill: true },
        ...(process.platform === 'linux' ? [{ name: '13f', as: 'denied' as const, noHelper: false }] : []),
        { name: '13c', as: 'unknown' as const, noHelper: false },
        ...(process.platform === 'linux' ? [{ name: '13c\'', as: 'unknown' as const, noHelper: true }, { name: '13e', as: undefined, noHelper: true }] : []),
      ];
      for (const c of cases) {
        fs.rmSync(path.join(family, 'kid.pid'), { force: true });
        await startIn(family);
        const kid = await readPid(path.join(family, 'kid.pid'));
        if (kid) startedPids.push(kid);
        const restore = replace({
          processState: (pid: number) => (pid === kid && c.as ? c.as : realState(pid)),
          ...((c as any).denyKill ? {
            terminate: async (targets: any[], ...rest: any[]) => {
              const out = new Map<number, string>();
              for (const [p, o] of await realTerminate13(targets.filter((x) => x.pid !== kid), ...rest)) out.set(p, o);
              for (const x of targets.filter((y) => y.pid === kid)) out.set(x.pid, 'denied');
              return out;
            },
          } : {}),
        });
        const savedPath = process.env['PATH'];
        let r: any;
        try {
          if (c.noHelper) process.env['PATH'] = ''; // no python3: no pidfd can be taken, no handle can answer
          r = await run({ action: 'stop_server', project: family });
        } finally { process.env['PATH'] = savedPath; restore(); }
        const said = `${r.verification?.status}: ${evidence(r).slice(0, 260)} | ${JSON.stringify(r.body?.stops?.[0]?.processes ?? null).slice(0, 300)}`;
        const kidRec = r.body?.stops?.[0]?.processes?.find((p: any) => p.pid === kid);
        if (c.name === '13b') {
          ok('13b. a child JARVIS may not stop (EPERM: it exists): failed, reported still running', !r.success && r.verification?.status === 'failed' && /still running/.test(evidence(r)) && new RegExp(`${kid}`).test(evidence(r)) && /may not stop/.test(evidence(r)), said);
        } else if (c.name === '13f') {
          const kidEnded = kid !== undefined && await endsWithin(kid);
          ok('13f. "denied" by its id, but its held pidfd shows it ended: confirmed, not "may not stop"', kidEnded && r.success && r.verification?.status === 'unverifiable'
            && kidRec?.terminated === 'confirmed' && kidRec?.evidence === 'pidfd' && !/may not stop/.test(evidence(r)), said);
        } else if (c.name === '13c') {
          if (process.platform === 'linux' || process.platform === 'win32') {
            const kidEnded = kid !== undefined && await endsWithin(kid);
            ok('13c. a child whose state cannot be read: asked through its handle, stopped through it, confirmed', r.success && r.verification?.status === 'unverifiable' && kidEnded
              && kidRec?.terminated === 'confirmed' && kidRec?.evidence === (process.platform === 'linux' ? 'pidfd' : 'win-handle') && r.body?.stops?.[0]?.trackedCleanupVerified === true, said);
          }
        } else if (c.name === '13c\'') {
          ok('13c\'. state unreadable and no handle to ask: unverifiable (not failed: not known to run), naming it', r.success && r.verification?.status === 'unverifiable'
            && kidRec?.terminated === 'unconfirmed' && r.body?.stops?.[0]?.trackedCleanupVerified === false
            && new RegExp(`could not confirm that process ${kid} ended`).test(evidence(r)) && !/: stopped,/.test(evidence(r)), said);
        } else {
          ok('13e. its identity cannot be established (no handle), the id still answers: unverifiable, naming it, never stopped by the bare id', r.success && r.verification?.status === 'unverifiable'
            && kidRec?.terminated === 'unconfirmed' && r.body?.stops?.[0]?.trackedCleanupVerified === false
            && new RegExp(`could not confirm by a handle that process ${kid} was the same process`).test(evidence(r)) && kid !== undefined && !ended(kid), said);
        }
        await sweep([kid]);
        await run({ action: 'stop_server', project: family }).catch(() => undefined);
      }
    }
    // 13g. The started process's state cannot be read and it was not stopped: Node has not seen it exit, so it
    // is still there; its own entry says "running", as the text does (step 7, 2026-12-19).
    if (typeof replace === 'function' && typeof deps.processState === 'function') {
      const dir13g = project('root13g', { dev: 'node server.js' }, { 'server.js': listenJs });
      const s13 = await startIn(dir13g);
      const root13 = s13.body?.pid as number;
      const realState13g = deps.processState;
      const restore = replace({ processState: (pid: number) => (pid === root13 ? 'unknown' : realState13g(pid)), killTree: async () => {}, terminate: async () => new Map() });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir13g }); } finally { restore(); }
      ok('13g. a started process not stopped, its state unreadable: failed, "still running"', !r.success && r.verification?.status === 'failed' && /still running/.test(evidence(r)), `${r.verification?.status}: ${evidence(r).slice(0, 200)}`);
      // The entry itself is visible only when the result is not failed (the registry keeps one sentence then),
      // so it is read from the tool directly.
      const restore2 = replace({ processState: (pid: number) => (pid === root13 ? 'unknown' : realState13g(pid)), killTree: async () => {}, terminate: async () => new Map() });
      let body: any;
      try { body = JSON.parse(await devTools['devTool'].execute({ action: 'stop_server', pid: root13 })); } finally { restore2(); }
      const entry = body?.stops?.[0]?.processes?.find((p: any) => p.role === 'root');
      ok('13g. …and its own entry agrees: "running" (Node holds it and has not seen it exit), not "unconfirmed"', entry?.terminated === 'running', JSON.stringify(entry));
      await run({ action: 'stop_server', project: dir13g }).catch(() => undefined);
      if (!(await endsWithin(root13, 3_000))) await sweep([root13]);
    }
    if (process.platform === 'linux' && typeof deps.processTree === 'function') {
      const failing = (pid: number, code: string) => (p: string) => {
        if (p === `/proc/${pid}/stat`) throw Object.assign(new Error(code), { code });
        return fs.readFileSync(p);
      };
      const partial = await deps.processTree(process.pid, undefined, failing(1, 'EACCES'));
      ok('13d. a process whose entry cannot be read (not ended): the tree cannot be read', partial === undefined, String(partial && [...partial]));
      const vanished = await deps.processTree(process.pid, undefined, failing(1, 'ENOENT'));
      ok('13d. …one that ended during the read: the tree is still read', vanished instanceof Set && vanished.has(process.pid), String(vanished && [...vanished].length));
    }
  }

  // ── 14. The call is cancelled while the start is being checked ────────────
  console.log('\n--- 14. Cancelled during the start ---');
  if (typeof replace === 'function') {
    const tool = devTools['devTool'];
    const direct = async (args: Record<string, unknown>, signal: AbortSignal) => JSON.parse(await tool.execute(args, signal));
    const realL = deps.listeners;
    const realT = deps.processTree;
    for (const where of ['listeners', 'processTree'] as const) {
      const dir = project(`cancel-${where}`, { dev: 'node server.js' }, { 'server.js': listenJs });
      const ac = new AbortController();
      let calls = 0;
      const restore = replace(where === 'listeners'
        // As Windows netstat does when the signal ends it: the lookup returns nothing.
        ? { listeners: async (sig?: AbortSignal) => { if (++calls === 1) return realL(sig); ac.abort(); return undefined; } }
        : { processTree: async (root: number, sig?: AbortSignal) => { const t = await realT(root, sig); ac.abort(); return t; } });
      let b: any;
      try { b = await direct({ action: 'start_server', project: dir, script: 'dev', port: await freePort() }, ac.signal); } finally { restore(); }
      if (b?.pid) startedPids.push(b.pid);
      ok(`14. cancelled during the ${where} lookup: not reported as started`, ac.signal.aborted && b?.check?.status === 'failed' && /time for this step ran out/.test(b?.check?.evidence ?? ''),
        `${b?.check?.status}: ${(b?.check?.evidence ?? b?.error ?? '').slice(0, 200)}`);
      const stopped = !!b?.pid && await endsWithin(b.pid) && !(await servers()).some((s: any) => s.pid === b.pid);
      ok('14. …and the server is stopped, not left running', stopped, String(b?.pid));
    }
    const dir = project('cancel-before', { dev: 'node server.js' }, { 'server.js': `require('fs').writeFileSync('started.txt', '1'); ${listenJs}` });
    const ac = new AbortController();
    ac.abort();
    const count = (await servers()).length;
    const b = await direct({ action: 'start_server', project: dir, script: 'dev', port: await freePort() }, ac.signal);
    await sleep(1500);
    ok('14. a call already cancelled: nothing is started', b?.success === false && !fs.existsSync(path.join(dir, 'started.txt')) && (await servers()).length === count, JSON.stringify(b).slice(0, 200));
  }

  // ── 15. stop_server within the call's time budget ─────────────────────────
  console.log('\n--- 15. stop_server within the time budget ---');
  if (typeof replace === 'function') {
    const dir = project('slowstop', { dev: 'node server.js' }, { 'server.js': `process.on('SIGTERM', () => {}); ${listenJs}` });
    const pids: number[] = [];
    for (let i = 0; i < 2; i++) { const s = await startIn(dir); if (s.body?.pid) pids.push(s.body.pid); }
    ok('15. (setup) two servers started in one project', pids.length === 2, String(pids));
    process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'] = '3000';
    process.env['JARVIS_TOOL_STOP_GRACE_MS'] = '2000';
    // The kill command never returns: each server waits for its limits.
    const restore = replace({ killTree: () => new Promise<void>(() => { /* never returns */ }) });
    const t0 = Date.now();
    let r: any;
    try { r = await run({ action: 'stop_server', project: dir }); } finally {
      restore();
      delete process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'];
      delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
    }
    const took = Date.now() - t0;
    ok('15. a stop that would take longer than the budget: a definite result, never "outcome unknown"', !/outcome unknown/i.test(r.output) && !!r.verification, `${took} ms: ${r.output.slice(0, 220)}`);
    let allGone = true;
    for (const p of pids) allGone = (await endsWithin(p)) && allGone;
    ok('15. …and both servers are gone', allGone, String(pids));
    ok('15. …the result says the time ran out, or that the stop was checked in full', /time for this step ran out/.test(evidence(r)) || r.verification?.status === stopStatus, `${r.verification?.status}: ${evidence(r).slice(0, 220)}`);
  }

  // ── 16. Scripts that reach jarvis.ts through other scripts ────────────────
  console.log('\n--- 16. Scripts that reach jarvis.ts through other scripts ---');
  {
    const sp = devTools['scriptProblem'];
    const J = 'tsx ../../jarvis/jarvis.ts';
    const cases: Array<[string, Record<string, string>, boolean]> = [
      ['npm run alias', { dev: 'npm run boot', boot: J }, true],
      ['npm run-script alias', { dev: 'npm run-script boot', boot: J }, true],
      ['pnpm run alias', { dev: 'pnpm run boot', boot: J }, true],
      ['pnpm shorthand', { dev: 'pnpm boot', boot: J }, true],
      ['yarn shorthand', { dev: 'yarn boot', boot: J }, true],
      ['two levels', { dev: 'npm run a', a: 'npm run b', b: J }, true],
      ['run-p with names', { dev: 'run-p web boot', web: 'vite', boot: J }, true],
      ['npm-run-all with a pattern', { dev: 'npm-run-all --parallel boot:*', 'boot:jarvis': J }, true],
      ['concurrently npm:', { dev: 'concurrently "npm:web" "npm:boot"', web: 'vite', boot: J }, true],
      ['a predev script (npm runs it first)', { predev: J, dev: 'node server.js' }, true],
      ['a postdev script', { dev: 'node server.js', postdev: J }, true],
      ['the pre script of an alias', { dev: 'npm run boot', boot: 'node x.js', preboot: J }, true],
      ['a harmless alias', { dev: 'npm run build && vite', build: 'tsc' }, false],
      ['its own name as an argument', { dev: 'vite --mode dev' }, false],
      ['a cycle', { dev: 'npm run a', a: 'npm run dev' }, false],
    ];
    // Deeper than JARVIS follows, ending in a harmless command: it cannot be checked, so it is refused.
    const deep: Record<string, string> = { dev: 'npm run s1' };
    for (let i = 1; i < 14; i++) deep[`s${i}`] = `npm run s${i + 1}`;
    deep['s14'] = 'vite';
    cases.push(['14 levels deep (more than are followed), ending in vite', deep, true]);
    for (const [label, scripts, refuse] of cases) {
      const dir = project(`alias-${label.replace(/\W+/g, '-')}`, scripts);
      const t0 = Date.now();
      const p = typeof sp === 'function' ? sp(dir, 'dev', 'server') : 'no scriptProblem';
      const took = Date.now() - t0;
      ok(`16. ${label}: ${refuse ? 'refused' : 'allowed'}`, (refuse ? typeof p === 'string' && /second copy/.test(p) : p === undefined) && took < 1_000, `${took} ms: ${p}`);
    }
    const aliasDir = project('alias-tool', { dev: 'npm run boot', boot: J });
    const before = (await servers()).length;
    const r = await run({ action: 'start_server', project: aliasDir, script: 'dev' });
    ok('16. start_server on an alias of jarvis.ts: refused, nothing started', !r.success && /second copy/.test(r.output) && /"boot"/.test(r.output) && (await servers()).length === before, r.output.slice(0, 200));
  }

  // ── 17. A process id given to a new process (Windows) ─────────────────────
  console.log('\n--- 17. A process id used again ---');
  {
    const parseWin = devTools['parseWin32ProcessTable'];
    const treeFrom = devTools['treeFrom'];
    ok('17. parseWin32ProcessTable and treeFrom exist', typeof parseWin === 'function' && typeof treeFrom === 'function');
    if (typeof parseWin === 'function' && typeof treeFrom === 'function') {
      // pid,ppid,created (full FILETIME digits; empty when Windows gives none, as for the System process).
      const t = parseWin('NOW,133795000999999999\r\n100,4,133795000000000000\r\n101,100,133795000000011000\r\n\r\nnot a row\r\n102,101,133795000000012000\r\n4,0,\r\n');
      ok('17. the Windows process table: process, parent and creation time', t.size === 4 && t.get(101)?.ppid === 100 && t.get(102)?.start === '133795000000012000' && t.get(4)?.start === undefined, JSON.stringify([...t]));
      const sorted = (s: Set<number>) => JSON.stringify([...s].sort((a, b) => a - b));
      // The started process 100 (created at 1000) has ended; Windows gave id 100 to a new
      // process (created at 5000), which started 103. 104 is the server's own orphan.
      // 105 names 101 as its parent but is older than 101: that id belonged to another process.
      const table = new Map<number, { ppid: number; start?: number }>([
        [100, { ppid: 7, start: 5000 }], [101, { ppid: 100, start: 1100 }], [102, { ppid: 101, start: 1200 }],
        [103, { ppid: 100, start: 5100 }], [104, { ppid: 100, start: 2000 }], [105, { ppid: 101, start: 900 }],
      ]);
      // (Review 2026-12-18: an exited root's orphans are taken only inside its lifetime, here 1000-3000.)
      ok('17. the started process ended and its id was given again: the new process and its children are not the server\'s',
        sorted(treeFrom(table, 100, { rootExited: true, rootCreated: 1000, rootAliveAt: 3000 })) === '[101,102,104]', sorted(treeFrom(table, 100, { rootExited: true, rootCreated: 1000, rootAliveAt: 3000 })));
      // Exited, and nothing has its id now: only a process started while it lived (Windows
      // keeps parent ids) is its orphan; one started after it exited names an id that came
      // and went. Without that window, none.
      const gone = new Map<number, { ppid: number; start?: number }>([[201, { ppid: 100, start: 1500 }], [202, { ppid: 100, start: 9000 }], [203, { ppid: 201, start: 1600 }]]);
      ok('17. exited, its id unused: only children started while it lived', sorted(treeFrom(gone, 100, { rootExited: true, rootCreated: 1000, rootAliveAt: 3000 })) === '[201,203]',
        sorted(treeFrom(gone, 100, { rootExited: true, rootCreated: 1000, rootAliveAt: 3000 })));
      ok('17. …and without that window, none', treeFrom(gone, 100, { rootExited: true }).size === 0, sorted(treeFrom(gone, 100, { rootExited: true })));
      const alive = new Map(table);
      alive.set(100, { ppid: 7, start: 1000 });
      ok('17. while it runs: it and every younger descendant; never an older process naming a reused parent',
        sorted(treeFrom(alive, 100, { rootExited: false })) === '[100,101,102,103,104]', sorted(treeFrom(alive, 100, { rootExited: false })));
    }
    if (typeof replace === 'function' && typeof deps.processState === 'function') {
      // Live: once the started process has exited, its id is never signalled, even if
      // something runs under that id again (simulated: the id still reads as running).
      const dir = project('reuse', { dev: 'node server.js' }, { 'server.js': listenJs });
      const s = await startIn(dir);
      const root = s.body?.pid;
      const signalled: number[] = [];
      const realState = deps.processState;
      const realTerminate = deps.terminate;
      const restore = replace({
        processState: (pid: number) => (pid === root ? 'running' : realState(pid)),
        terminate: async (targets: Array<{ pid: number }>, s?: AbortSignal) => { for (const t of targets ?? []) signalled.push(t.pid); return realTerminate(targets, s); },
      });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
      ok('17. after the started process exited, its id is not signalled again', typeof root === 'number' && !signalled.includes(root), `root ${root}; signalled: ${JSON.stringify(signalled)}`);
      ok('17. …and the stop says the root process ended', r.body?.stops?.[0]?.rootEnded === true && /root process ended/.test(evidence(r)), `${r.verification?.status}: ${evidence(r).slice(0, 200)}`);
    }
  }

  // ── 18. Only the process JARVIS recorded is stopped ───────────────────────
  // 2026-12-17: a Windows CI runner was lost during this test's first run there (no log
  // was kept; cause not confirmed). Windows gives the id of an ended process to the next
  // one; stopping "process 1234" seconds later can stop a stranger. A stop names a
  // process by its id AND its start time, and acts through a handle on it (Linux: a
  // pidfd; Windows: one .NET process handle), never by a bare id.
  console.log('\n--- 18. Only the recorded process is stopped (process ids given again) ---');
  {
    const { spawn } = await import('child_process');
    const term = deps.terminate;
    // Windows: why a start time is missing, kept so a failure below can show it (2026-12-20).
    const noStart = new Map<number, string>();
    const startOf = async (pid: number): Promise<number | string | undefined> => {
      const tree = await deps.processTree(pid);
      const { start, startError, listed } = processEntry(tree, pid);
      if (start === undefined) noStart.set(pid, tree === undefined ? 'no table' : startError ?? (listed ? 'no reason given' : 'not listed'));
      return start;
    };
    const why = (...pids: number[]) => pids.filter((p) => noStart.has(p)).map((p) => `${p}: ${noStart.get(p)}`).join('; ');
    // Review 2026-12-18: a process is stopped by id only where its identity is proved through a handle:
    // on Linux a pidfd held since it was recorded (binder), on Windows its full creation time and parent.
    const opener = devTools['openProcessBinder'];
    const binder18 = process.platform === 'linux' && typeof opener === 'function' ? await opener() : undefined;
    const record = async (pid: number) => {
      const { start, ppid, startError } = processEntry(await deps.processTree(pid), pid);
      // Windows: why the start time is missing, when it is, so a failure below shows it (2026-12-20).
      if (process.platform !== 'linux') return { pid, start, ppid, ...(startError ? { startError } : {}) };
      const bound = binder18 && typeof start === 'number' ? (await binder18.bind([{ pid, start }])).get(`${pid}:${start}`) : undefined;
      return { pid, start, ...(bound === 'bound' ? { key: `${pid}:${start}` } : {}) };
    };
    const handles: Array<ReturnType<typeof spawn>> = [];
    const idle = (tagged = true) => { const c = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', ...(tagged ? [TOKEN] : [])], { stdio: 'ignore' }); handles.push(c); return c; };
    const exitOf = (c: ReturnType<typeof spawn>) => exitedWithin(c, 10_000);
    const canIdentify = process.platform === 'linux' || process.platform === 'win32';
    // 18l. A test process given the id of a server this run started and stopped (Windows reuses ids): processTree()
    // treats the id as that exited server and leaves it out of its tree, so its start time is not in `starts`
    // (Windows experiment run #3, 2026-12-20). Built here as processTree() builds it, with the real treeFrom().
    {
      const treeFrom = devTools['treeFrom'];
      ok('18l. (setup) treeFrom is exported', typeof treeFrom === 'function');
      if (typeof treeFrom === 'function') {
        const pid = 4556, ppid = 5840, start = '134422500000000000';
        const table = new Map<number, { ppid: number; start?: string }>([[pid, { ppid, start }], [ppid, { ppid: 1, start: '134422400000000000' }]]);
        const members: Set<number> = treeFrom(table, pid, { rootExited: true, rootCreated: '134422300000000000', rootAliveAt: '134422350000000000' });
        const starts = new Map<number, string>();
        for (const p of members) { const s = table.get(p)?.start; if (s !== undefined) starts.set(p, s); }
        const entry = processEntry(Object.assign(members, { starts, table }), pid);
        ok('18l. (setup) the id of an exited server of this run: processTree() leaves the process out of its tree', members.size === 0 && !starts.has(pid), JSON.stringify([...members]));
        ok('18l. …its start time and parent are still read, from the process table', entry.start === start && entry.ppid === ppid && entry.listed, JSON.stringify(entry));
      }
    }
    ok('18. devToolDeps.terminate exists', typeof term === 'function');
    if (!canIdentify) console.log(`  SKIP: 18a-18e, ${process.platform} gives no start time to tell a process from a later one with its id`);
    if (canIdentify && typeof term === 'function') {
      try {
        // 18a. Normal: a recorded process that still runs is stopped.
        const x = idle(); await sleep(300);
        const xr = await record(x.pid!);
        let out: Map<number, string> | undefined = await term([xr], undefined, binder18);
        ok('18a. a recorded process that still runs: stopped', xr.start !== undefined && ['stopped', 'signalled'].includes(String(out?.get(x.pid!))) && await exitedWithin(x, 5_000), `${JSON.stringify(xr)}: ${out?.get(x.pid!)}`);

        // 18b. Already exited: nothing is signalled.
        const y = idle(); await sleep(300);
        const yr = await record(y.pid!);
        y.kill('SIGKILL'); await exitOf(y);
        out = await term([yr], undefined, binder18);
        ok('18b. a recorded process that has exited: "gone" (or its id taken: "reused"), nothing stopped', ['gone', 'reused'].includes(String(out?.get(y.pid!))), String(out?.get(y.pid!)));

        // 18c. A exited and B got its id (simulated: B is a real process JARVIS never
        // started; the record still names A, by A's start time).
        const a = idle(); await sleep(300);
        const as = await startOf(a.pid!);
        a.kill('SIGKILL'); await exitOf(a); await sleep(50);
        const b = idle(false); await sleep(300);
        const bs = await startOf(b.pid!);
        const bppid = (await deps.processTree(b.pid!))?.table?.get(b.pid!)?.ppid;
        ok('18c. (setup) B started after A', as !== undefined && bs !== undefined && bs !== as, `${as} / ${bs}${why(a.pid!, b.pid!) ? ` (no start time: ${why(a.pid!, b.pid!)})` : ''}`);
        // Linux: a pidfd is never taken for B under A's record ("reused"), and without one nothing is stopped.
        const taken = binder18 && typeof as === 'number' ? (await binder18.bind([{ pid: b.pid!, start: as }])).get(`${b.pid}:${as}`) : undefined;
        out = await term([{ pid: b.pid!, start: as, ppid: bppid }], undefined, binder18);
        const refused = process.platform === 'linux' ? taken === 'reused' && out?.get(b.pid!) === 'unverified' : out?.get(b.pid!) === 'reused';
        ok('18c. A\'s record, with B now holding the id: refused, B still runs', refused && !(await exitedWithin(b, 1_500)), `${taken ?? ''} ${out?.get(b.pid!)}`);
        await sweep([b.pid!]);
        ok('18c. …and this test\'s cleanup does not stop B either (not this test\'s process)', !(await exitedWithin(b, 1_000)));

        // 18d. Unknown start time: never stopped by its id.
        const u = idle(); await sleep(300);
        out = await term([{ pid: u.pid! }]);
        ok('18d. a process without a recorded start time: not stopped ("unverified")', out?.get(u.pid!) === 'unverified' && !(await exitedWithin(u, 1_000)), String(out?.get(u.pid!)));

        // 18j. The stop itself: the search reports A's record, but B has A's id now. B is
        // neither stopped nor counted as still running (it is not the server's process).
        if (typeof replace === 'function') {
          const a2 = idle(); await sleep(300);
          const a2s = await startOf(a2.pid!);
          a2.kill('SIGKILL'); await exitOf(a2); await sleep(50);
          const b2 = idle(false); await sleep(300);
          const realRelated = deps.relatedProcesses;
          const restore = replace({ relatedProcesses: async (...args: any[]) => {
            const found = await realRelated(...args);
            return { ...found, pids: [...found.pids, b2.pid!], starts: { ...(found.starts ?? {}), [b2.pid!]: a2s } };
          } });
          const dir2 = project('reused-record', { dev: 'node server.js' }, { 'server.js': listenJs });
          let r2: any;
          try { await startIn(dir2); r2 = await run({ action: 'stop_server', project: dir2 }); } finally { restore(); }
          ok('18j. a stop whose search names A\'s record, with B holding the id: B is not stopped', !(await exitedWithin(b2, 1_500)), evidence(r2).slice(0, 200));
          ok('18j. …nor counted as still running: the stop is as it would be without it', r2?.success && r2?.verification?.status === 'unverifiable' && !new RegExp(`\\b${b2.pid}\\b`).test(evidence(r2)),
            `${r2?.verification?.status}: ${evidence(r2).slice(0, 220)}${why(a2.pid!) ? ` (no start time: ${why(a2.pid!)})` : ''}`);
        }

        // 18k. No way to act through a handle (no python3 or PowerShell found): nothing is
        // stopped by its id, and the answer says so.
        const z = idle(); await sleep(300);
        const zt = await deps.processTree(z.pid!);
        const savedPath = process.env['PATH'];
        process.env['PATH'] = '';
        let noHelper: unknown;
        try {
          noHelper = process.platform === 'linux' && typeof opener === 'function' ? await opener() : undefined;
          const ze = processEntry(zt, z.pid!);
          out = await term([{ pid: z.pid!, start: ze.start, ppid: ze.ppid }]);
        } finally { process.env['PATH'] = savedPath; }
        ok('18k. no helper to act through a handle (no python3 or PowerShell): none is taken, nothing stopped ("unverified")', noHelper === undefined && out?.get(z.pid!) === 'unverified' && !(await exitedWithin(z, 1_000)), String(out?.get(z.pid!)));

        // 18e. The started process itself: through its handle; once it exited, never again.
        const dir = project('handle', { dev: 'node server.js' }, { 'server.js': listenJs });
        const s = await startIn(dir);
        const root = s.body?.pid;
        await run({ action: 'stop_server', project: dir });
        out = await term([{ pid: root, root: true }]);
        ok('18e. the started process after it exited: "gone", not signalled by its id', typeof root === 'number' && out?.get(root) === 'gone', String(out?.get(root)));

        // 18e2. Off Windows: once the started process exited, its group is not signalled
        // through it either (a member that outlived it is found and stopped as recorded).
        if (process.platform !== 'win32') {
          const gdir = project('group-left', { dev: 'node server.js' }, { 'server.js': `${listenJs}
            require('child_process').spawn(process.execPath, ['-e', "process.on('SIGTERM', () => {}); require('fs').writeFileSync('kid.pid', String(process.pid)); setInterval(() => {}, 1000)", '${TOKEN}'], { stdio: 'ignore' });` });
          const gs = await startIn(gdir);
          const groot = gs.body?.pid;
          const gkid = await readPid(path.join(gdir, 'kid.pid'));
          if (typeof groot === 'number') await deps.killTree(groot); // SIGTERM to the group: the kid ignores it
          for (let i = 0; i < 50 && (await servers()).some((x: any) => x.pid === groot); i++) await sleep(100);
          const gout = await term([{ pid: groot, root: true }]);
          const kidRuns = typeof gkid === 'number' && (await ownProcesses()).some((p) => p.pid === gkid);
          ok('18e2. after the started process exited: its group is not signalled through it (the member that ignored SIGTERM still runs)', gout?.get(groot) === 'gone' && kidRuns, `${gout?.get(groot)}; kid ${gkid} ${kidRuns ? 'runs' : 'gone'}`);
          await sweep([gkid]);
        }
      } finally {
        for (const c of handles) c.kill('SIGKILL'); // through the handles this test holds
      }

      // 18f. A real reused id (Linux, as root): in a new process-id namespace (so nothing
      // outside it is touched), the kernel is told to give B the id A had.
      if (process.platform === 'linux' && process.getuid?.() === 0) {
        const nsDir = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devown-ns-'));
        const entry = path.join(nsDir, 'reuse.mts');
        fs.writeFileSync(entry, `import { spawn } from 'child_process'; import * as fs from 'fs';
          const { devToolDeps: d } = await import(${JSON.stringify(pathToFileURL(path.join(repo, 'tools', 'devTools.ts')).href)});
          const idle = () => spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
          const exitOf = (c) => new Promise((r) => (c.exitCode !== null || c.signalCode !== null) ? r() : c.once('exit', r));
          const wait = (ms) => new Promise((r) => setTimeout(r, ms));
          const startOf = async (pid) => (await d.processTree(pid))?.starts?.get(pid);
          const dt = await import(${JSON.stringify(pathToFileURL(path.join(repo, 'tools', 'devTools.ts')).href)});
          const binder = await dt.openProcessBinder();
          const a = idle(); await wait(300); const as = await startOf(a.pid);
          const key = binder && (await binder.bind([{ pid: a.pid, start: as }])).get(a.pid + ':' + as) === 'bound' ? a.pid + ':' + as : undefined;
          a.kill('SIGKILL'); await exitOf(a); await wait(50);
          let b;
          for (let i = 0; i < 20 && !b; i++) {
            fs.writeFileSync('/proc/sys/kernel/ns_last_pid', String(a.pid - 1));
            const c = idle();
            if (c.pid === a.pid) b = c; else { c.kill('SIGKILL'); await exitOf(c); }
          }
          if (!b) { console.log('REUSE:' + JSON.stringify({ reused: false })); process.exit(0); }
          await wait(300);
          const viaHeld = key ? (await binder.kill([key])).get(key) : 'no pidfd taken';
          const viaId = (await d.terminate([{ pid: a.pid, start: as }])).get(a.pid);
          await wait(800);
          console.log('REUSE:' + JSON.stringify({ reused: true, pid: a.pid, as, bs: await startOf(b.pid), viaHeld, viaId, bRuns: b.exitCode === null && b.signalCode === null }));
          b.kill('SIGKILL'); binder?.close(); process.exit(0);`);
        const child = spawnSync('unshare', ['--pid', '--fork', '--mount-proc', process.execPath, tsxCli, entry], {
          cwd: repo, encoding: 'utf8', timeout: 60_000,
          env: { ...process.env, JARVIS_WORKSPACE_ROOT: workspace, JARVIS_DATA_ROOT: workspace },
        });
        fs.rmSync(nsDir, { recursive: true, force: true });
        const said = /REUSE:(\{.*\})/.exec(`${child.stdout}`)?.[1];
        const res = said ? JSON.parse(said) : undefined;
        if (res?.reused) {
          ok('18f. a real reused id (the kernel gave B the id A had): A\'s held pidfd stops nothing ("gone"), the id with start ticks is refused; B still runs', res.viaHeld === 'gone' && res.viaId === 'unverified' && res.bRuns === true && res.as !== res.bs, said);
        } else {
          console.log(`  SKIP: 18f, no id was given again here (${said ?? `${child.stdout}${child.stderr}`.slice(-160)})`);
        }
      } else {
        console.log('  SKIP: 18f, a real reused id needs Linux and root (a new process-id namespace)');
      }

      // 18g. A process JARVIS may not signal (another user's): "denied", never stopped.
      if (process.platform !== 'win32' && process.getuid?.() !== 0) {
        const one = await record(1);
        const out = await term([one], undefined, binder18);
        ok('18g. another user\'s process (process 1), recorded correctly (pidfd held): "denied"', one.start !== undefined && (process.platform !== 'linux' || !!(one as any).key) && out?.get(1) === 'denied', `${JSON.stringify(one)}: ${out?.get(1)}`);
      } else {
        console.log('  SKIP: 18g, needs a user that is not root (root may stop any process; on Windows a system process is never targeted by a test)');
      }
    }

    // 18h. Windows: the stop's PowerShell, read without Windows.
    const parse = devTools['parseKillOutcomes'];
    const script = devTools['win32KillScript'];
    ok('18h. parseKillOutcomes and win32KillScript exist', typeof parse === 'function' && typeof script === 'function');
    if (typeof parse === 'function') {
      const got = parse('1234,stopped\r\n5678,reused\r\n\r\nnot a line\r\n9,denied\r\n10,exploded\r\n');
      ok('18h. the PowerShell answer: one outcome per process, anything unexpected "unknown"', got.get(1234) === 'stopped' && got.get(5678) === 'reused' && got.get(9) === 'denied' && got.get(10) === 'unknown' && got.size === 4, JSON.stringify([...got]));
    }
    if (typeof script === 'function') {
      const text: string = script([{ pid: 1234, start: '133795000000000000', ppid: 88 }, { pid: 88, start: '133795000000001230', ppid: 4 }]);
      const at = (s: string) => text.indexOf(s);
      ok('18h. the PowerShell opens one handle, checks the start time on it, then stops through it',
        at('GetProcessById') >= 0 && at('.Handle') > at('GetProcessById') && at('StartTime') > at('.Handle') && at('.Kill()') > at('StartTime') && /WaitForExit/.test(text), text.slice(0, 200));
      ok('18h. …and never stops by a bare id (no taskkill, Stop-Process or -Id)', !/taskkill|Stop-Process|-Id\b/i.test(text));
      ok('18h. …only digits from the record are put into it', /,@\(1234,'133795000000000000',88\)/.test(text) && /,@\(88,'133795000000001230',4\)/.test(text) && !/,@\(9,/.test(script([{ pid: 9, start: "1'; Remove-Item x; '", ppid: 1 }])));
    }

    // 18i. The dev tool's own code: no taskkill, no signal by a bare id.
    const source = fs.readFileSync(path.join(repo, 'tools', 'devTools.ts'), 'utf8');
    ok('18i. tools/devTools.ts calls no taskkill', !/['"]taskkill['"]/.test(source));
    ok('18i. …and sends no signal to a bare process id (only a process group, while the started process runs)', !/process\.kill\((?!\s*-)[^,()]+,\s*['"]SIG/.test(source),
      (/process\.kill\((?!\s*-)[^,()]+,\s*['"]SIG[^)]*\)/.exec(source) ?? [''])[0]);

    binder18?.close();
    const left = await ownProcesses();
    ok('18. no process of this test is left after section 18', left.length === 0 || (await sweep(), (await ownProcesses()).length === 0), JSON.stringify(left));
  }

  // ── 19. Ownership and identity (independent review, 2026-12-18) ───────────
  // Findings: an exited server's "children" accepted without its lifetime; missing
  // creation times taken as proof of parentage; a process group attributed after the
  // server's id was given to another; process identity by ms (Windows) or clock ticks
  // (Linux) alone. A process is the server's only when that can be shown; otherwise it
  // is left alone and the stop says it could not check everything.
  console.log('\n--- 19. Ownership and identity: stale parents, reused ids, missing times, collisions ---');
  {
    const { spawn } = await import('child_process');
    const treeFrom = devTools['treeFrom'];
    const sorted = (x?: Set<number>) => (x ? JSON.stringify([...x].sort((a, b) => a - b)) : 'none');
    type E = { ppid: number; start?: number | string };
    const T = (rows: Array<[number, E]>) => new Map<number, E>(rows);
    // The server: id 100, created at 1000, last seen running at 3000; then it exited.
    const life = { rootCreated: 1000, rootAliveAt: 3000 };
    if (typeof treeFrom === 'function') {
      // 19a. A stale parent id: 150 names 100 as its parent but is older than the server.
      const stale = T([[100, { ppid: 7, start: 5000 }], [150, { ppid: 100, start: 500 }], [101, { ppid: 100, start: 1100 }]]);
      const sa = treeFrom(stale, 100, { rootExited: true, ...life });
      ok('19a. exited server, id given again: a process older than the server that names its id is not its child', !sa.has(150) && sa.has(101), sorted(sa));
      ok('19a. …and without the server\'s lifetime, no orphan is assumed', treeFrom(stale, 100, { rootExited: true }).size === 0, sorted(treeFrom(stale, 100, { rootExited: true })));
      const staleLive = T([[100, { ppid: 7, start: 1000 }], [150, { ppid: 100, start: 500 }], [101, { ppid: 100, start: 1100 }]]);
      ok('19a. while it runs: an older process that names its id is not its child', sorted(treeFrom(staleLive, 100, { rootExited: false, rootCreated: 1000 })) === '[100,101]', sorted(treeFrom(staleLive, 100, { rootExited: false, rootCreated: 1000 })));

      // 19b. The id given again, twice: R1 (from 3500) started 160 and exited; R2 (from 5000) started 161.
      const reused = T([[100, { ppid: 7, start: 5000 }], [160, { ppid: 100, start: 3600 }], [161, { ppid: 100, start: 5100 }], [101, { ppid: 100, start: 1100 }], [102, { ppid: 101, start: 1200 }]]);
      const rb = treeFrom(reused, 100, { rootExited: true, ...life });
      ok('19b. exited server, its id used again: children of the later owners are not the server\'s', !rb.has(160) && !rb.has(161), sorted(rb));
      ok('19f. …while its own orphans and their children still are', rb.has(101) && rb.has(102), sorted(rb));

      // 19c. Missing creation times: never proof of parentage.
      const noRootStart = T([[100, { ppid: 7 }], [101, { ppid: 100, start: 1100 }]]);
      ok('19c. the server\'s creation time unknown: no child is assumed', sorted(treeFrom(noRootStart, 100, { rootExited: false })) === '[100]', sorted(treeFrom(noRootStart, 100, { rootExited: false })));
      const noChildStart = T([[100, { ppid: 7, start: 1000 }], [101, { ppid: 100 }], [102, { ppid: 101, start: 1200 }]]);
      ok('19c. a child without a creation time is not assumed, nor what it started', sorted(treeFrom(noChildStart, 100, { rootExited: false, rootCreated: 1000 })) === '[100]', sorted(treeFrom(noChildStart, 100, { rootExited: false, rootCreated: 1000 })));
      const noGrandStart = T([[100, { ppid: 7, start: 1000 }], [101, { ppid: 100, start: 1100 }], [102, { ppid: 101 }]]);
      ok('19c. a grandchild without a creation time is not assumed', sorted(treeFrom(noGrandStart, 100, { rootExited: false, rootCreated: 1000 })) === '[100,101]', sorted(treeFrom(noGrandStart, 100, { rootExited: false, rootCreated: 1000 })));
      const orphans = T([[101, { ppid: 100 }], [104, { ppid: 100, start: 2000 }]]);
      ok('19c. exited server: an orphan without a creation time is not assumed; one started in its lifetime is', sorted(treeFrom(orphans, 100, { rootExited: true, ...life })) === '[104]', sorted(treeFrom(orphans, 100, { rootExited: true, ...life })));
      ok('19c. exited server, end of its lifetime unknown: none', treeFrom(orphans, 100, { rootExited: true, rootCreated: 1000 }).size === 0, sorted(treeFrom(orphans, 100, { rootExited: true, rootCreated: 1000 })));

      // 19f. Genuine descendants of a running server: all found.
      const genuine = T([[100, { ppid: 7, start: 1000 }], [101, { ppid: 100, start: 1100 }], [102, { ppid: 101, start: 1200 }], [103, { ppid: 102, start: 1300 }]]);
      ok('19f. genuine descendants of a running server: all of them', sorted(treeFrom(genuine, 100, { rootExited: false, rootCreated: 1000 })) === '[100,101,102,103]', sorted(treeFrom(genuine, 100, { rootExited: false, rootCreated: 1000 })));

      // 19e. Windows creation times (FILETIME, 100 ns) compared in full.
      const ft = T([[100, { ppid: 7, start: '133795000000000000' }], [101, { ppid: 100, start: '133795000000000001' }], [150, { ppid: 100, start: '133794999999999999' }]]);
      ok('19e. Windows times in full: one 100 ns tick younger is a child, one tick older is not', sorted(treeFrom(ft, 100, { rootExited: false, rootCreated: '133795000000000000' })) === '[100,101]',
        sorted(treeFrom(ft, 100, { rootExited: false, rootCreated: '133795000000000000' })));
    }

    // 19e. Identity: exact creation times, never a tolerance.
    const same = devTools['sameStart'];
    ok('19e. sameStart exists (identity compares creation times exactly)', typeof same === 'function');
    if (typeof same === 'function') {
      ok('19e. Windows: creation times one 100 ns tick apart are different processes', same('133795000000000000', '133795000000000001') === false);
      ok('19e. …and 1 ms apart (inside the old ±1 ms tolerance)', same('133795000000000000', '133795000000010000') === false);
      ok('19e. …the same creation time is the same', same('133795000000000000', '133795000000000000') === true);
      ok('19e. …an unknown creation time is never the same process', same(undefined, '133795000000000000') === false && same(undefined, undefined) === false);
    }
    const winScript = devTools['win32KillScript'];
    if (typeof winScript === 'function') {
      const text: string = winScript([{ pid: 1234, start: '133795000000000000', ppid: 88 }]);
      ok('19e. the Windows stop compares the full creation time (FILETIME) exactly, no tolerance', /ToFileTimeUtc\(\)/.test(text) && /-ne \$want/.test(text) && !/Abs|ToUnixTimeMilliseconds|-gt 1\b/.test(text), text.slice(0, 260));
      ok('19e. …and the parent id, read while the handle is held, before it stops anything', /ParentProcessId/.test(text) && text.indexOf('ParentProcessId') > text.indexOf('.Handle') && text.indexOf('.Kill()') > text.indexOf('ParentProcessId'));
      const partial: string = winScript([{ pid: 9, start: '133795000000000000' }, { pid: 10, ppid: 4 }]);
      ok('19e. …a record without a creation time or a parent id is not put into it', !/,@\(9,/.test(partial) && !/,@\(10,/.test(partial), partial.slice(0, 200));
    }
    const parseWin = devTools['parseWin32ProcessTable'];
    if (typeof parseWin === 'function') {
      const t = parseWin('NOW,133795000123456789\r\n100,4,133795000000000001\r\n4,0,\r\n');
      ok('19e. the Windows table keeps the full creation time (all digits) and when it was read', t.get(100)?.start === '133795000000000001' && t.readAt === '133795000123456789' && t.get(4)?.start === undefined,
        JSON.stringify([...t].map(([k, v]: any) => [k, v.ppid, String(v.start)])) + ` readAt ${t.readAt}`);
    }

    // 19b (Linux). A process group led by a process not verified as the server.
    if (process.platform === 'linux' && typeof deps.relatedProcesses === 'function') {
      const leader = spawn(process.execPath, ['-e', `require('child_process').spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', '${TOKEN}'], { stdio: 'ignore' }); setInterval(() => {}, 1000)`, TOKEN], { detached: true, stdio: 'ignore' });
      try {
        await sleep(600);
        const group = fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).map(Number).filter((p) => {
          try { const st = fs.readFileSync(`/proc/${p}/stat`, 'utf8'); return Number(st.slice(st.lastIndexOf(')') + 2).split(' ')[2]) === leader.pid; } catch { return false; }
        });
        const since = procStart(leader.pid!);
        const marker = 'cd'.repeat(16);
        const notVerified = await deps.relatedProcesses(leader.pid, marker, since, undefined, undefined, false);
        ok('19b. (setup) a group of two: the leader and its child', group.length === 2, JSON.stringify(group));
        ok('19b. the group of a process not verified as the server: none of its members is taken', !group.some((p) => notVerified?.pids?.includes(p)), JSON.stringify(notVerified));
        ok('19b. …they are listed as not attributable, and the search reports it is incomplete', notVerified?.complete === false && group.every((p) => (notVerified?.unattributed ?? []).some((u: any) => u.pid === p)), JSON.stringify(notVerified));
        const verified = await deps.relatedProcesses(leader.pid, marker, since, undefined, undefined, true);
        ok('19f. the group of a verified server: its members are found', group.every((p) => verified?.pids?.includes(p)) && verified?.complete === true, JSON.stringify(verified));
      } finally {
        leader.kill('SIGKILL');
        await sweep();
      }
    }

    // 19d. Same-tick identity (Linux). pid and start ticks are all a later process with
    // the same id, started in the same clock tick, would share: they prove nothing.
    if (process.platform === 'linux' && typeof deps.terminate === 'function') {
      const b = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' }); // not this test's: no token
      try {
        await sleep(300);
        const out = await deps.terminate([{ pid: b.pid!, start: procStart(b.pid!) }]);
        ok('19d. a record that has only an id and start ticks (all a same-tick reuser shares): not stopped, B still runs', out?.get(b.pid!) === 'unverified' && !(await exitedWithin(b, 1_200)), String(out?.get(b.pid!)));
      } finally {
        b.kill('SIGKILL');
      }
      const opener = devTools['openProcessBinder'];
      ok('19d. openProcessBinder exists (pidfds held from discovery to stop)', typeof opener === 'function');
      if (process.getuid?.() === 0) {
        // Real: in a new process-id namespace, B is given A's id in the same clock tick.
        const nsDir = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devown-tick-'));
        const entry = path.join(nsDir, 'tick.mts');
        fs.writeFileSync(entry, `import { spawn } from 'child_process'; import * as fs from 'fs';
          const dt = await import(${JSON.stringify(pathToFileURL(path.join(repo, 'tools', 'devTools.ts')).href)});
          if (typeof dt.openProcessBinder !== 'function') { console.log('TICK:' + JSON.stringify({ binder: false })); process.exit(0); }
          const binder = await dt.openProcessBinder();
          if (!binder) { console.log('TICK:' + JSON.stringify({ binder: false })); process.exit(0); }
          const tick = (pid) => { try { const s = fs.readFileSync('/proc/' + pid + '/stat', 'utf8'); return Number(s.slice(s.lastIndexOf(')') + 2).split(' ')[19]); } catch { return undefined; } };
          const idle = () => spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
          const exitOf = (c) => new Promise((r) => (c.exitCode !== null || c.signalCode !== null) ? r() : c.once('exit', r));
          let hit;
          for (let i = 0; i < 400 && !hit; i++) {
            const a = idle(); const at = tick(a.pid);
            const key = (await binder.bind([{ pid: a.pid, start: at }])).get(a.pid + ':' + at) === 'bound' ? a.pid + ':' + at : undefined;
            a.kill('SIGKILL'); await exitOf(a);
            fs.writeFileSync('/proc/sys/kernel/ns_last_pid', String(a.pid - 1));
            const b = idle(); const bt = tick(b.pid);
            if (key && b.pid === a.pid && bt === at) hit = { a: a.pid, at, key, b };
            else { b.kill('SIGKILL'); await exitOf(b); }
          }
          if (!hit) { console.log('TICK:' + JSON.stringify({ binder: true, hit: false })); binder.close(); process.exit(0); }
          const viaHeld = (await binder.kill([hit.key])).get(hit.key);
          const viaId = (await dt.devToolDeps.terminate([{ pid: hit.a, start: hit.at }])).get(hit.a);
          await new Promise((r) => setTimeout(r, 800));
          console.log('TICK:' + JSON.stringify({ binder: true, hit: true, pid: hit.a, tick: hit.at, viaHeld, viaId, bRuns: hit.b.exitCode === null && hit.b.signalCode === null }));
          hit.b.kill('SIGKILL'); binder.close(); process.exit(0);`);
        const child = spawnSync('unshare', ['--pid', '--fork', '--mount-proc', process.execPath, tsxCli, entry], {
          cwd: repo, encoding: 'utf8', timeout: 120_000, env: { ...process.env, JARVIS_WORKSPACE_ROOT: workspace, JARVIS_DATA_ROOT: workspace },
        });
        fs.rmSync(nsDir, { recursive: true, force: true });
        const said = /TICK:(\{.*\})/.exec(`${child.stdout}`)?.[1];
        const res = said ? JSON.parse(said) : undefined;
        if (res?.binder === false || !res) {
          ok('19d. a real same-tick reuse: the binder is there to test it', false, said ?? `${child.stdout}${child.stderr}`.slice(-200));
        } else if (res.hit) {
          ok('19d. a real same-tick reuse (same id, same clock tick): the held pidfd stops nothing ("gone"), and the id with start ticks is refused; B still runs',
            res.viaHeld === 'gone' && res.viaId === 'unverified' && res.bRuns === true, said);
        } else {
          console.log(`  SKIP: 19d, the kernel did not give the id again within one clock tick here (${said})`);
        }
      } else {
        console.log('  SKIP: 19d (real), needs root for a new process-id namespace');
      }
    }

    const left19 = await ownProcesses();
    ok('19. no process of this test is left after section 19', left19.length === 0 || (await sweep(), (await ownProcesses()).length === 0), JSON.stringify(left19));
  }

  // ── 20. Cleanup levels (owner's decision, 2026-12-18) ─────────────────────
  // Three levels: one process confirmed ended through a handle on it; every
  // process JARVIS found and tracked confirmed ended; the whole workload ended,
  // proved by containment (Linux cgroups, Windows Job Objects). There is no
  // containment yet, so a stop never claims the third: a clean stop is
  // unverifiable, never verified, and says what was and was not confirmed.
  console.log('\n--- 20. Cleanup levels: one process, every tracked process, the whole workload ---');
  if (process.platform === 'linux' || process.platform === 'win32') {
    const TRACKED = /all \d+ process(es)? JARVIS found and tracked for it (was|were) confirmed terminated/i;
    const WORKLOAD = /complete cleanup could not be verified/i;
    // "not fully checked" is an honest gap, not a claim (Windows CI, 2026-12-19): only an unqualified claim counts.
    const OVERCLAIM = /nothing left running|(?<!not )fully checked|all processes stopped/i;
    const levelsOf = (x: any) => `${x.verification?.status}: ${evidence(x).slice(0, 260)} | ${JSON.stringify(x.body?.stops?.[0] ?? null).slice(0, 400)}`;

    // 20a. A clean stop of a server with a detached child.
    const dir = project('levels', { dev: 'node family.js' }, { 'family.js': `const k = require('child_process').spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', '${TOKEN}'], { detached: true, stdio: 'ignore' }); k.unref(); require('fs').writeFileSync('kid.pid', String(k.pid)); ${listenJs}` });
    const s = await startIn(dir);
    const kid = await readPid(path.join(dir, 'kid.pid'));
    if (kid) startedPids.push(kid);
    ok('20a. (setup) the server and its child started', s.success && kid !== undefined, evidence(s).slice(0, 160));
    const r = await run({ action: 'stop_server', project: dir });
    const st = r.body?.stops?.[0];
    const said = levelsOf(r);
    const kidEnded = kid !== undefined && await endsWithin(kid);
    ok('20a. a clean stop (child ended too) is unverifiable, never verified: no containment', r.success && r.verification?.status === 'unverifiable' && kidEnded, said);
    ok('20a. …the result keeps the three levels apart', st?.trackedCleanupVerified === true && st?.workloadCleanupVerified === false && st?.containment === 'none' && Array.isArray(st?.processes), said);
    const rootRec = st?.processes?.find((p: any) => p.role === 'root');
    const kidRec = st?.processes?.find((p: any) => p.pid === kid);
    ok('20a. …each process listed: the root confirmed ended through Node\'s handle on it', rootRec?.pid === s.body?.pid && rootRec?.terminated === 'confirmed' && rootRec?.evidence === 'node-handle', said);
    ok('20a. …the child confirmed ended through a handle on that exact process', kidRec?.role === 'tracked' && kidRec?.terminated === 'confirmed' && kidRec?.evidence === (process.platform === 'linux' ? 'pidfd' : 'win-handle'), said);
    ok('20a. …the explanation: every tracked process confirmed terminated, complete cleanup not verified', TRACKED.test(evidence(r)) && WORKLOAD.test(evidence(r)), said);
    ok('20a. …and it claims nothing more ("nothing left running", "fully checked")', !OVERCLAIM.test(evidence(r)), said);
    if (kid && !kidEnded) await sweep([kid]);

    // 20c. The search itself was incomplete, but every tracked process ended: unverifiable, saying both.
    if (typeof replace === 'function' && typeof deps.relatedProcesses === 'function') {
      const cdir = project('levels-blind', { dev: 'node server.js' }, { 'server.js': listenJs });
      await startIn(cdir);
      const restore = replace({ relatedProcesses: async () => ({ pids: [], complete: false, reason: 'the test made the inspection incomplete' }) });
      let rc: any;
      try { rc = await run({ action: 'stop_server', project: cdir }); } finally { restore(); }
      ok('20c. search incomplete, every tracked process ended: unverifiable, saying both', rc.success && rc.verification?.status === 'unverifiable' && rc.body?.stops?.[0]?.trackedCleanupVerified === true
        && TRACKED.test(evidence(rc)) && /not fully checked/.test(evidence(rc)) && /inspection incomplete/.test(evidence(rc)) && WORKLOAD.test(evidence(rc)), levelsOf(rc));
    }

    // 20b. A process started for the server that cleared its environment, left its group and
    // lost its parent: no search finds it. The stop must not claim it: unverifiable, not verified,
    // and not failed either (every process JARVIS tracked did end). Linux: setsid -f, env {}.
    const setsidBin = ['/usr/bin/setsid', '/bin/setsid'].find((f) => fs.existsSync(f));
    const opener = devTools['openProcessBinder'];
    if (process.platform === 'linux' && setsidBin && typeof opener === 'function') {
      const hdir = project('levels-hidden', { dev: 'node server.js' }, { 'server.js': `${listenJs}
        require('child_process').spawn(${JSON.stringify(setsidBin)}, ['-f', process.execPath, '-e', 'setInterval(() => {}, 1000)', '${TOKEN}-hidden'], { env: {}, stdio: 'ignore' });` });
      const hs = await startIn(hdir);
      const hroot = hs.body?.pid;
      const statOf = (p: number) => { const x = fs.readFileSync(`/proc/${p}/stat`, 'utf8'); return x.slice(x.lastIndexOf(')') + 2).split(' '); };
      const findHidden = () => {
        for (const d of fs.readdirSync('/proc')) {
          if (!/^\d+$/.test(d)) continue;
          try { if (fs.readFileSync(`/proc/${d}/cmdline`, 'latin1').includes(`${TOKEN}-hidden`)) return Number(d); } catch { /* gone */ }
        }
        return undefined;
      };
      let hidden: number | undefined;
      let tree: Set<number> | undefined;
      for (let i = 0; i < 50; i++) {
        hidden = findHidden();
        tree = hroot ? await deps.processTree(hroot) : undefined;
        if (hidden !== undefined && tree && !tree.has(hidden)) break;
        await sleep(100);
      }
      let f: string[] = [];
      let marked = true;
      try { f = statOf(hidden!); marked = fs.readFileSync(`/proc/${hidden}/environ`).includes(Buffer.from(`${MARK}=`)); } catch { /* reported below */ }
      ok('20b. (setup) a process started for the server, environment cleared, own group, parent gone', hs.success && hidden !== undefined && !!tree && !tree.has(hidden!) && Number(f[2]) !== hroot && !marked,
        `hidden ${hidden} ppid ${f[1]} pgid ${f[2]} root ${hroot} marked ${marked}`);
      const binder = hidden !== undefined ? await opener() : undefined;
      const key = binder && hidden !== undefined && (await binder.bind([{ pid: hidden, start: Number(f[19]) }])).get(`${hidden}:${f[19]}`) === 'bound' ? `${hidden}:${f[19]}` : undefined;
      const sentinel = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
      try {
        const rh = await run({ action: 'stop_server', project: hdir });
        const hsaid = levelsOf(rh);
        ok('20b. the stop that missed it: unverifiable (not verified; not failed, every tracked process ended)', rh.success && rh.verification?.status === 'unverifiable', hsaid);
        ok('20b. …says every tracked process was confirmed terminated and complete cleanup was not verified, and claims nothing more', TRACKED.test(evidence(rh)) && WORKLOAD.test(evidence(rh)) && !OVERCLAIM.test(evidence(rh)), hsaid);
        const stillRuns = key ? (await binder!.alive([key])).get(key) === true : false;
        ok('20b. (the documented limit) no search found it: it still runs, watched through this test\'s pidfd', stillRuns, String(key));
        ok('20b. an unrelated process is untouched', !(await exitedWithin(sentinel, 1_000)));
      } finally {
        if (key) await binder!.kill([key]);
        binder?.close();
        sentinel.kill('SIGKILL'); // through the handle this test holds
      }
    } else if (process.platform === 'linux') {
      console.log('  SKIP: 20b, needs setsid (util-linux) and the pidfd helper');
    }
    const left20 = await ownProcesses();
    ok('20. no process of this test is left after section 20', left20.length === 0 || (await sweep(), (await ownProcesses()).length === 0), JSON.stringify(left20));
  } else {
    console.log(`  SKIP: 20, ${process.platform}: descendants are not tracked by identity here`);
  }

  // ── 21. Windows identity: outcomes by identity, a parent that differs (step 2, 2026-12-19) ──
  // W1: a stop's outcome is kept per process (id and creation time), never per bare id: a later
  // process given the same id does not inherit "stopped". W1b: the same creation time with a
  // different parent is the same process whose ownership is not shown: never "ended", never killed.
  // Windows is simulated here (process.platform replaced, every lookup replaced; the ids used
  // cannot exist), so nothing real is signalled. This does not verify Windows itself.
  console.log('\n--- 21. Windows identity: outcomes by identity, a parent that differs ---');
  if (process.platform === 'linux' && typeof replace === 'function') {
    const judgeElse = devTools['judgeRecordElsewhere'];
    ok('21. judgeRecordElsewhere exists (the Windows/macOS judgement, testable anywhere)', typeof judgeElse === 'function');
    if (typeof judgeElse === 'function') {
      const tbl = (entries: Array<[number, number, string]>) => new Map(entries.map(([p, pp, s]) => [p, { ppid: pp, start: s }]));
      const T1 = '133795000000000000', T2 = '133795000000500000';
      const rec = { pid: 700, start: T1, ppid: 50 };
      ok('21a. same creation time, same parent, still listed: running, identified', JSON.stringify(judgeElse(rec, 'running', undefined, tbl([[700, 50, T1]]))) === JSON.stringify({ state: 'running', identified: true }));
      ok('21a. a later process in the table under that id (creation time differs): this one ended (table)', judgeElse(rec, 'running', undefined, tbl([[700, 50, T2]]))?.state === 'gone' && judgeElse(rec, 'running', undefined, tbl([[700, 50, T2]]))?.evidence === 'process-table');
      ok('21b. W1b: same creation time, a different parent: running, NOT identified, never "ended"', JSON.stringify(judgeElse(rec, 'running', undefined, tbl([[700, 4, T1]]))) === JSON.stringify({ state: 'running', identified: false }));
      ok('21b. W1b: the stop through the handle answered "mismatch": running, not identified', JSON.stringify(judgeElse(rec, 'running', 'mismatch', tbl([[700, 50, T1]]))) === JSON.stringify({ state: 'running', identified: false }));
      ok('21a. stopped through its handle: ended (win-handle)', judgeElse(rec, 'running', 'stopped', tbl([[700, 50, T1]]))?.evidence === 'win-handle' && judgeElse(rec, 'gone', 'stopped', undefined)?.evidence === 'win-handle');
      ok('21a. no creation time recorded: running, not identified', JSON.stringify(judgeElse({ pid: 700 }, 'running', undefined, tbl([[700, 50, T1]]))) === JSON.stringify({ state: 'running', identified: false }));
    }
    const kscript = devTools['win32KillScript'];
    if (typeof kscript === 'function') {
      const text: string = kscript([{ pid: 1234, start: '133795000000000000', ppid: 88 }]);
      ok('21b. W1b: the kill script answers "mismatch" (not "reused") when the creation time matches but the parent differs', /ParentProcessId -ne \$parent\) \{ \$r = 'mismatch' \}/.test(text), text.slice(text.indexOf('ParentProcessId') - 20, text.indexOf('ParentProcessId') + 80));
    }
    const parseK = devTools['parseKillOutcomes'];
    if (typeof parseK === 'function') ok('21b. …and that answer is read as "mismatch", not "unknown"', parseK('5,mismatch\r\n').get(5) === 'mismatch');

    // End to end through stop_server, with Windows simulated.
    const asPlatform = async <T>(value: string, fn: () => Promise<T>): Promise<T> => {
      const saved = Object.getOwnPropertyDescriptor(process, 'platform')!;
      Object.defineProperty(process, 'platform', { value, configurable: true });
      try { return await fn(); } finally { Object.defineProperty(process, 'platform', saved); }
    };
    const NEVER = 2147483000; // above any pid_max: no real process can have this id
    const realTerminate = deps.terminate;
    const realState = deps.processState;
    const opener21 = devTools['openProcessBinder'];
    /**
     * Starts a real server, then stops it with Windows simulated. The server's real
     * descendants (on Linux, npm's children) are listed as Windows records too and
     * are stopped only through pidfds this test took before the stop; the extra
     * records use an id no process can have. `plan.trees` are the successive tables.
     */
    const stopSimulated = async (name: string, script: (root: number, real: Array<[number, number, string]>) => { trees: Array<Array<[number, number, string]>>; answer: (t: any) => string }) => {
      const dir = project(name, { dev: 'node server.js' }, { 'server.js': listenJs });
      const s = await startIn(dir);
      const root = s.body?.pid as number;
      await sleep(300);
      const realTree = await deps.processTree(root);
      const real: Array<[number, number, string]> = [...(realTree ?? [])].filter((p) => p !== root).map((p) => [p, realTree.table.get(p).ppid, String(realTree.starts.get(p))]);
      const binder = await opener21();
      const keys = new Map<number, string>();
      for (const [p, , st] of real) if ((await binder.bind([{ pid: p, start: Number(st) }])).get(`${p}:${st}`) === 'bound') keys.set(p, `${p}:${st}`);
      const plan = script(root, real);
      let reads = 0;
      const restore = replace({
        processTree: async () => {
          const rows = plan.trees[Math.min(reads++, plan.trees.length - 1)]!;
          const table = new Map(rows.map(([p, pp, st]) => [p, { ppid: pp, start: st }]));
          return Object.assign(new Set(rows.map(([p]) => p)), { starts: new Map(rows.map(([p, , st]) => [p, st])), table });
        },
        relatedProcesses: async () => ({ pids: [], complete: false, reason: 'Windows cannot list processes that detached themselves' }),
        processState: (pid: number) => (pid === NEVER ? 'running' : realState(pid)),
        terminate: async (targets: any[], ...rest: any[]) => {
          const out = new Map<number, string>();
          const roots = targets.filter((t) => t.root);
          if (roots.length) for (const [p, o] of await realTerminate(roots, ...rest)) out.set(p, o);
          for (const t of targets.filter((x) => !x.root)) {
            const key = keys.get(t.pid);
            if (key && t.pid !== NEVER) { const k = (await binder.kill([key])).get(key); await sleep(200); out.set(t.pid, k === 'signalled' || k === 'gone' ? 'stopped' : 'unverified'); }
            else out.set(t.pid, plan.answer(t));
          }
          return out;
        },
      });
      let r: any;
      try { r = await asPlatform('win32', () => run({ action: 'stop_server', project: dir })); } finally { restore(); }
      const rootEnded = await endsWithin(root);
      const realGone = keys.size === 0 || [...(await binder.alive([...keys.values()])).values()].every((a) => a === false);
      if ([...keys.values()].length) await binder.kill([...keys.values()]); // anything left: through this test's pidfds
      binder.close();
      if (!rootEnded) await sweep([root]);
      return { r, rootEnded, realGone, said: `${r.verification?.status}: ${evidence(r).slice(0, 300)} | ${JSON.stringify(r.body?.stops?.[0]?.processes ?? null).slice(0, 300)}` };
    };
    const T1 = '133795000000000000', T2 = '133795000000500000';
    // 21c. W1: X (created T1) is stopped; Windows gives its id to a new child of the server (T2), which runs on.
    const w1 = await stopSimulated('w1', (root, real) => ({
      trees: [[[root, 1, '1'], ...real, [NEVER, root, T1]], [[root, 1, '1'], ...real, [NEVER, root, T1]], [...real, [NEVER, root, T2]]],
      answer: (t) => (String(t.start) === T1 ? 'stopped' : 'unverified'),
    }));
    ok('21c. (setup) the started server and its real children ended (stopped through pidfds)', w1.rootEnded && w1.realGone, w1.said);
    ok('21c. W1: a later process given a stopped process\'s id is not reported ended: failed, named still running', !w1.r.success && w1.r.verification?.status === 'failed' && new RegExp(`still running \\(process(es)? [^)]*\\b${NEVER}\\b`).test(evidence(w1.r)), w1.said);
    // 21d. W1b: Y has the recorded creation time but another parent; its stop answers "mismatch".
    const w1b = await stopSimulated('w1b', (root, real) => ({
      trees: [[[root, 1, '1'], ...real, [NEVER, root, T1]], [[root, 1, '1'], ...real, [NEVER, root, T1]], [...real, [NEVER, 4, T1]]],
      answer: () => 'mismatch',
    }));
    ok('21d. (setup) the started server and its real children ended (stopped through pidfds)', w1b.rootEnded && w1b.realGone, w1b.said);
    ok('21d. W1b: same creation time, another parent: not ended, not killed; unverifiable, naming it', w1b.r.success && w1b.r.verification?.status === 'unverifiable'
      && new RegExp(`could not confirm by a handle that process ${NEVER} was the same process`).test(evidence(w1b.r))
      && w1b.r.body?.stops?.[0]?.processes?.find((p: any) => p.pid === NEVER)?.terminated === 'unconfirmed', w1b.said);
  } else {
    console.log('  SKIP: 21, the Windows simulation runs on Linux only (it replaces process.platform)');
  }

  // ── 22. The search rounds (step 3, 2026-12-19) ──────────────────────────────
  // D2a: a process found only by a later tree read is stopped, not left running.
  // D2b: after the last round, one more search; if processes were still being started,
  // the stop says the search is incomplete (never a clean claim).
  console.log('\n--- 22. The search rounds: late tree finds, and the round limit ---');
  if (process.platform === 'linux' && typeof replace === 'function' && typeof deps.relatedProcesses === 'function' && typeof deps.processTree === 'function') {
    const realTree = deps.processTree;
    const realRelated = deps.relatedProcesses;
    const exitOf22 = (c: ReturnType<typeof spawn>) => exitedWithin(c, 3_000);
    const ticksOf = (p: number) => procStart(p);

    // 22a. D2a.
    {
      const dir = project('rounds-tree', { dev: 'node server.js' }, { 'server.js': listenJs });
      await startIn(dir);
      const x = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', TOKEN], { stdio: 'ignore' });
      await sleep(300);
      const xt = ticksOf(x.pid!);
      let reads = 0;
      const restore = replace({
        relatedProcesses: async () => ({ pids: [], complete: true }),
        processTree: async (root: number, ...rest: any[]) => {
          const tree = await realTree(root, ...rest);
          if (++reads < 3 || !tree || xt === undefined) return tree;
          // From the first round on, a tree read also names X (a real process) as the server's, with its true
          // parent (this test): since step 5 the parent recorded is re-checked when its pidfd is taken.
          tree.add(x.pid!); tree.starts?.set(x.pid!, xt); tree.table?.set(x.pid!, { ppid: process.pid, start: xt });
          return tree;
        },
      });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
      const xEnded = await exitOf22(x);
      ok('22a. D2a: a process first found by a later tree read is stopped (through its pidfd), and the stop is not failed', xEnded && r.success && r.verification?.status === 'unverifiable', `x ${xEnded ? 'ended' : 'RUNNING'}; ${r.verification?.status}: ${evidence(r).slice(0, 220)}`);
      if (!xEnded) x.kill('SIGKILL');
    }

    // 22b. D2b: a process with the server's marker appears after every search.
    {
      const dir = project('rounds-cap', { dev: 'node server.js' }, { 'server.js': listenJs });
      const s = await startIn(dir);
      const root = s.body?.pid as number;
      await sleep(300);
      let marker: string | undefined;
      try {
        const env = fs.readFileSync(`/proc/${root}/environ`, 'latin1').split('\0');
        marker = env.find((e) => e.startsWith(`${MARK}=`))?.slice(MARK.length + 1);
      } catch { /* reported below */ }
      ok('22b. (setup) the server\'s marker could be read for the test', !!marker);
      const late: Array<ReturnType<typeof spawn>> = [];
      const restore = replace({
        relatedProcesses: async (...a: any[]) => {
          const found = await realRelated(...a);
          const c = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', TOKEN], { env: { ...process.env, [MARK]: marker }, detached: true, stdio: 'ignore' });
          late.push(c);
          await new Promise((res) => c.once('spawn', res));
          return found;
        },
      });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
      const ended = await Promise.all(late.map((c) => exitOf22(c)));
      const said = `${late.length} late processes, ended: ${ended.map((e) => (e ? 'y' : 'n')).join('')}; ${r.verification?.status}: ${evidence(r).slice(0, 260)}`;
      ok('22b. D2b: after the last round one more search runs, and what it found is stopped too', late.length >= 6 && ended.slice(0, late.length - 1).every(Boolean), said);
      ok('22b. …and the stop says the search is incomplete (processes were still being started), never a clean claim', r.verification?.status === 'unverifiable' && /still being started/.test(evidence(r)) && /still being started/.test(String(r.body?.stops?.[0]?.searchIncomplete ?? '')), said);
      for (const [i, c] of late.entries()) if (!ended[i]) c.kill('SIGKILL'); // through the handles this test holds
    }
    const left22 = await ownProcesses();
    ok('22. no process of this test is left after section 22', left22.length === 0 || (await sweep(), (await ownProcesses()).length === 0), JSON.stringify(left22));
  } else {
    console.log('  SKIP: 22, needs Linux and the replaceable lookups');
  }

  // ── 23. A hung pidfd helper and the stop's deadline (step 4, 2026-12-19) ─────
  // The helper answers its first question, then never again. With a 3 s budget and a 2 s
  // grace, the stop must still give a definite result (never the sandbox's "outcome unknown").
  console.log('\n--- 23. A hung pidfd helper within the stop\'s deadline ---');
  if (process.platform === 'linux') {
    const stubDir = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devown-hung-'));
    // One process carrying TOKEN (so this test's own cleanup finds it): answers the probe, then never again.
    const stubJs = "let n = 0; process.stdin.on('data', () => { if (n++ === 0) console.log(JSON.stringify({ pidfd: true })); }); setInterval(() => {}, 1000);";
    fs.writeFileSync(path.join(stubDir, 'python3'), `#!/bin/sh\nexec ${JSON.stringify(process.execPath)} -e ${JSON.stringify(stubJs)} ${TOKEN}-hung\n`, { mode: 0o755 });
    const dir = project('hung-helper', { dev: 'node server.js' }, { 'server.js': listenJs });
    const s = await startIn(dir);
    const root = s.body?.pid as number;
    const savedPath = process.env['PATH'];
    process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'] = '3000';
    process.env['JARVIS_TOOL_STOP_GRACE_MS'] = '2000';
    const t0 = Date.now();
    let r: any;
    try {
      process.env['PATH'] = `${stubDir}:${savedPath}`;
      r = await run({ action: 'stop_server', project: dir });
    } finally {
      process.env['PATH'] = savedPath;
      delete process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'];
      delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
    }
    const took = Date.now() - t0;
    ok('23. a helper that stops answering: the stop still ends with a definite result, within budget and grace', !/outcome unknown/i.test(r.output) && !!r.verification && took < 5_000 + 1_000, `${took} ms: ${r.output.slice(0, 220)}`);
    await sleep(2_500); // the stop's own close() ends the stand-in through its handle
    const leftStub = fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).filter((d) => { try { return fs.readFileSync(`/proc/${d}/cmdline`, 'latin1').includes(`${TOKEN}-hung`); } catch { return false; } });
    ok('23. …and the stand-in helper is not left running', leftStub.length === 0, JSON.stringify(leftStub));
    if (!(await endsWithin(root, 1_000))) await sweep([root]);
    await sweep();
    fs.rmSync(stubDir, { recursive: true, force: true });
  } else {
    console.log('  SKIP: 23, the pidfd helper is Linux only');
  }

  // ── 24. Attribution re-checked on the pinned process (step 5, 2026-12-19) ─────
  // A process found by a search (tree: its parent; group: its process group; marker: the
  // server's start marker) is bound only if, once its pidfd is held, at least one of the
  // reasons it was taken still holds. A later process given its id (even in the same tick)
  // lacks them, so it is never bound and never stopped.
  console.log('\n--- 24. Attribution re-checked on the pinned process ---');
  const opener24 = devTools['openProcessBinder'];
  if (process.platform === 'linux' && typeof opener24 === 'function') {
    const binder = await opener24();
    const kids: Array<ReturnType<typeof spawn>> = [];
    const mk = (env?: Record<string, string>, detached = false) => { const c = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', TOKEN], { stdio: 'ignore', detached, ...(env ? { env: { ...process.env, ...env } } : {}) }); kids.push(c); return c; };
    try {
      const b = mk();
      const marked = mk({ [MARK]: 'ab'.repeat(16) }, true);
      await sleep(400);
      const bs = procStart(b.pid!)!, ms = procStart(marked.pid!)!;
      const bind1 = async (p: number, st: number, checks?: any) => (await binder.bind([{ pid: p, start: st, ...(checks ? { checks } : {}) }])).get(`${p}:${st}`);
      ok('24a. its parent is not the one recorded: not bound ("unattributed")', await bind1(b.pid!, bs, { ppid: 1 }) === 'unattributed');
      ok('24a. …the recorded parent: bound', await bind1(b.pid!, bs, { ppid: process.pid }) === 'bound');
      ok('24b. the marker searched is not in its environment: not bound', await bind1(marked.pid!, ms, { marker: [MARK, 'cd'.repeat(16)] }) === 'unattributed');
      ok('24b. …its own process group (detached): bound', await bind1(marked.pid!, ms, { pgid: marked.pid! }) === 'bound');
      const marked2 = mk({ [MARK]: 'ef'.repeat(16) }, true);
      await sleep(400);
      const m2s = procStart(marked2.pid!)!;
      ok('24b. another group recorded: not bound', await bind1(marked2.pid!, m2s, { pgid: 999_999 }) === 'unattributed');
      ok('24b. …the marker it carries: bound', await bind1(marked2.pid!, m2s, { marker: [MARK, 'ef'.repeat(16)] }) === 'bound');
    } finally {
      binder?.close();
      for (const c of kids) c.kill('SIGKILL'); // through the handles this test holds
    }

    // 24c. In a stop: the marker search names X (real, without the marker, in its own group),
    // as a stale read would. X keeps its start ticks, so only the attribution re-check stops it being taken.
    if (typeof replace === 'function' && typeof deps.relatedProcesses === 'function') {
      const realRelated = deps.relatedProcesses;
      const x = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', TOKEN], { stdio: 'ignore', detached: true });
      await sleep(400);
      const xt = procStart(x.pid!)!;
      const dir = project('attribution', { dev: 'node server.js' }, { 'server.js': listenJs });
      await startIn(dir);
      const restore = replace({
        relatedProcesses: async (...a: any[]) => {
          const found = await realRelated(...a);
          return { ...found, pids: [...found.pids, x.pid], starts: { ...(found.starts ?? {}), [x.pid!]: xt }, via: { ...(found.via ?? {}), [x.pid!]: 'marker' } };
        },
      });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
      const xRuns = !(await exitedWithin(x, 1_500));
      const said = `x ${xRuns ? 'runs' : 'STOPPED'}; ${r.verification?.status}: ${evidence(r).slice(0, 260)}`;
      ok('24c. a process named by a search whose reason no longer holds is never stopped', xRuns, said);
      ok('24c. …and it is not claimed: unverifiable, naming it as not shown to be the same process', r.verification?.status === 'unverifiable' && new RegExp(`could not confirm by a handle that process ${x.pid} was the same process`).test(evidence(r)), said);
      x.kill('SIGKILL'); // through the handle this test holds
    }
    const left24 = await ownProcesses();
    ok('24. no process of this test is left after section 24', left24.length === 0 || (await sweep(), (await ownProcesses()).length === 0), JSON.stringify(left24));
  } else {
    console.log('  SKIP: 24, the pidfd helper is Linux only');
  }

  // ── 25. Windows lifetimes: children made just before their parent ended (step 6, 2026-12-19) ──
  // The started process's lifetime ends when Node saw it exit (Node holds its handle until then, so
  // Windows gives its id to no other process before). A known process that has ended keeps a lifetime
  // too (from its creation to the last moment it was certainly running), so its children are found.
  console.log('\n--- 25. Windows lifetimes: children made just before their parent ended ---');
  {
    const ft = devTools['filetimeFromMs'];
    ok('25a. filetimeFromMs exists', typeof ft === 'function');
    if (typeof ft === 'function') ok('25a. …the Unix epoch and one second after, as FILETIME digits', ft(0) === '116444736000000000' && ft(1000) === '116444736010000000', `${ft(0)} ${ft(1000)}`);
    const later = devTools['windowsRootAliveAt'];
    ok('25b. windowsRootAliveAt exists', typeof later === 'function');
    if (typeof later === 'function') {
      ok('25b. the started process\'s lifetime ends when Node saw it exit, if that is later than the last table read', later({ aliveAt: '1000', exitedAt: '5000' }) === '5000' && later({ aliveAt: '6000', exitedAt: '5000' }) === '6000' && later({ aliveAt: '1000' }) === '1000' && later({}) === undefined);
    }
    const tf = devTools['treeFrom'];
    if (typeof tf === 'function') {
      const table = (rows: Array<[number, number, string]>) => new Map(rows.map(([p, pp, s]) => [p, { ppid: pp, start: s }]));
      // Root 100 exited (created 500, seen running until 3000). Known process K=200 (created 1000) ended; certainly running until 2000.
      const dead = new Map([[200, { start: '1000', until: '2000' }]]);
      const rows: Array<[number, number, string]> = [[201, 200, '1500'], [202, 200, '2500'], [203, 201, '1600']];
      const got = [...tf(table(rows), 100, { rootExited: true, rootCreated: '500', rootAliveAt: '3000', deadParents: dead })].sort();
      ok('25c. a child of an ended known process, made in its lifetime, is found, and what it started', JSON.stringify(got) === '[201,203]', JSON.stringify(got));
      const reused = [...tf(table([...rows, [200, 4, '1200']]), 100, { rootExited: true, rootCreated: '500', rootAliveAt: '3000', deadParents: dead })].sort();
      ok('25c. …not one made after a later process took its id', !reused.includes(201) && !reused.includes(202), JSON.stringify(reused));
      const alive = [...tf(table([...rows, [200, 4, '1000']]), 100, { rootExited: true, rootCreated: '500', rootAliveAt: '3000', deadParents: dead })].sort();
      ok('25c. …and none through a parent that still runs but is not the server\'s', !alive.includes(201), JSON.stringify(alive));
      const nodead = [...tf(table(rows), 100, { rootExited: true, rootCreated: '500', rootAliveAt: '3000' })].sort();
      ok('25c. without that lifetime, none (as before)', nodead.length === 0, JSON.stringify(nodead));
    }

    // 25d. With Windows simulated: after JARVIS stopped K through its handle, later tree reads get K's lifetime.
    if (process.platform === 'linux' && typeof replace === 'function') {
      const NEVER = 2147483000;
      const realTerminate = deps.terminate;
      const realState = deps.processState;
      const dir = project('lifetimes', { dev: 'node server.js' }, { 'server.js': listenJs });
      const s = await startIn(dir);
      const root = s.body?.pid as number;
      await sleep(300);
      const realTree = await deps.processTree(root);
      const real: Array<[number, number, string]> = [...(realTree ?? [])].filter((p) => p !== root).map((p) => [p, realTree.table.get(p).ppid, String(realTree.starts.get(p))]);
      const binder = await devTools['openProcessBinder']();
      const keys = new Map<number, string>();
      for (const [p, , st] of real) if ((await binder.bind([{ pid: p, start: Number(st) }])).get(`${p}:${st}`) === 'bound') keys.set(p, `${p}:${st}`);
      const seen: any[] = [];
      let reads = 0;
      let kStopped = false;
      const saved = Object.getOwnPropertyDescriptor(process, 'platform')!;
      const restore = replace({
        processTree: async (_root: number, _signal: any, _read: any, extra: any) => {
          seen.push(extra?.deadParents ? [...extra.deadParents.entries()] : null);
          const rows: Array<[number, number, string]> = reads++ < 2 ? [[root, 1, '1'], ...real, [NEVER, root, '133795000000000000']] : [...real];
          const table = Object.assign(new Map(rows.map(([p, pp, st]) => [p, { ppid: pp, start: st }])), { readAt: '133795000100000000' });
          return Object.assign(new Set(rows.map(([p]) => p)), { starts: new Map(rows.map(([p, , st]) => [p, st])), table });
        },
        relatedProcesses: async () => ({ pids: [], complete: false, reason: 'Windows cannot list processes that detached themselves' }),
        processState: (pid: number) => (pid === NEVER ? (kStopped ? 'gone' : 'running') : realState(pid)),
        terminate: async (targets: any[], ...rest: any[]) => {
          const out = new Map<number, string>();
          const roots = targets.filter((t) => t.root);
          if (roots.length) for (const [p, o] of await realTerminate(roots, ...rest)) out.set(p, o);
          for (const t of targets.filter((x) => !x.root)) {
            const key = keys.get(t.pid);
            if (key) { await binder.kill([key]); await sleep(200); }
            if (t.pid === NEVER) kStopped = true;
            out.set(t.pid, 'stopped');
          }
          return out;
        },
      });
      let r: any;
      try {
        Object.defineProperty(process, 'platform', { value: 'win32', configurable: true });
        r = await run({ action: 'stop_server', project: dir });
      } finally { Object.defineProperty(process, 'platform', saved); restore(); }
      const k = seen.slice(2).find((d) => d && d.some(([p]: [number]) => p === NEVER));
      ok('25d. after K was stopped through its handle, a later tree read is given K\'s lifetime (creation to a moment it certainly ran)', !!k && k.find(([p]: [number]) => p === NEVER)?.[1]?.start === '133795000000000000' && /^\d+$/.test(String(k.find(([p]: [number]) => p === NEVER)?.[1]?.until)),
        `${JSON.stringify(seen).slice(0, 300)} | ${r?.verification?.status}`);
      if ([...keys.values()].length) await binder.kill([...keys.values()]);
      binder.close();
      if (!(await endsWithin(root, 1_000))) await sweep([root]);
    }
  }

  // ── 26. A failed stop keeps its per-process result (A9, protected registry, 2026-12-19) ──
  console.log('\n--- 26. A failed stop keeps its per-process result ---');
  if (typeof replace === 'function') {
    const dir = project('failed-details', { dev: 'node server.js' }, { 'server.js': listenJs });
    const s = await startIn(dir);
    const root = s.body?.pid as number;
    const restore = replace({ killTree: async () => {}, terminate: async () => new Map() });
    let r: any;
    try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
    let d: any;
    try { d = JSON.parse((r as any).details ?? ''); } catch { /* reported below */ }
    const st = d?.stops?.[0];
    ok('26. a failed stop: the caller still gets each process and the cleanup levels (details)', !r.success && r.verification?.status === 'failed' && Array.isArray(st?.processes)
      && st?.processes?.some((p: any) => p.role === 'root' && p.terminated === 'running') && st?.trackedCleanupVerified === false && Array.isArray(st?.stillRunning) && st.stillRunning.includes(root),
      `${r.verification?.status} | ${String((r as any).details).slice(0, 200)}`);
    await run({ action: 'stop_server', project: dir }).catch(() => undefined);
    if (!(await endsWithin(root, 3_000))) await sweep([root]);
  }

  // ── 27. Windows after the deadline (Windows CI, 2026-12-19) ───────────────────
  // F2: once the call's time ran out, the stop through handles still runs (its own short limit), so the
  // server's children are not left running. F4: no further tree reads after the deadline (each is a
  // PowerShell call), so the stop ends within its grace. Windows is simulated; nothing real is signalled.
  console.log('\n--- 27. Windows after the deadline ---');
  if (process.platform === 'linux' && typeof replace === 'function') {
    const NEVER = 2147483000;
    const asWin = async <T>(fn: () => Promise<T>): Promise<T> => {
      const saved = Object.getOwnPropertyDescriptor(process, 'platform')!;
      Object.defineProperty(process, 'platform', { value: 'win32', configurable: true });
      try { return await fn(); } finally { Object.defineProperty(process, 'platform', saved); }
    };
    // 27a. A stand-in powershell.exe answers "stopped" for each record in the script it is given.
    const psDir = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-devown-ps-'));
    const psJs = "const s = process.argv.slice(1).join(' '); for (const m of s.matchAll(/,@\\((\\d+),/g)) console.log(m[1] + ',stopped');";
    fs.writeFileSync(path.join(psDir, 'powershell.exe'), `#!/bin/sh\nexec ${JSON.stringify(process.execPath)} -e ${JSON.stringify(psJs)} -- "$@"\n`, { mode: 0o755 });
    const savedPath = process.env['PATH'];
    const late = new AbortController(); late.abort();
    let out: any;
    try {
      process.env['PATH'] = `${psDir}:${savedPath}`;
      out = await asWin(() => deps.terminate([{ pid: NEVER, start: '133795000000000000', ppid: 5 }], late.signal));
    } finally { process.env['PATH'] = savedPath; }
    ok('27a. F2: the call\'s time already ran out, yet the stop through handles still runs (not "unverified")', out?.get(NEVER) === 'stopped', String(out?.get(NEVER)));
    fs.rmSync(psDir, { recursive: true, force: true });

    // 27b. Each tree read takes 600 ms (as PowerShell does); the first kill never returns; budget 3 s, grace 2 s.
    const dir = project('win-deadline', { dev: 'node server.js' }, { 'server.js': listenJs });
    const s = await startIn(dir);
    const root = s.body?.pid as number;
    await sleep(300);
    const realTree = await deps.processTree(root);
    const real: Array<[number, number, string]> = [...(realTree ?? [])].filter((p) => p !== root).map((p) => [p, realTree.table.get(p).ppid, String(realTree.starts.get(p))]);
    const binder = await devTools['openProcessBinder']();
    const keys = new Map<number, string>();
    for (const [p, , st] of real) if ((await binder.bind([{ pid: p, start: Number(st) }])).get(`${p}:${st}`) === 'bound') keys.set(p, `${p}:${st}`);
    const realTerminate = deps.terminate;
    const realState = deps.processState;
    const reads: number[] = [];
    let t0 = 0;
    let neverStopped = false;
    const restore = replace({
      killTree: () => new Promise<void>(() => { /* never returns */ }),
      processTree: async () => {
        reads.push(Date.now() - t0);
        await sleep(600);
        const rows: Array<[number, number, string]> = [[root, 1, '1'], ...real, [NEVER, root, '133795000000000000']];
        const table = Object.assign(new Map(rows.map(([p, pp, st]) => [p, { ppid: pp, start: st }])), { readAt: '133795000100000000' });
        return Object.assign(new Set(rows.map(([p]) => p)), { starts: new Map(rows.map(([p, , st]) => [p, st])), table });
      },
      relatedProcesses: async () => ({ pids: [], complete: false, reason: 'Windows cannot list processes that detached themselves' }),
      processState: (pid: number) => (pid === NEVER ? (neverStopped ? 'gone' : 'running') : realState(pid)),
      terminate: async (targets: any[], ...rest: any[]) => {
        await sleep(600);
        const o = new Map<number, string>();
        const roots = targets.filter((x) => x.root);
        if (roots.length) for (const [p, v] of await realTerminate(roots, ...rest)) o.set(p, v);
        for (const x of targets.filter((y) => !y.root)) {
          const key = keys.get(x.pid);
          if (key) await binder.kill([key]);
          if (x.pid === NEVER) neverStopped = true;
          o.set(x.pid, 'stopped');
        }
        return o;
      },
    });
    process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'] = '3000';
    process.env['JARVIS_TOOL_STOP_GRACE_MS'] = '2000';
    let r: any;
    try {
      t0 = Date.now();
      r = await asWin(() => run({ action: 'stop_server', project: dir }));
    } finally {
      restore();
      delete process.env['JARVIS_TOOL_BUDGET_MEDIUM_MS'];
      delete process.env['JARVIS_TOOL_STOP_GRACE_MS'];
    }
    const took = Date.now() - t0;
    const afterDeadline = reads.filter((ms) => ms >= 3_000);
    ok('27b. F4: no tree read starts after the deadline (each is a PowerShell call)', afterDeadline.length === 0, `reads at ${JSON.stringify(reads)} ms`);
    ok('27b. …and the stop ends within budget and grace with a definite result, never "outcome unknown"', !/outcome unknown/i.test(r.output) && !!r.verification && took < 5_000, `${took} ms: ${r.output.slice(0, 200)}`);
    ok('27b. …and it says the search was cut short by the time, never a clean claim', r.verification?.status !== 'verified' && /time for this step ran out/.test(evidence(r)), evidence(r).slice(0, 260));
    if ([...keys.values()].length) await binder.kill([...keys.values()]);
    binder.close();
    if (!(await endsWithin(root, 2_000))) await sweep([root]);
  } else {
    console.log('  SKIP: 27, the Windows simulation runs on Linux only (it replaces process.platform)');
  }
} catch (err) {
  console.error('  FAIL: the test stopped:', err);
  failed++;
} finally {
  for (const p of [...new Set([...(await servers()).map((s: any) => s.pid), ...startedPids])]) {
    await run({ action: 'stop_server', pid: p }).catch(() => undefined);
  }
  // Last resort, whatever the code under test did: this test's own processes, found by
  // TOKEN and stopped identity-checked (never by a bare id: one that ended may be another
  // program's now; a Windows CI runner was lost after a cleanup that did that, 2026-12-17).
  await sweep();
  let left = await ownProcesses();
  for (let i = 0; i < 50 && left.length; i++) { await sleep(100); left = await ownProcesses(); }
  ok('no process of this test is left running', left.length === 0, JSON.stringify(left));
  try { fs.rmSync(base, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: a child may still hold it */ }
}

console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
