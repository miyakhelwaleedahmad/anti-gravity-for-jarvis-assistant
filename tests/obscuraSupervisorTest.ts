/**
 * tests/obscuraSupervisorTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase D: the Obscura process, with a stand-in for `obscura mcp`
 * (tests/fixtures/fakeObscuraMcp.mjs). No real Obscura is needed.
 *
 *  1. Command: exactly `<JARVIS_OBSCURA_PATH> mcp`; a missing, unset or
 *     misnamed path is refused.
 *  2. Start-up: only on first use; the legacy handshake offering exactly
 *     2024-11-05, then notifications/initialized, never server/discover; a
 *     server answering another version is refused; a start-up that never
 *     answers ends at its time limit. No process is left either way.
 *  3. Environment: none of JARVIS's keys or Obscura's private-network,
 *     storage, search or token settings reach the process.
 *  4. Shutdown: idle stop, explicit stop, stop during start-up, JARVIS
 *     exiting; no process is left behind.
 *  5. Crash: during a call, an honest error and no repeat; the next call
 *     starts a new process; three crashes in the window: Obscura stays off.
 *  6. Time limits: a call that never answers ends at JARVIS's limit as an
 *     unknown outcome.
 *  7. One call at a time.
 *  8. The supervisor's own allow-list: a disabled, deferred or unknown tool is
 *     refused even when the adapter is bypassed; nothing reaches Obscura, and
 *     Obscura keeps running (review issue 7).
 */

import { spawn } from 'child_process';
import * as fs from 'fs';
import { createRequire } from 'module';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath, pathToFileURL } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..');
const FAKE = path.join(here, 'fixtures', 'fakeObscuraMcp.mjs');
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-obscura-sup-'));
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const alive = (pid: number | undefined): boolean => {
  if (!pid) return false;
  try { process.kill(pid, 0); return true; } catch { return false; }
};
async function gone(pid: number | undefined, ms = 5_000): Promise<boolean> {
  const end = Date.now() + ms;
  while (Date.now() < end) { if (!alive(pid)) return true; await sleep(50); }
  return !alive(pid);
}

let n = 0;
/** A control file for one stand-in; its log is <file>.log. */
function stand(control: Record<string, unknown> = {}) {
  const file = path.join(work, `control-${++n}.json`);
  fs.writeFileSync(file, JSON.stringify(control));
  const set = (c: Record<string, unknown>) => fs.writeFileSync(file, JSON.stringify(c));
  const entries = (): any[] => {
    try { return fs.readFileSync(`${file}.log`, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)); } catch { return []; }
  };
  const msgs = () => entries().filter((e) => e.type === 'msg').map((e) => e.msg);
  const starts = () => entries().filter((e) => e.type === 'start');
  const command = () => ({ command: process.execPath, args: [FAKE, file, 'mcp'] });
  return { file, set, entries, msgs, starts, command };
}

const { obscuraCommand, OBSCURA_PROTOCOL_VERSION } = await import('../control/obscura/obscuraConfig.js');
const { ObscuraSupervisor, ObscuraError } = await import('../control/obscura/obscuraSupervisor.js');
const { OUTCOME_UNKNOWN_MARK } = await import('../core/outcomeUnknown.js');
const sups: Array<InstanceType<typeof ObscuraSupervisor>> = [];
const make = (s: ReturnType<typeof stand>, opts: Record<string, unknown> = {}) => {
  const sup = new ObscuraSupervisor({ command: s.command, ...opts });
  sups.push(sup);
  return sup;
};

try {
  // ── 1. Command ──────────────────────────────────────────────────────────────
  console.log('\n--- 1. The command ---');
  ok('protocol version is 2024-11-05', OBSCURA_PROTOCOL_VERSION === '2024-11-05');
  const exeDir = fs.mkdtempSync(path.join(work, 'exe-'));
  const exe = path.join(exeDir, 'obscura.exe');
  fs.writeFileSync(exe, '');
  const cmd = obscuraCommand({ JARVIS_OBSCURA_PATH: exe });
  ok('the command is exactly <path> mcp', cmd.command === exe && JSON.stringify(cmd.args) === '["mcp"]', JSON.stringify(cmd));
  ok('…and cannot be changed afterwards', Object.isFrozen(cmd) && Object.isFrozen(cmd.args));
  const refused = (env: Record<string, string>) => { try { obscuraCommand(env); return ''; } catch (e) { return (e as Error).message; } };
  ok('JARVIS_OBSCURA_PATH unset: refused, naming the setting', /JARVIS_OBSCURA_PATH/.test(refused({})), refused({}));
  ok('a path that does not exist: refused', /not found|does not exist/i.test(refused({ JARVIS_OBSCURA_PATH: path.join(exeDir, 'missing', 'obscura.exe') })));
  const chrome = path.join(exeDir, 'chrome.exe');
  fs.writeFileSync(chrome, '');
  ok('a program not named obscura(.exe): refused', /obscura\.exe/i.test(refused({ JARVIS_OBSCURA_PATH: chrome })), refused({ JARVIS_OBSCURA_PATH: chrome }));
  ok('a folder: refused', refused({ JARVIS_OBSCURA_PATH: exeDir }) !== '');

  // ── 2. Start-up ─────────────────────────────────────────────────────────────
  console.log('\n--- 2. Start-up ---');
  {
    const s = stand();
    const sup = make(s);
    ok('nothing starts before the first use', !sup.running() && s.starts().length === 0);
    const tools = await sup.tools();
    ok('first use starts Obscura and lists its 38 tools', sup.running() && tools.length === 38, `${tools.length}`);
    const m = s.msgs();
    const init = m.find((x) => x.method === 'initialize');
    ok('the handshake offers exactly 2024-11-05', init?.params?.protocolVersion === '2024-11-05', String(init?.params?.protocolVersion));
    ok('…then notifications/initialized', m.findIndex((x) => x.method === 'notifications/initialized') > m.indexOf(init));
    ok('…and never server/discover', !m.some((x) => String(x.method).includes('discover')), m.map((x) => x.method).join(', '));
    ok('the arguments end in mcp (the stand-in is given its control file first)', JSON.stringify(s.starts()[0]?.argv.slice(-1)) === '["mcp"]');
    await sup.tools();
    ok('a second use does not start another process', s.starts().length === 1);
    const pid = sup.pid();
    await sup.stop();
    ok('stopped: no process left', await gone(pid));
  }
  {
    const s = stand({ protocolVersion: '2025-03-26' });
    const sup = make(s);
    const err = await sup.tools().then(() => undefined, (e) => e as Error);
    ok('a server answering another protocol version is refused', !!err && /2025-03-26|protocol/i.test(err.message), err?.message);
    const pid = s.starts()[0]?.pid;
    ok('…and its process is not left running', await gone(pid), String(pid));
  }
  {
    const s = stand({ noInit: true });
    const sup = make(s, { startTimeoutMs: 1_000 });
    const t0 = Date.now();
    const err = await sup.tools().then(() => undefined, (e) => e as Error);
    ok('a start-up that never answers ends at its time limit', !!err && /did not start|within/i.test(err.message) && Date.now() - t0 < 4_000, `${Date.now() - t0} ms: ${err?.message}`);
    ok('…and its process is not left running', await gone(s.starts()[0]?.pid));
  }

  // ── 3. Environment ──────────────────────────────────────────────────────────
  console.log('\n--- 3. Environment ---');
  {
    const secret = ['OBSCURA_ALLOW_PRIVATE_NETWORK', 'OBSCURA_STORAGE_DIR', 'OBSCURA_WEB_SEARCH', 'KEENABLE_API_KEY', 'OBSCURA_MCP_TOKEN', 'GEMINI_API_KEY', 'OPENROUTER_API_KEY', 'JARVIS_BRIDGE_TOKEN'];
    for (const k of secret) process.env[k] = k === 'OBSCURA_ALLOW_PRIVATE_NETWORK' ? '1' : `test-${k.toLowerCase()}`;
    const s = stand();
    const sup = make(s);
    await sup.tools();
    const env: string[] = s.starts()[0]?.env ?? [];
    const leaked = secret.filter((k) => env.includes(k));
    ok('none of these reach Obscura: private network, storage, search, token, JARVIS keys', leaked.length === 0 && env.length > 0, leaked.join(', ') || `${env.length} variables`);
    for (const k of secret) delete process.env[k];
    await sup.stop();
  }

  // ── 4. Shutdown ─────────────────────────────────────────────────────────────
  console.log('\n--- 4. Shutdown ---');
  {
    const s = stand();
    const sup = make(s, { idleMs: 600 });
    await sup.exclusive((c) => c.call('browser_count', { selector: 'a' }));
    const pid = sup.pid();
    ok('running after a call', alive(pid));
    await sleep(1_500);
    ok('stopped after the idle time', !sup.running() && await gone(pid));
    ok('…by closing its input first (Obscura ends on EOF)', s.entries().some((e) => e.type === 'eof'));
    await sup.exclusive((c) => c.call('browser_count', { selector: 'a' }));
    ok('the next call starts it again', sup.running() && s.starts().length === 2);
    await sup.stop();
  }
  {
    const s = stand({ ignoreEof: true });
    const sup = make(s);
    await sup.tools();
    const pid = sup.pid();
    await sup.stop();
    ok('explicit stop of an Obscura that ignores EOF: no process left', await gone(pid, 8_000));
  }
  {
    const s = stand({ initDelayMs: 1_500 });
    const sup = make(s);
    const starting = sup.tools().then(() => 'started', (e) => (e as Error).message);
    await sleep(300);
    await sup.stop();
    const outcome = await starting;
    ok('stop during start-up: the start-up is not completed', outcome !== 'started', outcome);
    ok('…and no process is left', await gone(s.starts()[0]?.pid));
  }
  {
    // JARVIS exits without stopping Obscura: the exit backstop ends it.
    const s = stand({ ignoreEof: true });
    const script = path.join(work, 'exit-child.mts');
    const mod = path.join(repo, 'control', 'obscura', 'obscuraSupervisor.ts');
    fs.writeFileSync(script, `
      const { ObscuraSupervisor } = await import(${JSON.stringify(pathToFileURL(mod).href)});
      const sup = new ObscuraSupervisor({ command: () => (${JSON.stringify(s.command())}) });
      await sup.tools();
      console.log('PID ' + sup.pid());
      process.exit(0);
    `);
    const tsx = createRequire(import.meta.url).resolve('tsx/cli');
    const out = await new Promise<string>((resolve) => {
      const child = spawn(process.execPath, [tsx, script], { cwd: repo, stdio: ['ignore', 'pipe', 'pipe'] });
      let text = '';
      child.stdout.on('data', (d) => { text += d; });
      child.stderr.on('data', (d) => { text += d; });
      child.on('exit', () => resolve(text));
    });
    const pid = Number(/PID (\d+)/.exec(out)?.[1]);
    ok('JARVIS exits without stopping Obscura (Obscura ignoring EOF): the exit backstop ends it', !!pid && await gone(pid, 8_000), out.trim().slice(0, 200));
  }

  // ── 5. Crash ────────────────────────────────────────────────────────────────
  console.log('\n--- 5. Crash ---');
  {
    const s = stand({ tools: { browser_count: 'crash' } });
    const sup = make(s, { crashLimit: 3, crashWindowMs: 60_000 });
    const err = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then(() => undefined, (e) => e);
    ok('Obscura exits during a call: an honest error', err instanceof ObscuraError && err.kind === 'stopped' && /stopped/i.test(err.message) && /not tried again/i.test(err.message), err?.message);
    ok('…marked as an unknown outcome', err?.outcomeUnknown === true);
    ok('…and the call was sent once, not repeated', s.msgs().filter((m) => m.method === 'tools/call').length === 1);
    ok('…no process left', await gone(s.starts()[0]?.pid));
    s.set({});
    const again = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' }));
    ok('the next call starts a new process and works', s.starts().length === 2 && !again.isError, JSON.stringify(again).slice(0, 100));
    s.set({ tools: { browser_count: 'crash' } });
    await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).catch(() => undefined);
    await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).catch(() => undefined);
    const startsBefore = s.starts().length;
    s.set({});
    const off = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then(() => undefined, (e) => e);
    ok('three crashes in the window: Obscura stays off, with a clear message', off instanceof ObscuraError && off.kind === 'off' && /3 times/.test(off.message), off?.message);
    ok('…and no new process is started', s.starts().length === startsBefore, `${s.starts().length} starts`);
  }

  // ── 6. Time limits ──────────────────────────────────────────────────────────
  console.log('\n--- 6. A call that never answers ---');
  {
    const s = stand({ tools: { browser_count: 'hang' } });
    const sup = make(s, { callTimeoutMs: 800 });
    const t0 = Date.now();
    const err = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then(() => undefined, (e) => e);
    ok('it ends at JARVIS\'s time limit as an unknown outcome', err instanceof ObscuraError && err.kind === 'timeout' && err.outcomeUnknown === true && Date.now() - t0 < 3_000, `${Date.now() - t0} ms: ${err?.message}`);
    ok('…and was not sent again', s.msgs().filter((m) => m.method === 'tools/call').length === 1);
    await sup.stop();
  }

  // ── 7. One call at a time ───────────────────────────────────────────────────
  console.log('\n--- 7. One call at a time ---');
  {
    const s = stand({ tools: { browser_count: 'slow:400' } });
    const sup = make(s);
    await sup.tools();
    const order: string[] = [];
    const t0 = Date.now();
    await Promise.all([
      sup.exclusive(async (c) => { await c.call('browser_count', { selector: 'a' }); order.push('first'); }),
      sup.exclusive(async (c) => { await c.call('browser_count', { selector: 'b' }); order.push('second'); }),
    ]);
    ok('two calls at once run one after the other', order.join(',') === 'first,second' && Date.now() - t0 >= 780, `${order.join(',')} in ${Date.now() - t0} ms`);
    await sup.stop();
  }

  // ── 8. The supervisor's own allow-list ──────────────────────────────────────
  console.log('\n--- 8. Calls that bypass the adapter (review issue 7) ---');
  {
    const s = stand();
    const sup = make(s);
    await sup.tools();
    const pid = sup.pid();
    const names = ['browser_evaluate', 'browser_wait_for_function', 'browser_get_cookies', 'browser_set_cookie', 'browser_clear_cookies',
      'browser_storage_state', 'browser_set_storage_state', 'web_search',
      'browser_click', 'browser_fill', 'browser_type', 'browser_press_key', 'browser_select_option', 'browser_fill_form',
      'browser_network_requests', 'browser_console_messages', 'browser_pdf',
      'browser_teleport', 'obscura_count', '', 'constructor', '__proto__'];
    const refusedAll: string[] = [];
    for (const name of names) {
      const err = await sup.exclusive((c) => c.call(name, { expression: '1' })).then(() => undefined, (e) => e);
      if (err instanceof ObscuraError && err.kind === 'refused' && err.outcomeUnknown === false) refusedAll.push(name);
      else ok(`"${name}" called directly: refused`, false, String(err?.message ?? 'it was sent'));
    }
    ok(`all ${names.length} disabled, deferred and unknown names called directly: refused`, refusedAll.length === names.length, `${refusedAll.length}/${names.length}`);
    ok('…none reached Obscura', !s.msgs().some((m) => m.method === 'tools/call'), s.msgs().filter((m) => m.method === 'tools/call').map((m) => m.params.name).join(', '));
    ok('…and Obscura is still running (a refusal is not a crash)', sup.running() && sup.pid() === pid);
    const allowed = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' }));
    ok('an allowed tool called directly still works', !allowed.isError, JSON.stringify(allowed).slice(0, 80));
    await sup.stop();
  }

  // ── 9. Review issues 3–6 ────────────────────────────────────────────────────
  console.log('\n--- 9. Failed starts, timeouts, unclear errors (review issues 3-6) ---');
  {
    // 3. A start that fails counts toward the limit.
    const s = stand({ exitAtStart: true });
    const sup = make(s, { crashLimit: 3, crashWindowMs: 60_000, startTimeoutMs: 3_000 });
    const errs: unknown[] = [];
    for (let i = 0; i < 3; i++) errs.push(await sup.tools().then(() => undefined, (e) => e));
    ok('3. a start that fails: an honest start error each time', errs.every((e) => e instanceof ObscuraError && e.kind === 'start'), errs.map((e) => (e as Error)?.message).join(' | ').slice(0, 200));
    const started = s.starts().length;
    const t0 = Date.now();
    const off = await sup.tools().then(() => undefined, (e) => e);
    ok('3. three failed starts in the window: Obscura stays off at once, and is not started again', off instanceof ObscuraError && off.kind === 'off' && s.starts().length === started && Date.now() - t0 < 500, `${(off as Error)?.message} (${s.starts().length - started} new starts, ${Date.now() - t0} ms)`);
  }
  {
    // 3. Not counted: Obscura not set up (nothing is started).
    const sup = make(stand(), { command: () => { throw new Error('Obscura is not set up: set JARVIS_OBSCURA_PATH in .env.'); }, crashLimit: 1, crashWindowMs: 60_000 });
    const e1 = await sup.tools().then(() => undefined, (e) => e);
    const e2 = await sup.tools().then(() => undefined, (e) => e);
    ok('3. Obscura not set up: a config error each time, never "off"', e1 instanceof ObscuraError && e1.kind === 'config' && e2 instanceof ObscuraError && e2.kind === 'config', `${(e1 as Error)?.message} | ${(e2 as Error)?.message}`);
  }
  {
    // 3. Not counted: JARVIS stopping Obscura while it starts.
    const s = stand({ initDelayMs: 1_500 });
    const sup = make(s, { crashLimit: 1, crashWindowMs: 60_000 });
    const pending = sup.tools().then(() => undefined, (e) => e);
    await sleep(300);
    await sup.stop();
    await pending;
    s.set({});
    const tools = await sup.tools().then((t) => t, (e) => e);
    ok('3. stopped by JARVIS while starting: not counted, the next start works', Array.isArray(tools) && tools.length === 38, Array.isArray(tools) ? `${tools.length} tools` : String((tools as Error)?.message));
    await sup.stop();
  }
  {
    // 4. JARVIS exits while Obscura is still starting: the exit backstop knows it.
    const s = stand({ noInit: true, ignoreEof: true });
    const script = path.join(work, 'exit-while-starting.mts');
    const mod = path.join(repo, 'control', 'obscura', 'obscuraSupervisor.ts');
    fs.writeFileSync(script, `
      const { ObscuraSupervisor } = await import(${JSON.stringify(pathToFileURL(mod).href)});
      const sup = new ObscuraSupervisor({ command: () => (${JSON.stringify(s.command())}), startTimeoutMs: 20000 });
      void sup.tools().catch(() => undefined);
      await new Promise((r) => setTimeout(r, 1500));
      process.exit(0);
    `);
    const tsx = createRequire(import.meta.url).resolve('tsx/cli');
    const out = await new Promise<string>((resolve) => {
      const child = spawn(process.execPath, [tsx, script], { cwd: repo, stdio: ['ignore', 'pipe', 'pipe'] });
      let text = '';
      child.stdout.on('data', (d) => { text += d; });
      child.stderr.on('data', (d) => { text += d; });
      child.on('exit', () => resolve(text));
    });
    const pid = s.starts()[0]?.pid as number | undefined;
    ok('4. JARVIS exits during the start-up handshake (Obscura ignoring EOF): the exit backstop ends it', !!pid && await gone(pid, 8_000), `${pid} ${out.trim().slice(0, 160)}`);
    if (pid && alive(pid)) { try { process.kill(pid, 'SIGKILL'); } catch { /* gone */ } }
  }
  {
    // 5. After a timeout, the stuck Obscura is stopped and the next call starts afresh.
    const s = stand({ tools: { browser_count: 'hang' } });
    const sup = make(s, { callTimeoutMs: 600, crashLimit: 5, crashWindowMs: 60_000 });
    await sup.tools();
    const first = sup.pid();
    const err = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then(() => undefined, (e) => e);
    ok('5. a call that never answers: still an unknown outcome', err instanceof ObscuraError && err.kind === 'timeout' && err.outcomeUnknown === true, (err as Error)?.message);
    ok('5. …and the stuck Obscura is stopped', await gone(first) && !sup.running(), `${first} running=${sup.running()}`);
    s.set({});
    const r = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' }));
    ok('5. the next call starts a fresh Obscura and works', !r.isError && sup.pid() !== first && s.starts().length === 2, `${JSON.stringify(r).slice(0, 80)} pid ${sup.pid()} starts ${s.starts().length}`);
    ok('5. the call that timed out was not sent again', s.msgs().filter((m) => m.method === 'tools/call').length === 2, String(s.msgs().filter((m) => m.method === 'tools/call').length));
    await sup.stop();
  }
  {
    // 5. A page that keeps hanging Obscura cannot loop for ever.
    const s = stand({ tools: { browser_count: 'hang' } });
    const sup = make(s, { callTimeoutMs: 400, crashLimit: 2, crashWindowMs: 60_000 });
    for (let i = 0; i < 2; i++) await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).catch(() => undefined);
    const off = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then(() => undefined, (e) => e);
    ok('5. two timeouts in the window (limit 2): Obscura stays off', off instanceof ObscuraError && off.kind === 'off', (off as Error)?.message);
    await sup.stop();
  }
  {
    // 6. Obscura's own error answer is a failed call; an answer JARVIS cannot read is an unknown outcome.
    const s = stand();
    const sup = make(s);
    await sup.tools();
    const pid = sup.pid();
    s.set({ tools: { browser_count: 'rpcerror:-32602' } });
    const r = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then((x) => x, (e) => e);
    const text = JSON.stringify(r);
    ok('6. Obscura\'s own error answer (bad arguments): a failed call, its words', !(r instanceof Error) && (r as any).isError === true && /rpc error -32602/.test(text), text.slice(0, 160));
    s.set({ tools: { browser_count: 'badresult' } });
    const e = await sup.exclusive((c) => c.call('browser_count', { selector: 'a' })).then((x) => x, (er) => er);
    ok('6. an answer JARVIS cannot read: an unknown outcome, not "failed"', e instanceof ObscuraError && e.outcomeUnknown === true && String(e.message).includes(OUTCOME_UNKNOWN_MARK) && /not tried again/i.test(String(e.message)), e instanceof Error ? e.message : JSON.stringify(e).slice(0, 160));
    ok('6. …not sent again', s.msgs().filter((m) => m.method === 'tools/call').length === 2, String(s.msgs().filter((m) => m.method === 'tools/call').length));
    ok('6. …and Obscura is still running (not a crash)', sup.running() && sup.pid() === pid);
    await sup.stop();
  }

  // ── 10. How long a start took ───────────────────────────────────────────────
  console.log('\n--- 10. Start timing in the log ---');
  {
    /** Runs fn with console.log / console.warn captured; returns the [Obscura] lines. */
    const capture = async (fn: () => Promise<unknown>): Promise<string[]> => {
      const lines: string[] = [];
      const { log, warn } = console;
      console.log = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); };
      console.warn = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); };
      try { await fn(); } finally { console.log = log; console.warn = warn; }
      return lines.filter((l) => l.startsWith('[Obscura]'));
    };
    const secretValue = 'sk-test-PHASE10-should-never-appear';
    process.env['GEMINI_API_KEY'] = secretValue;
    const leaks = (lines: string[], cmd: { command: string; args: string[] }) =>
      lines.some((l) => l.includes(secretValue) || /GEMINI_API_KEY|JARVIS_OBSCURA_PATH/.test(l) || l.includes(cmd.command) || cmd.args.some((a) => a.length > 3 && l.includes(a)));

    // A normal start.
    {
      const s = stand();
      const sup = make(s);
      const lines = await capture(() => sup.tools());
      const t = (sup as any).lastStart;
      const started = lines.find((l) => l.startsWith('[Obscura] Started'));
      ok('10. normal start: the times are recorded in order', !!t && t.outcome === 'started' && t.requestedAt <= t.spawnedAt && t.spawnedAt <= t.handshakeAt && t.handshakeAt <= t.readyAt, JSON.stringify(t));
      ok('10. …total = ready - requested', !!t && t.totalMs === t.readyAt - t.requestedAt, JSON.stringify(t));
      ok('10. …one line with the breakdown, no "slow start"', !!started && /in \d+ ms: spawn \d+ ms, handshake \d+ ms, tool list \d+ ms\.$/.test(started) && !/slow start/.test(started), started);
      ok('10. …and nothing private in the log (no key, no variable names, no command)', !leaks(lines, s.command()), lines.join(' | '));
      await sup.stop();
    }
    // A slow start: labelled, not refused.
    {
      const s = stand({ initDelayMs: 1_200 });
      const sup = make(s, { slowStartMs: 1_000 });
      const lines = await capture(() => sup.tools());
      const t = (sup as any).lastStart;
      const started = lines.find((l) => l.startsWith('[Obscura] Started'));
      ok('10. slow start: it starts, and the line says "slow start"', !!started && /\(slow start\)\.$/.test(started), started);
      ok('10. …the wait is in the handshake', !!t && t.handshakeAt - t.spawnedAt >= 1_150, JSON.stringify(t));
      await sup.stop();
    }
    // A start that times out.
    {
      const s = stand({ noInit: true });
      const sup = make(s, { startTimeoutMs: 800 });
      const lines = await capture(() => sup.tools().catch(() => undefined));
      const t = (sup as any).lastStart;
      const failedLine = lines.find((l) => l.startsWith('[Obscura] Start failed'));
      ok('10. start timeout: one warning naming the handshake, the time and the stop', !!failedLine && /^\[Obscura\] Start failed after \d+ ms at the handshake \(pid \d+, spawned after \d+ ms\): .*did not start within 0\.8 s.* Stopping took \d+ ms\.$/.test(failedLine), failedLine);
      ok('10. …recorded as a timeout at the handshake, about 0.8 s', !!t && t.outcome === 'timeout' && t.stage === 'handshake' && t.totalMs >= 750 && t.totalMs < 3_000 && typeof t.stopMs === 'number', JSON.stringify(t));
      ok('10. …nothing private in the log', !leaks(lines, s.command()), lines.join(' | '));
    }
    // A crash at start.
    {
      const s = stand({ exitAtStart: true });
      const sup = make(s, { crashLimit: 10 });
      const lines = await capture(() => sup.tools().catch(() => undefined));
      const t = (sup as any).lastStart;
      const failedLine = lines.find((l) => l.startsWith('[Obscura] Start failed'));
      ok('10. crash at start: a warning at the handshake, and the reason', !!failedLine && /at the handshake/.test(failedLine) && /could not start/i.test(failedLine), failedLine);
      ok('10. …recorded as failed (not a timeout)', !!t && t.outcome === 'failed' && t.stage === 'handshake', JSON.stringify(t));
    }
    // A program that cannot be started at all: the spawn stage, and only its file name.
    {
      const privateDir = path.join(work, 'My Private Folder', 'no-such-dir');
      const missing = { command: path.join(privateDir, 'obscura.exe'), args: ['mcp'] };
      const sup = make(stand(), { command: () => missing, crashLimit: 10 });
      let thrown = '';
      const lines = await capture(() => sup.tools().catch((e) => { thrown = String((e as Error)?.message ?? e); }));
      const t = (sup as any).lastStart;
      const failedLine = lines.find((l) => l.startsWith('[Obscura] Start failed')) ?? '';
      // On Windows, cross-spawn runs a program it cannot find through cmd.exe
      // (cross-spawn lib/parse.js), so a process starts and the start fails at the handshake.
      const windows = process.platform === 'win32';
      ok(`10. a program that cannot be started: failed at the ${windows ? 'spawn or the handshake (cmd.exe on Windows)' : 'spawn, no process id'}`,
        !!t && t.outcome === 'failed' && (windows ? (t.stage === 'spawn' || t.stage === 'handshake') : (t.stage === 'spawn' && t.spawnedAt === undefined && /at the spawn/.test(failedLine))), `${JSON.stringify(t)} | ${failedLine}`);
      const texts = [...lines, String(t?.reason ?? ''), thrown];
      ok('10. …no [Obscura] line (its error output included), record or error names the folder', texts.every((x) => !x.includes(privateDir) && !x.includes('My Private Folder') && !x.includes(work)), texts.join(' | '));
      ok('10. …and where a file is named, it is only obscura.exe', windows || [failedLine, String(t?.reason ?? ''), thrown].every((x) => x.includes('obscura.exe')), [failedLine, String(t?.reason ?? ''), thrown].join(' | '));
    }
    // Obscura's own error output during a start (cmd.exe's "is not recognized" on Windows): only the file name.
    {
      const privatePath = path.join(work, 'Private Folder', 'obscura.exe');
      const s = stand({ stderr: `'${privatePath}' is not recognized as an internal or external command` });
      const sup = make(s, { crashLimit: 10 });
      const lines = await capture(async () => { await sup.tools().catch(() => undefined); await sleep(200); await sup.stop(); });
      const echoed = lines.filter((l) => /is not recognized/.test(l));
      ok('10. Obscura\'s error output during a start: logged, with only the file name', echoed.length > 0 && echoed.every((l) => l.includes('obscura.exe') && !l.includes('Private Folder') && !l.includes(work)), lines.join(' | '));
    }
    // Obscura not found where .env says (a config error): only the file name.
    {
      const privateDir = path.join(work, 'Secret Dir');
      const saved = process.env['JARVIS_OBSCURA_PATH'];
      process.env['JARVIS_OBSCURA_PATH'] = path.join(privateDir, 'obscura.exe');
      const sup = new ObscuraSupervisor({ crashLimit: 10 });
      sups.push(sup);
      const err = await sup.tools().then(() => undefined, (e) => e as Error);
      if (saved === undefined) delete process.env['JARVIS_OBSCURA_PATH']; else process.env['JARVIS_OBSCURA_PATH'] = saved;
      ok('10. Obscura not found where .env says: the error names obscura.exe, not the folder', !!err && /obscura\.exe/.test(err.message) && !err.message.includes(privateDir) && !err.message.includes('Secret Dir') && !err.message.includes(work), err?.message);
    }
    // The clean-up itself, on Windows-style paths.
    {
      const { withoutPrivatePaths } = await import('../control/obscura/obscuraSupervisor.js') as any;
      const cases: Array<[string, string[], string, RegExp]> = [
        ['spawn W:\\obsecura browser\\obscura.exe ENOENT', ['W:\\obsecura browser\\obscura.exe'], 'spawn obscura.exe ENOENT', /obsecura browser/],
        ['Obscura was not found at C:\\Users\\Jane Doe\\Tools\\obscura.exe (JARVIS_OBSCURA_PATH).', [], 'Obscura was not found at obscura.exe (JARVIS_OBSCURA_PATH).', /Jane Doe|Users/],
        ['spawn /home/jane/My Apps/obscura ENOENT', [], 'spawn obscura ENOENT', /jane|My Apps/],
        ['Obscura did not start within 30 s, so JARVIS stopped it.', [], 'Obscura did not start within 30 s, so JARVIS stopped it.', /^$/],
        ['bad input and/or output', [], 'bad input and/or output', /^$/],
        ['spawn /home/jane/Apps (x86)/obscura ENOENT', ['/home/jane/Apps (x86)/obscura'], 'spawn obscura ENOENT', /jane|Apps|x86/],
      ];
      for (const [input, known, want, never] of cases) {
        const got = typeof withoutPrivatePaths === 'function' ? withoutPrivatePaths(input, known) : '(missing)';
        ok(`10. clean-up: "${input}"`, got === want && !(never.source !== '^$' && never.test(got)), got);
      }
    }
    // Stopped by JARVIS while starting: not a failure.
    {
      const s = stand({ initDelayMs: 1_500 });
      const sup = make(s);
      const lines = await capture(async () => {
        const pending = sup.tools().catch(() => undefined);
        await sleep(300);
        await sup.stop();
        await pending;
      });
      const t = (sup as any).lastStart;
      ok('10. stopped by JARVIS during the start: recorded as stopped, no failure warning', !!t && t.outcome === 'stopped' && !lines.some((l) => l.startsWith('[Obscura] Start failed')), `${JSON.stringify(t)} | ${lines.join(' | ')}`);
    }
    delete process.env['GEMINI_API_KEY'];
    const { OBSCURA_LIMITS } = await import('../control/obscura/obscuraConfig.js');
    ok('10. the stop limit and its window are unchanged (3 in 5 minutes), and the start limit (30 s)', OBSCURA_LIMITS.crashLimit === 3 && OBSCURA_LIMITS.crashWindowMs === 300_000 && OBSCURA_LIMITS.startTimeoutMs === 30_000, JSON.stringify(OBSCURA_LIMITS));
  }

  // ── stderr ──────────────────────────────────────────────────────────────────
  {
    const lines: string[] = [];
    const warn = console.warn;
    console.warn = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); };
    const s = stand({ stderr: 'hello from obscura' });
    const sup = make(s);
    await sup.tools();
    await sleep(200);
    console.warn = warn;
    ok('Obscura\'s error output is logged with an [Obscura] prefix', lines.some((l) => /^\[Obscura\].*hello from obscura/.test(l)), lines.join(' | ').slice(0, 160));
    await sup.stop();
  }
} catch (err) {
  ok('the test ran to the end', false, String((err as Error)?.stack ?? err).slice(0, 500));
} finally {
  for (const sup of sups) await sup.stop().catch(() => undefined);
}

console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
