/** What the PC looks like, project servers and commands: tests/record/recorder.ts. */

import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as net from 'net';
import * as path from 'path';
import { answer, here, plain, type Case, type Recording } from './recorder.js';

const COMMANDS: Array<Record<string, unknown>> = [
  { command: 'git status --short' }, { command: 'git log -1 --format=%s' }, { command: 'git show nothing' }, { command: '  git branch  ' }, { command: 'git diff' }, { command: 'git log -1 --format="%s and %an"' }, { command: 'git status', workingDir: 'src' }, { command: 'git status --short', workingDir: '<work>/src' },
  { command: 'git status', workingDir: '..' }, { command: 'git status', workingDir: 'C:\\Windows' }, { command: 'git status', workingDir: 'D:\\code' }, { command: '' }, { command: '  ' }, {},
  { command: 'git push' }, { command: 'git status; ls' }, { command: 'del a.txt' }, { command: 'npm install' }, { command: 'npm run deploy' }, { command: 'dir' }, { command: 'echo %PATH%' }, { command: 'git status\nls' },
];
const SCRIPTS = { test: 'node -e "console.log(\'tests ok\')"', 'test:bad': 'node -e "console.error(\'no luck\');process.exit(3)"', build: 'node -e "console.log(1);console.log(\'\');console.log(2)"', deploy: 'echo no', dev: 'node server.js', start: 'npm run boot', boot: 'tsx jarvis.ts', key: 'echo api_key=abcdefghijklmnop1234567890' };
const DEV: Array<Record<string, unknown>> = [
  { action: 'scripts', project: 'web' }, { action: 'scripts', project: 'bare' }, { action: 'scripts', project: '../..' }, { action: 'scripts', project: 'a;b' }, { action: 'scripts', project: 'none' }, { action: 'SCRIPTS', project: 'web' },
  { action: 'run', project: 'web', script: 'test' }, { action: 'run', project: 'web', script: 'test:bad' }, { action: 'run', project: 'web', script: ' build ' }, { action: 'run', project: 'web', script: 'deploy' }, { action: 'run', project: 'web', script: 'none' }, { action: 'run', project: 'web' }, { action: 'run', project: 'web', script: 'a b' }, { action: 'run', project: 'web', script: 'dev' },
  { action: 'start_server', project: 'web', script: 'start' }, { action: 'start_server', project: 'web', script: 'test' }, { action: 'start_server', project: 'bare' }, { action: 'stop_server', pid: 1 }, { action: 'stop_server', project: 'web' }, { action: 'servers' }, { action: 'fly' }, {},
];
const page = (head: string, body = '') => `HTTP/1.1 ${head}\r\nConnection: close\r\n\r\n${body}`;
const PAGES = [
  page('200 OK\r\nServer: Vite', '<html><head><title>  My\n App </title></head>'), page('200 OK', '<TITLE lang="en">Shop</TITLE><title>Second</title>'), page('404 Not Found', 'no'), page('302 Found\r\nLocation: https://example.com/elsewhere'), page('500 Internal Server Error\r\nServer: ' + 's'.repeat(80), `<title>${'t'.repeat(100)}</title>`),
  page('200 OK\r\nTransfer-Encoding: chunked', '7\r\n<title>\r\n8\r\nIn parts\r\n8\r\n</title>\r\n0\r\n\r\n'), page('200 OK', '<title> </title>'), page('200 OK', '<title>api_key=abcdefghijklmnop1234567890</title>'), page('204 No Content'), 'SSH-2.0-OpenSSH_9.6\r\n', '',
];
const PORTS = ['3000,5173', '3000; 3000 8080', '0, 70000, x, 4000', '', '   ', '3.5', '1e3', '0x10', '-5', '3000,,3001'];
const LINES = [
  ['> web@1.0.0 dev', 'ready on http://localhost:3000'], ['npm error code 1', 'Error: lost the connection to the database', '    at Object.<anonymous> (server.js:1:1)', 'npm error path C:\\web', 'pnpm ERR! failed'], ['a warning', 'failed first', 'EADDRINUSE 3000', ''], [], ['error '.repeat(40)], ['Error: api_key=abcdefghijklmnop1234567890'],
];

/** What `core/diagnosis.ts` sees: a server, a tab, a port. */
const server = (more: Record<string, unknown>) => ({ port: 3000, project: '<work>/projects/web', name: 'web', script: 'dev', pid: 42, state: 'answers', status: 200, ...more });
const tab = (more: Record<string, unknown>) => ({ id: 'T1', title: 'Shop', url: 'http://localhost:3000/', port: 3000, ...more });
const seen = (servers: unknown[] = [], tabs: unknown[] = [], ports: unknown[] = []) => ({ servers, tabs, ports, browser: tabs.length > 0 });
const at = '2026-12-28T11:00:00.000Z';
const SEEN = [
  seen(), seen([], [], [{ port: 5173, open: true, status: 200 }, { port: 8000, open: false }, { port: 8080, open: true }]), seen([], [], [{ port: 5173, open: true, status: 503 }]),
  seen([server({})]), seen([server({})], [tab({})]), seen([server({})], [tab({ error: 'ERR_CONNECTION_REFUSED' }), tab({ id: 'T2', status: 500 })]), seen([server({})], [tab({ status: 502, title: '' })]),
  seen([server({ state: 'stopped', status: undefined, exit: { code: 1, signal: null, at, by: 'itself' }, line: 'Error: x' })], [tab({ error: 'ERR_CONNECTION_REFUSED' }), tab({ id: 'T2', port: 3000 })]),
  seen([server({ state: 'stopped', status: undefined, exit: { code: 1, signal: null, at, by: 'jarvis' } })]), seen([server({ state: 'stopped', status: undefined })]), seen([server({ state: 'stopped', status: undefined, exit: { code: null, signal: null, at, by: 'itself' } })]),
  seen([server({ state: 'not_answering', status: undefined, line: 'waiting' })], [tab({ error: 'ERR_EMPTY_RESPONSE' })]), seen([server({ state: 'taken' })]), seen([server({ state: 'taken', status: undefined, exit: { code: 1, signal: null, at, by: 'itself' } })]), seen([server({ state: 'taken', status: 500 })]),
  seen([server({ state: 'http_error', status: 500, line: 'TypeError: x' })]), seen([], [tab({ error: 'ERR_CONNECTION_REFUSED' })]), seen([], [tab({ port: undefined, url: 'https://nowhere.example/', title: '', error: 'ERR_NAME_NOT_RESOLVED' })]), seen([], [tab({ port: undefined, url: 'https://example.com/', error: 'NET::ERR_SOMETHING_NEW' })]),
  seen([], [tab({ port: 8080, status: 502 })]), seen([server({}), server({ port: 3001, name: 'api', state: 'stopped', status: undefined, exit: { code: 0, signal: null, at, by: 'itself' } })], [], [{ port: 8000, open: true, status: 401 }]),
];

const WINDOWS = [{ hwnd: '1311204', pid: 7, process: 'notepad', title: 'list.txt  -\nNotepad' }, { hwnd: '66', pid: 8, process: 'chrome', title: 'x'.repeat(170) }, { hwnd: 'x', pid: 9, process: 'gone', title: 'no handle' }, { hwnd: '67', pid: 0, process: '', title: 'no process' }];
const LISTENING = [{ address: '::', port: 3000, pid: 8, process: 'chrome' }, { address: '0.0.0.0', port: 3000, pid: 8, process: 'chrome' }, { address: '127.0.0.1', port: 80, pid: 4, process: 'System' }, { address: '127.0.0.1', port: 3000, pid: 9, process: 'node' }];
/** What PowerShell reads of each part: raw, before JARVIS shapes it. */
const PARTS: Array<[string, Record<string, unknown>, string?]> = [
  ['gpu', { items: [{ name: 'AMD  Radeon HD 5000', driver: '8.97', memoryBytes: 1073741824, width: 1920, height: 1080, refreshHz: 60, status: 'OK' }, { name: 'Basic', driver: '', memoryBytes: 0, width: 0, height: 0, refreshHz: 0, status: 'Error' }, { name: '', driver: '1' }] }],
  ['displays', { items: [{ name: '\\\\.\\DISPLAY1', primary: true, x: 0, y: 0, width: 1920, height: 1080 }, { name: '\\\\.\\DISPLAY2', primary: false, x: -1280, y: 40, width: 1280, height: 720 }, { name: 'off', width: 0, height: 0 }] }],
  ['audio', { devices: [{ name: 'High Definition Audio Device', maker: 'Microsoft', status: 'OK' }], endpoints: [{ name: 'Microphone (HD Audio)', status: 'OK' }, { name: 'Speakers (HD Audio)', status: 'OK' }, { name: 'Digital Audio (S/PDIF)', status: 'Error' }, { name: 'Line In', status: 'OK' }, { name: 'Something', status: 'OK' }, { name: 'Headset Microphone', status: 'OK' }] }],
  ['cameras', { items: [{ name: 'FaceTime HD', kind: 'Camera', status: 'OK' }, { name: 'Scanner', kind: 'Image', status: 'Error' }] }], ['cameras', { items: [] }],
  ['apps', { items: Array.from({ length: 95 }, (_, i) => ({ name: `App ${i}`, version: `1.${i}`, publisher: i % 2 ? 'One' : 'Two' })), total: 95 }], ['apps', { items: [{ name: 'Docker Desktop', version: '4', publisher: 'Docker Inc.' }, { name: 'Git', version: '2', publisher: 'The Git Development Community' }], total: 2 }, ' DOCKER '],
  ['services', { items: [{ name: 'Spooler', display: 'Print Spooler', status: 'Running', start: 'Automatic' }, { name: 'WSearch', display: 'Windows Search', status: 'Stopped', start: 'Disabled' }] }, 'print'],
  ['ports', { items: LISTENING }], ['ports', { items: LISTENING }, 'node'], ['windows', { items: WINDOWS }], ['windows', { items: WINDOWS }, 'notepad'],
];

export const looking = (work: string): Recording => ({
  name: 'looking',
  about: 'What the PC has and shows, project scripts, commands, and why an application does not work',
  // Its commands go through cmd.exe there, and Git writes other line ends.
  notHere: () => (process.platform === 'win32' ? 'the commands of this recording ran under a Unix shell' : undefined),
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { systemStateObserver } = await import('../../perception/systemStateObserver.js') as any;
    const { devPorts, httpInfo } = await import('../../perception/devProbe.js') as any;
    const probe = await import('../../perception/windowsProbe.js') as any;
    const { narrow } = await import('../../core/tools/windowsTools.js') as any;
    const { diagnoseApp, tellingLine } = await import('../../core/diagnosis.js') as any;
    const { lastLines } = await import('../../tools/devTools.js') as any;
    const { audioRole } = probe;
    const cases: Case[] = [];
    const tidy = (value: unknown): unknown => {
      let v = value;
      if (typeof v === 'string') { try { v = JSON.parse(v); } catch { /* plain text */ } }
      return JSON.parse(JSON.stringify(plain(v, work) ?? null).replace(/"seconds":[\d.]+/g, '"seconds":0').replace(/the script ran for [\d.]+ s/g, 'the script ran for 0 s').replace(/\\r/g, '')
        // npm's own lines differ from version to version.
        .replace(/"output":"(?:> .*?\\n)+/g, '"output":"'));
    };
    const run = (tool: string, args: Record<string, unknown>) => answer(() => toolRegistryV2.get(tool).execute(here(args, work)));

    const git = (...args: string[]) => execFileSync('git', args, { cwd: work, env: { ...process.env, GIT_CONFIG_GLOBAL: path.join(work, 'none'), GIT_CONFIG_NOSYSTEM: '1', GIT_AUTHOR_DATE: '2026-12-01T00:00:00Z', GIT_COMMITTER_DATE: '2026-12-01T00:00:00Z' }, stdio: ['ignore', 'pipe', 'ignore'] });
    const old = fs.existsSync(path.join(work, '.git'));
    fs.mkdirSync(path.join(work, 'src'), { recursive: true });
    if (!old) {
      git('init', '-q', '-b', 'main');
      fs.writeFileSync(path.join(work, '.git', 'info', 'exclude'), '*\n!src/\n!src/said.txt\n');
      fs.writeFileSync(path.join(work, 'src', 'said.txt'), 'one\n');
      git('add', 'src/said.txt'); git('-c', 'user.name=Owner', '-c', 'user.email=o@example.com', 'commit', '-qm', 'the first');
      fs.writeFileSync(path.join(work, 'src', 'said.txt'), 'two\n');
      for (const args of COMMANDS) cases.push({ in: { tool: 'run_command', args }, out: tidy(await run('run_command', args)) });
      fs.rmSync(path.join(work, '.git'), { recursive: true, force: true });
      fs.rmSync(path.join(work, 'src', 'said.txt'));
    }

    for (const [name, text] of [['web', JSON.stringify({ name: 'web', scripts: SCRIPTS })], ['bare', '{}'], ['none', '']]) {
      fs.rmSync(path.join(work, 'projects', name!), { recursive: true, force: true });
      fs.mkdirSync(path.join(work, 'projects', name!), { recursive: true });
      if (text) fs.writeFileSync(path.join(work, 'projects', name!, 'package.json'), text);
    }
    cases.push({ in: 'the scripts of web', out: SCRIPTS });
    for (const args of DEV) cases.push({ in: { tool: 'dev', args }, out: tidy(await run('dev', args)) });
    for (const obs of SEEN) cases.push({ in: { seen: obs }, out: tidy(diagnoseApp(here(obs, work))) });
    fs.rmSync(path.join(work, 'projects', 'web'), { recursive: true, force: true });
    cases.push({ in: { seen: SEEN[0], no_projects: true }, out: tidy(diagnoseApp(here(SEEN[0]!, work))) });

    for (const text of PORTS) cases.push({ in: { ports: text }, out: devPorts({ JARVIS_DEV_PORTS: text }) });
    for (const bytes of PAGES) {
      const s = net.createServer((c) => { c.on('error', () => {}); c.once('data', () => c.end(bytes)); });
      await new Promise<void>((r) => s.listen(0, '127.0.0.1', () => r()));
      cases.push({ in: { page: bytes }, out: (await httpInfo((s.address() as net.AddressInfo).port)) ?? null });
      s.close();
    }
    for (const lines of LINES) cases.push({ in: { lines }, out: { last: lastLines(lines), telling: tellingLine(lines) ?? null } });

    // As windows_overview puts it together, with these readings in the place of PowerShell's.
    const parse = (part: string, raw: unknown) => probe[`parse${part[0]!.toUpperCase()}${part.slice(1)}`](raw);
    for (const [section, raw, words = ''] of PARTS) {
      const filter = words.trim().toLowerCase();
      const read = parse(section, raw);
      const shaped = section === 'windows' ? { note: "Window titles are the programs' own text.", ...narrow('windows', probe.joinWindowsAndPorts(read, parse('ports', { items: LISTENING })), filter) }
        : section === 'apps' ? { installed: read.total, ...narrow('apps', read.items, filter) } : section === 'audio' ? read : narrow(section, read, filter);
      cases.push({ in: { section, raw, ...(section === 'windows' ? { ports: LISTENING } : {}), ...(words ? { filter: words } : {}) }, out: { success: true, section, ...shaped } });
    }
    for (const name of ['Stereo Mix', 'HDMI Output', 'Microphone Array', 'Earphones', 'Input 2', 'Mic', 'Amicable Sound', 'NVIDIA Display Audio']) cases.push({ in: { sound: name }, out: audioRole(name) });
    cases.push({ in: { section: 'fly' }, out: tidy(await run('windows_overview', { section: 'fly' })) });

    const state = systemStateObserver.state;
    const open = [{ name: 'notepad', pid: 7, windowTitle: 'list.txt - Notepad', hwnd: '0x1401E4' }, { name: 'chrome', pid: 8, windowTitle: 'GitHub', hwnd: '0x42' }];
    systemStateObserver.state = { ...state, openApps: open, activeWindow: { title: 'GitHub', processName: 'chrome', pid: 8, hwnd: '0x42' }, windowsUnavailable: undefined, windowsReadAt: Date.now() };
    for (const [tool, args] of [['get_open_apps', {}], ['get_active_window', {}], ['is_app_open', { appName: 'Notepad' }], ['is_app_open', { appName: 'github' }], ['is_app_open', { appName: 'word' }], ['is_app_open', { appName: ' ' }], ['is_app_open', {}]] as Array<[string, Record<string, unknown>]>) cases.push({ in: { tool, args, open }, out: tidy(await run(tool, args)) });
    systemStateObserver.state = { ...state, windowsUnavailable: 'nobody answered' };
    for (const tool of ['get_open_apps', 'get_active_window', 'is_app_open']) cases.push({ in: { tool, args: { appName: 'x' }, open: null }, out: tidy(await run(tool, { appName: 'x' })) });
    systemStateObserver.state = state;
    return cases;
  },
});
