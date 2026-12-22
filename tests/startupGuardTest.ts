/**
 * tests/startupGuardTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner-approved, 2026-12-17 (protected jarvis.ts, separate change): a JARVIS
 * started by a server that JARVIS's dev tool started (start_server) stops
 * before anything else of JARVIS runs. The dev tool gives every server it
 * starts JARVIS_DEV_SERVER_ID (tools/devTools.ts, DEV_SERVER_MARKER); what the
 * server starts inherits it. A static check of package.json scripts cannot see
 * a program that imports jarvis.ts from its own code; this guard can.
 *
 *  1. jarvis.ts imports system/startupGuard.ts first, before dotenv/config;
 *     the guard imports nothing; it reads the variable the dev tool sets.
 *  2. The marker set (any non-empty value): refused; absent or empty: not.
 *  3. Order, with the real guard: a module imported after it is never
 *     evaluated when the marker is set, and is without it. A .env holding the
 *     variable does not block a manual start (the guard runs before dotenv).
 *  4. The real jarvis.ts with the marker: exit code 78, the refusal only, and
 *     no file written, socket opened, connection made or process started by
 *     JARVIS's code (a tracer preloaded with --import records them, and stops
 *     the process before the first one). The tracer itself is checked first.
 *  5. Through the dev tool: a server script that imports jarvis.ts from a
 *     file, an alias of one, and a predev script of one: all stop at the guard
 *     (the start fails, saying why); a harmless server in the same shape starts.
 *  6. This test's own environment has no marker (normal test runs never do).
 */

import { spawnSync } from 'child_process';
import * as fs from 'fs';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { createRequire } from 'module';
import { fileURLToPath, pathToFileURL } from 'url';

const MARK = 'JARVIS_DEV_SERVER_ID';
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);
const tsxCli = require.resolve('tsx/cli');
const tsxLoader = pathToFileURL(require.resolve('tsx')).href;
const guardFile = path.join(repo, 'system', 'startupGuard.ts');
const guardUrl = pathToFileURL(guardFile).href;
const jarvisUrl = pathToFileURL(path.join(repo, 'jarvis.ts')).href;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-guard-')));
const dir = (name: string) => { const d = path.join(base, name); fs.mkdirSync(d, { recursive: true }); return d; };
/** The environment of a child: this one, without the marker, plus `extra`. */
const envWith = (extra: Record<string, string> = {}) => {
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) if (v !== undefined && k !== MARK) env[k] = v;
  return { ...env, ...extra };
};
const MARKER_VALUE = 'ab'.repeat(16);

/**
 * A tracer, preloaded before anything else: records each file write, folder
 * made, socket listened on, connection, request and process started whose
 * stack has a frame outside node_modules (JARVIS's or this test's code, not
 * tsx's cache or npm), and stops the process before doing the first one.
 * Writes what it saw to `out` at exit.
 */
const tracerFile = path.join(base, 'tracer.mjs');
fs.writeFileSync(tracerFile, `
import fs from 'node:fs'; import net from 'node:net'; import cp from 'node:child_process';
import http from 'node:http'; import https from 'node:https'; import dgram from 'node:dgram';
import { syncBuiltinESMExports } from 'node:module'; import { fileURLToPath } from 'node:url';
const out = globalThis.__guardTraceOut ?? process.env.GUARD_TRACE_OUT;
const self = [import.meta.url, fileURLToPath(import.meta.url)];
const write = fs.writeFileSync;
const calls = [];
const codeFrame = () => (new Error().stack ?? '').split('\\n').slice(3)
  .find((l) => /(?:file:|\\/|[A-Za-z]:\\\\)/.test(l) && !l.includes('node_modules') && !l.includes('node:') && !self.some((s) => l.includes(s)));
const wrap = (obj, name, label) => {
  const orig = obj?.[name];
  if (typeof orig !== 'function') return;
  obj[name] = function (...args) {
    const frame = codeFrame();
    if (frame) { calls.push(label + ' ' + frame.trim()); process.exit(99); }
    return orig.apply(this, args);
  };
};
for (const n of ['writeFileSync', 'appendFileSync', 'mkdirSync', 'writeFile', 'appendFile', 'mkdir', 'createWriteStream', 'rmSync', 'unlinkSync', 'renameSync', 'copyFileSync', 'mkdtempSync', 'symlinkSync', 'watch', 'watchFile']) wrap(fs, n, 'fs.' + n);
for (const n of ['writeFile', 'appendFile', 'mkdir', 'rm', 'unlink', 'rename', 'copyFile', 'mkdtemp']) wrap(fs.promises, n, 'fs.promises.' + n);
for (const n of ['spawn', 'spawnSync', 'exec', 'execSync', 'execFile', 'execFileSync', 'fork']) wrap(cp, n, 'child_process.' + n);
wrap(net.Server.prototype, 'listen', 'net.Server.listen'); wrap(net, 'connect', 'net.connect'); wrap(net, 'createConnection', 'net.createConnection');
for (const m of [http, https]) { wrap(m, 'request', 'http.request'); wrap(m, 'get', 'http.get'); }
wrap(dgram, 'createSocket', 'dgram.createSocket');
wrap(globalThis, 'fetch', 'fetch');
syncBuiltinESMExports();
process.on('exit', () => { if (out) write(out, JSON.stringify(calls)); });
`);
const tracerUrl = pathToFileURL(tracerFile).href;
const readTrace = (file: string): string[] | undefined => { try { return JSON.parse(fs.readFileSync(file, 'utf8')); } catch { return undefined; } };

try {
  // ── 6 (first). This test's own environment ───────────────────────────────
  console.log('\n--- The test\'s own environment ---');
  ok('6. normal test runs have no start marker', process.env[MARK] === undefined);

  // ── 1. Where the guard sits ─────────────────────────────────────────────
  console.log('\n--- 1. jarvis.ts imports the guard first ---');
  const main = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
  const imports = main.split(/\r?\n/).filter((l) => /^\s*import\s/.test(l));
  ok('1. the first import of jarvis.ts is the startup guard', imports[0]?.trim() === "import './system/startupGuard.js';", imports[0]);
  ok('1. …before dotenv/config (a .env is read only after it)', imports[1]?.trim() === "import 'dotenv/config';", imports[1]);
  const guardSrc = fs.existsSync(guardFile) ? fs.readFileSync(guardFile, 'utf8') : '';
  ok('1. the guard exists and imports nothing (nothing of JARVIS runs before it)', !!guardSrc && !/^\s*(?:import|export\s+[^;]*\sfrom)\s/m.test(guardSrc) && !/\brequire\s*\(/.test(guardSrc) && !/\bimport\s*\(/.test(guardSrc));
  const guard: Record<string, any> = guardSrc ? await import('../system/startupGuard.js') : {};
  const devTools: Record<string, any> = await import('../tools/devTools.js');
  ok('1. the guard reads the variable the dev tool sets', guard['STARTUP_MARKER'] === MARK && devTools['DEV_SERVER_MARKER'] === MARK, `${guard['STARTUP_MARKER']} / ${devTools['DEV_SERVER_MARKER']}`);

  // ── 2. When it refuses ──────────────────────────────────────────────────
  console.log('\n--- 2. When the guard refuses ---');
  const refusal = guard['startupRefusal'];
  ok('2. startupRefusal exists', typeof refusal === 'function');
  if (typeof refusal === 'function') {
    ok('2. no marker: not refused (a manual start)', refusal({}) === undefined);
    ok('2. an empty marker: not refused', refusal({ [MARK]: '' }) === undefined);
    const said = refusal({ [MARK]: MARKER_VALUE });
    ok('2. the marker set: refused, saying why, without the value', typeof said === 'string' && /second copy/.test(said) && !said.includes(MARKER_VALUE), String(said));
    ok('2. the exit code is 78', guard['STARTUP_REFUSED_EXIT_CODE'] === 78);
  }

  // ── 3. Order: nothing imported after the guard runs ─────────────────────
  console.log('\n--- 3. Nothing after the guard runs ---');
  {
    const d = dir('order');
    fs.writeFileSync(path.join(d, 'side.mts'), `import * as fs from 'fs'; fs.writeFileSync(${JSON.stringify(path.join(d, 'side-ran'))}, '1'); console.log('SIDE');`);
    fs.writeFileSync(path.join(d, 'entry.mts'), `import ${JSON.stringify(guardUrl)};\nimport './side.mts';\nconsole.log('ENTRY');`);
    const withMark = spawnSync(process.execPath, [tsxCli, 'entry.mts'], { cwd: d, encoding: 'utf8', timeout: 60_000, env: envWith({ [MARK]: MARKER_VALUE }) });
    ok('3. marker set: exit code 78, the module after the guard never ran', withMark.status === 78 && !fs.existsSync(path.join(d, 'side-ran')) && !/SIDE|ENTRY/.test(withMark.stdout),
      `exit ${withMark.status}; ${`${withMark.stdout}${withMark.stderr}`.slice(0, 200)}`);
    ok('3. …and it says why, on stderr', /second copy/.test(withMark.stderr), withMark.stderr.slice(0, 200));
    const without = spawnSync(process.execPath, [tsxCli, 'entry.mts'], { cwd: d, encoding: 'utf8', timeout: 60_000, env: envWith() });
    ok('3. no marker: everything runs', without.status === 0 && fs.existsSync(path.join(d, 'side-ran')) && /SIDE[\s\S]*ENTRY/.test(without.stdout), `exit ${without.status}; ${without.stdout.slice(0, 120)}`);

    const e = dir('dotenv');
    fs.writeFileSync(path.join(e, '.env'), `${MARK}=from-dotenv\n`);
    const dotenvUrl = pathToFileURL(require.resolve('dotenv/config')).href;
    fs.writeFileSync(path.join(e, 'entry.mts'), `import ${JSON.stringify(guardUrl)};\nimport ${JSON.stringify(dotenvUrl)};\nconsole.log('STARTED ' + process.env.${MARK});`);
    const viaDotenv = spawnSync(process.execPath, [tsxCli, 'entry.mts'], { cwd: e, encoding: 'utf8', timeout: 60_000, env: envWith() });
    ok('3. a .env that holds the variable does not block a manual start (read after the guard)', viaDotenv.status === 0 && /STARTED from-dotenv/.test(viaDotenv.stdout), `exit ${viaDotenv.status}; ${`${viaDotenv.stdout}${viaDotenv.stderr}`.slice(0, 160)}`);
  }

  // ── 4. The real jarvis.ts with the marker ───────────────────────────────
  console.log('\n--- 4. jarvis.ts started with the marker ---');
  {
    // The tracer first: a module outside node_modules that writes a file is seen and stopped.
    const c = dir('tracer-check');
    fs.writeFileSync(path.join(c, 'writes.mts'), `import * as fs from 'fs'; fs.writeFileSync(${JSON.stringify(path.join(c, 'written'))}, '1');`);
    const traceC = path.join(c, 'trace.json');
    const check = spawnSync(process.execPath, ['--import', tracerUrl, '--import', tsxLoader, path.join(c, 'writes.mts')], { cwd: c, encoding: 'utf8', timeout: 60_000, env: envWith({ GUARD_TRACE_OUT: traceC }) });
    const seen = readTrace(traceC);
    ok('4. (the tracer works) a write by code outside node_modules is seen, and stopped before it happens', check.status === 99 && !!seen && seen.length === 1 && /writeFileSync/.test(seen[0]!) && !fs.existsSync(path.join(c, 'written')),
      `exit ${check.status}; ${JSON.stringify(seen)}; ${check.stderr.slice(0, 160)}`);

    const w = dir('jarvis-run');
    const workspace = dir('jarvis-run-workspace');
    const trace = path.join(w, 'trace.json');
    const t0 = Date.now();
    const r = spawnSync(process.execPath, ['--import', tracerUrl, '--import', tsxLoader, path.join(repo, 'jarvis.ts')], {
      cwd: w, encoding: 'utf8', timeout: 120_000,
      env: envWith({ [MARK]: MARKER_VALUE, GUARD_TRACE_OUT: trace, JARVIS_WORKSPACE_ROOT: workspace, JARVIS_DATA_ROOT: workspace }),
    });
    const took = Date.now() - t0;
    const calls = readTrace(trace);
    ok('4. jarvis.ts with the marker: exit code 78, at once', r.status === 78, `exit ${r.status} after ${took} ms; ${`${r.stdout}${r.stderr}`.slice(0, 300)}`);
    ok('4. …JARVIS\'s code wrote no file, opened no socket, made no connection, started no process', Array.isArray(calls) && calls.length === 0, JSON.stringify(calls).slice(0, 300));
    ok('4. …said only the refusal (no other module printed anything)', r.stdout.trim() === '' && /second copy/.test(r.stderr) && !/^\[/m.test(r.stderr), `${r.stdout.slice(0, 120)} | ${r.stderr.slice(0, 200)}`);
    ok('4. …and its folders stayed empty', fs.readdirSync(workspace).length === 0, JSON.stringify(fs.readdirSync(workspace)));
  }

  // ── 5. Through the dev tool ─────────────────────────────────────────────
  console.log('\n--- 5. A second JARVIS through the dev tool ---');
  {
    const projects = dir('projects');
    const workspace = dir('workspace');
    for (const d of [path.join(workspace, 'memory'), path.join(workspace, 'data')]) fs.mkdirSync(d, { recursive: true });
    Object.assign(process.env, {
      JARVIS_WORKSPACE_ROOT: workspace, JARVIS_DATA_ROOT: workspace, JARVIS_PROJECT_DIRS: projects,
      JARVIS_LEVEL2_POLICY: 'ask', JARVIS_DEV_SERVER_START_MS: '30000', JARVIS_TOOL_RATE_LIMITS: '0,0,0,0,0',
    });
    // The tool itself (its result keeps the server's last output lines): the
    // registry's approval and risk checks are tested elsewhere.
    const tool = devTools['devTool'];
    const run = async (args: Record<string, unknown>): Promise<any> => JSON.parse(await tool.execute(args));
    const freePort = async () => {
      const s = net.createServer();
      await new Promise<void>((ready) => s.listen(0, '127.0.0.1', () => ready()));
      const p = (s.address() as net.AddressInfo).port;
      await new Promise((closed) => s.close(closed));
      return p;
    };
    const node = `node ${JSON.stringify(tsxCli)}`;
    /** A project whose server program loads the tracer, then imports jarvis.ts from its own code. */
    const project = (name: string, scripts: Record<string, string>) => {
      const d = dir(path.join('projects', name));
      fs.writeFileSync(path.join(d, 'package.json'), JSON.stringify({ name, private: true, scripts }, null, 2));
      fs.writeFileSync(path.join(d, 'start.mts'), `globalThis.__guardTraceOut = ${JSON.stringify(path.join(d, 'trace.json'))};
        await import(${JSON.stringify(tracerUrl)});
        await import(${JSON.stringify(jarvisUrl)});`);
      fs.writeFileSync(path.join(d, 'ok.mts'), `import * as http from 'http';
        http.createServer((q, a) => a.end('hi')).listen(Number(process.env.PORT), '127.0.0.1', () => console.log('ready on http://localhost:' + process.env.PORT));`);
      return d;
    };
    const cases: Array<[string, Record<string, string>]> = [
      ['a server program that imports jarvis.ts', { dev: `${node} start.mts` }],
      ['an alias of it ("dev": "npm run boot")', { dev: 'npm run boot', boot: `${node} start.mts` }],
      ['a predev script that runs it', { predev: `${node} start.mts`, dev: `${node} ok.mts` }],
    ];
    for (const [label, scripts] of cases) {
      const d = project(label.replace(/\W+/g, '-').slice(0, 40), scripts);
      const t0 = Date.now();
      const r = await run({ action: 'start_server', project: d, script: 'dev', port: await freePort() });
      const took = Date.now() - t0;
      const calls = readTrace(path.join(d, 'trace.json'));
      ok(`5. ${label}: not started (the server stopped at once)`, r.check?.status === 'failed' && /stopped at once/.test(r.check?.evidence ?? ''), `${took} ms: ${JSON.stringify(r.check ?? r.error).slice(0, 200)}`);
      ok(`5. ${label}: stopped by the startup guard, which says why`, /second copy/.test(String(r.output ?? '')), String(r.output ?? r.error).slice(-300));
      ok(`5. ${label}: JARVIS's code did nothing before it stopped`, Array.isArray(calls) && calls.length === 0, `${calls === undefined ? 'no trace: the server program never ran' : JSON.stringify(calls).slice(0, 200)}`);
      if (r.pid) await run({ action: 'stop_server', pid: r.pid }).catch(() => undefined);
    }
    const harmless = project('harmless', { dev: `${node} ok.mts` });
    const r = await run({ action: 'start_server', project: harmless, script: 'dev', port: await freePort() });
    ok('5. the same shape, a harmless server: started and verified (the refusals above were the guard\'s)', r.success && r.check?.status === 'verified', JSON.stringify(r.check ?? r.error).slice(0, 200));
    await run({ action: 'stop_server', project: harmless }).catch(() => undefined);
    await sleep(200);
  }
} catch (err) {
  console.error('  FAIL: the test stopped:', err);
  failed++;
} finally {
  try { fs.rmSync(base, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: a child may still hold it */ }
}

console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
