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
 * 11. Stopping: taskkill (or the process-group kill) is bounded in time, and the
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
 *
 * Real processes: small node servers in temporary projects. Nothing else runs.
 */

import { spawnSync } from 'child_process';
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
const freePort = async () => { const s = await listen(); const p = portOf(s); await new Promise((r) => s.close(r)); return p; };
function project(name: string, scripts: Record<string, string>, files: Record<string, string> = {}): string {
  const dir = path.join(projects, name);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ name, version: '1.0.0', private: true, scripts }, null, 2));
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
 * What a stop that worked reports (owner's decision, 2026-12-17): verified only
 * on Linux, where the marker search can find processes that detached
 * themselves; elsewhere they cannot be ruled out, so unverifiable.
 */
const stopStatus = process.platform === 'linux' ? 'verified' : 'unverifiable';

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
    const silentPid: number | undefined = r.body?.pid ?? (Number(/process (\d+)\)/.exec(r.output)?.[1]) || undefined);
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
        const kid = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { detached: true, stdio: 'ignore' });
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

    // 11b. taskkill (or the group kill) never returns: bounded, then each process is stopped.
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
      restore = replace({ killTree: async () => {}, terminate: () => {} });
      try { r = await run({ action: 'stop_server', project: family }); } finally { restore(); }
      ok('11c. a process that cannot be stopped: not verified, said to be still running', !r.success && /still running/.test(r.output), (r.verification?.evidence ?? r.output).slice(0, 200));
      r = await run({ action: 'stop_server', project: family });
      ok('11c. …stopped afterwards with the real kill (the test cleans up)', r.success && await endsWithin(kid), (r.verification?.evidence ?? r.output).slice(0, 160));

      // 11d. The tree cannot be read: the stop is not verified.
      ({ s, kid } = await startFamily());
      restore = replace({ processTree: async () => undefined });
      try { r = await run({ action: 'stop_server', project: family }); } finally { restore(); }
      ok('11d. child processes cannot be checked: unverifiable, never verified', r.verification?.status === 'unverifiable' && /could not check/i.test(r.verification?.evidence ?? ''), `${r.verification?.status}: ${r.verification?.evidence ?? r.output.slice(0, 160)}`);
      try { process.kill(kid, 'SIGKILL'); } catch { /* gone */ }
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
    const judge = (label: string, x: Awaited<ReturnType<typeof escape>>) => {
      const st = x.r.verification?.status;
      const said = `child ${x.kid} ${x.kidEnded ? 'ended' : 'RUNNING'}; ${st}: ${evidence(x.r).slice(0, 220)}`;
      ok(`${label}: the server started`, x.s.success, evidence(x.s).slice(0, 160));
      ok(`${label}: never "verified" while the child still runs`, x.kid !== undefined && (st !== 'verified' || x.kidEnded), said);
      if (process.platform === 'linux') ok(`${label}: Linux, found (start marker or process group) and stopped, the stop verified`, x.kidEnded && st === 'verified', said);
      else ok(`${label}: ${process.platform}, cannot be ruled out, so not verified`, st === 'unverifiable' || st === 'failed', said);
      if (x.kid && !x.kidEnded) { try { process.kill(x.kid, 'SIGKILL'); } catch { /* gone */ } }
    };
    /** The middle process of a double start: starts the child, writes both ids, exits. */
    const middle = (detached: boolean, kidCode: string, clearEnv = false) => JSON.stringify(
      `const k = require('child_process').spawn(process.execPath, ['-e', ${JSON.stringify(kidCode)}], { detached: ${detached}, stdio: 'ignore'${clearEnv ? ', env: {}' : ''} }); k.unref();
       require('fs').writeFileSync('kid.pid', String(k.pid)); require('fs').writeFileSync('mid.pid', String(process.pid));`);
    const middleGone = async (dir: string) => {
      const mid = await readPid(path.join(dir, 'mid.pid'));
      if (mid) await endsWithin(mid);
    };
    if (process.platform !== 'win32') {
      // 12a. Created after the tree was read: in the SIGTERM handler, in a new session.
      judge('12a. a detached child started while the server was being stopped', await escape('late', { 'server.js': `${listenJs}
        process.on('SIGTERM', () => { const k = require('child_process').spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { detached: true, stdio: 'ignore' }); k.unref(); require('fs').writeFileSync('kid.pid', String(k.pid)); process.exit(0); });` }));
    }
    // 12b. Its parent had exited before the stop (a double start): no parent chain leads to it.
    judge('12b. a detached grandchild whose parent had already exited', await escape('orphan', { 'server.js': `${listenJs}
      require('child_process').spawn(process.execPath, ['-e', ${middle(true, 'setInterval(() => {}, 1000)')}], { stdio: 'ignore' });` }, middleGone));
    if (process.platform !== 'win32') {
      // 12c. Still in the server's process group, ignores SIGTERM, not in the tree read before the kill.
      judge('12c. a grandchild in the server\'s group that ignores SIGTERM', await escape('stubborn', { 'server.js': `${listenJs}
        require('child_process').spawn(process.execPath, ['-e', ${middle(false, "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)")}], { stdio: 'ignore' });` }, middleGone));
      // 12c'. The same, with its environment cleared (no marker): only the group search finds it.
      judge('12c\'. a grandchild in the server\'s group, with no environment, that ignores SIGTERM', await escape('stubborn-bare', { 'server.js': `${listenJs}
        require('child_process').spawn(process.execPath, ['-e', ${middle(false, "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)", true)}], { stdio: 'ignore' });` }, middleGone));
    }

    // 12h. A process that appeared just after the first search (simulated: the first
    // search misses it) is found by the search that runs again after the stop.
    if (typeof replace === 'function' && typeof deps.relatedProcesses === 'function') {
      const realRelated = deps.relatedProcesses;
      let searches = 0;
      const restore = replace({ relatedProcesses: async (...a: any[]) => (++searches === 1 ? { pids: [], complete: true } : realRelated(...a)) });
      try {
        judge('12h. a detached grandchild the first search missed', await escape('missed', { 'server.js': `${listenJs}
          require('child_process').spawn(process.execPath, ['-e', ${middle(true, 'setInterval(() => {}, 1000)')}], { stdio: 'ignore' });` }, middleGone));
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
          ok('12e. the stop reports the root process, the port and the process tree separately', !!st && st.rootEnded === true && st.portClosed === true && typeof st.treeVerified === 'boolean'
            && /root process ended/.test(evidence(r)) && /port closed/.test(evidence(r)) && /process tree/.test(evidence(r)), `${JSON.stringify(st)} | ${evidence(r).slice(0, 220)}`);
          ok(`12e. …the tree counts as verified only on Linux (here: ${stopStatus})`, st?.treeVerified === (process.platform === 'linux') && r.verification?.status === stopStatus, `${r.verification?.status}: ${evidence(r).slice(0, 200)}`);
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
      const spawnWith = (env: Record<string, string>, extra: Record<string, unknown> = {}) => {
        const c = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { env, stdio: 'ignore', ...extra });
        if (c.pid) startedPids.push(c.pid);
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
      for (const p of [exact, longer, inside, suffix, foreign]) { if (p) { try { process.kill(p, 'SIGKILL'); } catch { /* gone */ } } }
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
          const kid = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { detached: true, stdio: 'ignore' });
          kid.unref();
          require('fs').writeFileSync('kid.pid', String(kid.pid));
          ${listenJs}`,
      });
      const realState = deps.processState;
      for (const [as, want] of [['denied', 'failed'], ['unknown', 'unverifiable']] as const) {
        fs.rmSync(path.join(family, 'kid.pid'), { force: true });
        await startIn(family);
        const kid = await readPid(path.join(family, 'kid.pid'));
        if (kid) startedPids.push(kid);
        const restore = replace({ processState: (pid: number) => (pid === kid ? as : realState(pid)) });
        let r: any;
        try { r = await run({ action: 'stop_server', project: family }); } finally { restore(); }
        const said = `${r.verification?.status}: ${evidence(r).slice(0, 220)}`;
        if (as === 'denied') {
          ok('13b. a child JARVIS may not stop (EPERM): never verified, reported still running', !r.success && r.verification?.status !== 'verified' && /still running/.test(evidence(r)) && new RegExp(`${kid}`).test(evidence(r)) && /may not stop/.test(evidence(r)), said);
        } else {
          ok('13c. a child whose state cannot be read: unverifiable, naming it', r.success && r.verification?.status === want && new RegExp(`could not check process ${kid}`).test(evidence(r)), said);
        }
        if (kid) { try { process.kill(kid, 'SIGKILL'); } catch { /* gone */ } }
        await run({ action: 'stop_server', project: family }).catch(() => undefined);
      }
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
      // pid,ppid,created (ms since 1970; empty when Windows gives none, as for the System process).
      const t = parseWin('100,4,1797500000000\r\n101,100,1797500001100\r\n\r\nnot a row\r\n102,101,1797500001200\r\n4,0,\r\n');
      ok('17. the Windows process table: process, parent and creation time', t.size === 4 && t.get(101)?.ppid === 100 && t.get(102)?.start === 1797500001200 && t.get(4)?.start === undefined, JSON.stringify([...t]));
      const sorted = (s: Set<number>) => JSON.stringify([...s].sort((a, b) => a - b));
      // The started process 100 (created at 1000) has ended; Windows gave id 100 to a new
      // process (created at 5000), which started 103. 104 is the server's own orphan.
      // 105 names 101 as its parent but is older than 101: that id belonged to another process.
      const table = new Map<number, { ppid: number; start?: number }>([
        [100, { ppid: 7, start: 5000 }], [101, { ppid: 100, start: 1100 }], [102, { ppid: 101, start: 1200 }],
        [103, { ppid: 100, start: 5100 }], [104, { ppid: 100, start: 2000 }], [105, { ppid: 101, start: 900 }],
      ]);
      ok('17. the started process ended and its id was given again: the new process and its children are not the server\'s',
        sorted(treeFrom(table, 100, { rootExited: true })) === '[101,102,104]', sorted(treeFrom(table, 100, { rootExited: true })));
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
        terminate: (pid: number) => { signalled.push(pid); realTerminate(pid); },
      });
      let r: any;
      try { r = await run({ action: 'stop_server', project: dir }); } finally { restore(); }
      ok('17. after the started process exited, its id is not signalled again', typeof root === 'number' && !signalled.includes(root), `root ${root}; signalled: ${JSON.stringify(signalled)}`);
      ok('17. …and the stop says the root process ended', r.body?.stops?.[0]?.rootEnded === true && /root process ended/.test(evidence(r)), `${r.verification?.status}: ${evidence(r).slice(0, 200)}`);
    }
  }
} catch (err) {
  console.error('  FAIL: the test stopped:', err);
  failed++;
} finally {
  for (const p of [...new Set([...(await servers()).map((s: any) => s.pid), ...startedPids])]) {
    await run({ action: 'stop_server', pid: p }).catch(() => undefined);
  }
  // Last resort, whatever the code under test did: every process this test started or
  // recorded (servers' own children are not JARVIS servers, so stop_server refuses them).
  for (const p of startedPids) {
    if (process.platform !== 'win32') { try { process.kill(-p, 'SIGKILL'); } catch { /* not a group, or gone */ } }
    try { process.kill(p, 'SIGKILL'); } catch { /* gone */ }
  }
  try { fs.rmSync(base, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: a child may still hold it */ }
}

console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
