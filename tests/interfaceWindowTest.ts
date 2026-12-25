/**
 * tests/interfaceWindowTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS opens its window when it starts (system/interfaceWindow.ts).
 *
 *   1. it starts the program from JARVIS's own folder, once, without a shell
 *   2. the program gets no key and no token, and learns the port and data folder
 *   3. not on other systems, not when turned off, not when the program is missing
 *   4. a window that cannot start never stops or delays JARVIS
 *   5. the Control Center opens it after it listens, with its real port; tests
 *      (port 0) and the test runner open nothing
 */

import { EventEmitter } from 'events';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-interface-window-'));
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_WORKSPACE_ROOT'] = root;

const { INTERFACE_PROGRAMS, interfaceWanted, openInterfaceWindow } = await import('../system/interfaceWindow.js');
const { startControlCenter } = await import('../system/controlCenter.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const repo = path.join(root, 'my jarvis folder');
const [first, second] = INTERFACE_PROGRAMS.map((p) => path.join(repo, p)) as [string, string];
const put = (file: string) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, ''); };
const env = {
  PATH: 'C:\\Windows', APPDATA: 'C:\\Users\\me\\AppData\\Roaming', JARVIS_DATA_ROOT: 'D:\\data',
  GEMINI_API_KEY: 'secret-1', JARVIS_BRIDGE_TOKEN: 'secret-2', JARVIS_CONTROL_CENTER_TOKEN: 'secret-3',
};
const started: Array<{ program: string; args: string[]; options: any; child: EventEmitter & { unref(): void }; unref: number }> = [];
const start = ((program: string, args: string[], options: any) => {
  const child = Object.assign(new EventEmitter(), { unref: () => { entry.unref++; } });
  const entry = { program, args, options, child, unref: 0 };
  started.push(entry);
  return child;
}) as any;
const logs: string[] = [];
const open = (more: Record<string, unknown> = {}) => {
  started.length = 0; logs.length = 0;
  return openInterfaceWindow({ port: 7790, log: (m) => logs.push(m), env, platform: 'win32', repo, start, ...more });
};

console.log('\n--- 3. Nothing to open ---');
ok('the program is missing: said once, nothing started', open() === false && started.length === 0 && logs.length === 1 && /not there/.test(logs[0]!), logs.join());
put(second);

console.log('\n--- 1. Starting it ---');
ok('a program built here is used', open() === true && started[0]?.program === second);
put(first);
ok('the one put there for the owner comes first', open() === true && started.length === 1 && started[0]!.program === first, started[0]?.program);
const s = started[0]!;
ok('no shell, on its own, and JARVIS does not wait for it', s.options.shell === false && s.options.detached === true && s.options.stdio === 'ignore' && s.unref === 1);
ok('it is told that JARVIS started it', s.args.join() === '--with-jarvis');

console.log('\n--- 2. What it gets ---');
ok('no key and no token', !JSON.stringify([s.args, s.options]).includes('secret-'), JSON.stringify(s.options.env));
ok('the port and the data folder', s.options.env.JARVIS_CONTROL_CENTER_PORT === '7790' && s.options.env.JARVIS_DATA_ROOT === 'D:\\data' && s.options.env.APPDATA === env.APPDATA);

console.log('\n--- 3. When it stays closed ---');
for (const off of ['off', 'OFF', ' 0 ', 'false', 'no']) ok(`JARVIS_INTERFACE=${off}`, open({ env: { ...env, JARVIS_INTERFACE: off } }) === false && started.length === 0);
for (const on of [undefined, '', 'on', '1']) ok(`on with ${JSON.stringify(on)}`, interfaceWanted({ JARVIS_INTERFACE: on }));
ok('not on Linux or macOS', open({ platform: 'linux' }) === false && open({ platform: 'darwin' }) === false && started.length === 0);

console.log('\n--- 4. Problems ---');
ok('a start that throws is one line', open({ start: () => { throw new Error('blocked by the virus scanner'); } }) === false && logs.length === 1 && /blocked.*JARVIS is not affected/.test(logs[0]!), logs.join());
open();
started[0]!.child.emit('error', new Error('ENOENT'));
ok('a start that fails later is one line, not a crash', /ENOENT/.test(logs.at(-1)!), logs.join());

console.log('\n--- 5. With the Control Center ---');
const token = 'w'.repeat(32);
const tools = { execute: async () => ({ success: true, output: '' }) };
const ports: number[] = [];
const cc = await startControlCenter({ port: 0, token, tools, log: () => {}, openWindow: (p) => { ports.push(p); } });
ok('opened once, with the real port', ports.length === 1 && ports[0] === cc.port && cc.port > 0, String(ports));
await cc.close();
logs.length = 0;
const plain = await startControlCenter({ port: 0, token, tools, log: (m) => logs.push(m) });
ok('a test\'s Control Center opens no window', !logs.some((l) => l.includes('[Interface]')), logs.join());
await plain.close();
ok('the test runner keeps it closed too', process.env['JARVIS_INTERFACE'] === 'off');

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
