/**
 * tests/mindProgramTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS starts its self-aware layer when it starts (system/mindProgram.ts).
 *
 *   1. from JARVIS's own folder, without a shell, with no key and no token
 *   2. not on other systems, not when turned off, not when it is missing; its
 *      switch and the window's are separate
 *   3. a start that fails never stops JARVIS
 *   4. a test's Control Center starts nothing
 */

import { EventEmitter } from 'events';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-mind-program-'));
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_WORKSPACE_ROOT'] = root;

const { MIND_PROGRAMS, startMind } = await import('../system/mindProgram.js');
const { INTERFACE_PROGRAMS, openInterfaceWindow } = await import('../system/interfaceWindow.js');
const { startControlCenter } = await import('../system/controlCenter.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const repo = path.join(root, 'my jarvis folder');
const put = (file: string) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, ''); };
const env = {
  PATH: 'C:\\Windows', JARVIS_DATA_ROOT: 'D:\\data', GEMINI_API_KEY: 'secret-1', JARVIS_BRIDGE_TOKEN: 'secret-2', JARVIS_CONTROL_CENTER_TOKEN: 'secret-3',
};
const started: Array<{ program: string; args: string[]; options: any; child: EventEmitter }> = [];
const start = ((program: string, args: string[], options: any) => {
  const child = Object.assign(new EventEmitter(), { unref: () => {} });
  started.push({ program, args, options, child });
  return child;
}) as any;
const logs: string[] = [];
const run = (more: Record<string, unknown> = {}, what = startMind) => {
  started.length = 0; logs.length = 0;
  return what({ port: 7790, log: (m) => logs.push(m), env, platform: 'win32', repo, start, ...more });
};

console.log('\n--- 1. Starting it ---');
ok('missing: said once, nothing started', run() === false && started.length === 0 && logs.length === 1 && /jarvis-mind\.exe is not there/.test(logs[0]!), logs.join());
put(path.join(repo, MIND_PROGRAMS[0]));
put(path.join(repo, INTERFACE_PROGRAMS[0]));
ok('its own program is started, once', run() === true && started.length === 1 && started[0]!.program === path.join(repo, 'interface', 'dist', 'jarvis-mind.exe'), started[0]?.program);
const s = started[0]!;
ok('no shell, on its own, no window', s.options.shell === false && s.options.detached === true && s.options.stdio === 'ignore');
ok('its eyes are open', s.args.join() === '--eyes', s.args.join());
ok('no key and no token', !JSON.stringify([s.args, s.options]).includes('secret-'), JSON.stringify(s.options.env));
ok('the port and the data folder', s.options.env.JARVIS_CONTROL_CENTER_PORT === '7790' && s.options.env.JARVIS_DATA_ROOT === 'D:\\data');

console.log('\n--- 2. When it stays off ---');
ok('JARVIS_MIND=off', run({ env: { ...env, JARVIS_MIND: 'off' } }) === false && started.length === 0);
ok('JARVIS_EYES=off: it runs with closed eyes', run({ env: { ...env, JARVIS_EYES: 'off' } }) === true && started[0]!.args.length === 0, started[0]?.args.join());
ok('…and the window still opens', run({ env: { ...env, JARVIS_MIND: 'off' } }, openInterfaceWindow) === true);
ok('without the window it still runs', run({ env: { ...env, JARVIS_INTERFACE: 'off' } }) === true);
ok('not on Linux or macOS', run({ platform: 'linux' }) === false && run({ platform: 'darwin' }) === false && started.length === 0);

console.log('\n--- 3. Problems ---');
ok('a start that throws is one line', run({ start: () => { throw new Error('blocked by the virus scanner'); } }) === false && logs.length === 1 && /blocked.*JARVIS is not affected/.test(logs[0]!), logs.join());
run();
started[0]!.child.emit('error', new Error('ENOENT'));
ok('a start that fails later is one line, not a crash', /ENOENT/.test(logs.at(-1)!), logs.join());

console.log('\n--- 4. Tests ---');
logs.length = 0;
const cc = await startControlCenter({ port: 0, token: 'w'.repeat(32), tools: { execute: async () => ({ success: true }) }, log: (m) => logs.push(m) });
ok('a test\'s Control Center starts nothing', !logs.some((l) => l.includes('[Mind]')), logs.join());
await cc.close();
ok('the test runner keeps it off too', process.env['JARVIS_MIND'] === 'off');

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
