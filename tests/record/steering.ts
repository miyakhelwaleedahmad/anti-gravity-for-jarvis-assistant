/**
 * Windows, apps and programs under JARVIS's hands, on desktops made up here: tests/record/recorder.ts.
 * Nothing real is touched: windows, programs and the owner are stand-ins, and files are only those of the test's own folder.
 */

import * as fs from 'fs';
import * as path from 'path';
import { answer, here, type Case, type Recording } from './recorder.js';

/** Windows as they stand on the desktop: the program, the title, the handle. */
type Shown = [string, string, string];
const NOTEPAD: Shown = ['notepad', 'Untitled - Notepad', '0x1A'];
const TODO: Shown = ['notepad', 'todo.txt - Notepad', '0x1B'];
const PLUS: Shown = ['notepad++', 'new 1 - Notepad++', '0x1C'];
const YOUTUBE: Shown = ['chrome', 'YouTube - Google Chrome', '0x2B'];
const GMAIL: Shown = ['chrome', 'Inbox - Gmail - Google Chrome', '0x2C'];
const EDGE: Shown = ['msedge', 'YouTube Music - Microsoft Edge', '0x2F'];
const CALCULATOR: Shown = ['ApplicationFrameHost', 'Calculator', '0x3D'];
const PHOTO: Shown = ['ApplicationFrameHost', 'calculator.png - Photos', '0x3E'];
const SETTINGS: Shown = ['ApplicationFrameHost', 'Settings', '0x3F'];
const CODE: Shown = ['Code', 'app.ts - jarvis - Visual Studio Code', '0x4E'];
const TERMINAL: Shown = ['WindowsTerminal', 'Administrator: Command Prompt - pnpm run dev', '0x5E'];
const CMD: Shown = ['cmd', 'C:\\Windows\\System32\\cmd.exe', '0x5F'];
const WHATSAPP: Shown = ['WhatsApp', 'WhatsApp', '0x6A'];
const LONG: Shown = ['wordpad', `A very long name of a letter to the whole family, ${'x'.repeat(60)} - WordPad`, '0x7A'];
const NAMELESS: Shown = ['', 'Something', '0x8A'];
const NO_HANDLE: Shown = ['paint', 'Untitled - Paint', ''];
const DESKS: Record<string, Shown[]> = {
  usual: [NOTEPAD, YOUTUBE, GMAIL, CALCULATOR, CODE], many: [TODO, NOTEPAD, PLUS, EDGE, PHOTO, SETTINGS, TERMINAL, WHATSAPP, LONG],
  plus: [PLUS, YOUTUBE], shell: [TERMINAL, CMD, NO_HANDLE], odd: [NAMELESS, NOTEPAD], none: [], notread: [],
};
const NAMES = [
  'notepad', 'Notepad.exe', 'note', 'no', 'calculator', 'calc', 'chrome', 'google chrome', 'edge', 'youtube', 'gmail', 'vscode', 'vs code', 'code', 'visual studio code',
  'cmd', 'command prompt', 'windows terminal', 'terminal', 'settings', 'notification settings', 'whatsapp', 'Something', 'a very long name', 'paint', 'camera', 'nothing', '', 'photos', 'wordpad',
];

/** One call: what is on the desktop, which window is in front (else the first), and whether the owner says no. */
interface Step { desk: string; front?: number; tool: string; args: Record<string, unknown>; no?: boolean; programs?: string }
const app = (desk: string, action: string, target: string, more: Partial<Step> = {}): Step => ({ desk, tool: 'control_app', args: { action, target }, ...more });
const win = (desk: string, action: string, target: string, more: Partial<Step> = {}): Step => ({ desk, tool: 'control_window', args: { action, target, ...(action === 'move' ? { x: 5, y: -6 } : action === 'resize' ? { width: 640 } : {}) }, ...more });
const program = (action: string, target?: string, more: Partial<Step> = {}): Step => ({ desk: 'none', tool: 'control_process', args: { action, ...(target === undefined ? {} : { target }) }, ...more });
const hands = (tool: string, args: Record<string, unknown>): Step => ({ desk: 'none', tool, args, no: true });
const STEPS: Step[] = [
  ...['notepad', 'calculator', 'chrome', 'youtube', 'code', 'nothing', 'gmail', ''].map((t) => app('usual', 'close', t)),
  ...['notepad', 'note', 'calculator', 'cmd', 'terminal', 'whatsapp', 'edge', 'settings', 'a very long name', 'youtube', 'photos'].map((t) => app('many', 'close', t)),
  ...['notepad', 'note', 'calculator', 'cmd'].map((t) => app('many', 'close', t, { no: true })),
  app('plus', 'close', 'notepad'), app('plus', 'close', 'notepad', { no: true }), app('shell', 'close', 'cmd'), app('shell', 'close', 'cmd', { no: true }), app('shell', 'close', 'paint'), app('none', 'close', 'notepad'), app('notread', 'close', 'notepad'),
  ...['notepad', 'chrome', 'youtube', 'nothing', 'vscode'].map((t) => app('usual', 'focus', t)), app('many', 'focus', 'notepad'), app('shell', 'focus', 'paint'), app('notread', 'focus', 'notepad'), app('usual', 'fly', 'notepad'),
  app('usual', 'open', 'C:\\x\\evil.exe'), app('usual', 'open', 'a & b'), app('usual', 'open', 'paint', { no: true }), app('usual', 'restart', 'evil.bat'), app('usual', 'restart', 'chrome'), app('usual', 'restart', 'notepad', { no: true, front: 1 }), app('usual', 'open', 'notifications'), app('usual', 'close', 'action center'),
  ...['notepad', 'chrome', '0x1A', '0x1a', '0x99', 'nothing', 'calculator', 'youtube'].flatMap((t) => ['focus', 'minimize'].map((a) => win('usual', a, t))),
  win('usual', 'maximize', 'notepad'), win('usual', 'move', 'notepad'), win('usual', 'resize', 'notepad'), win('usual', 'fly', 'notepad'), win('many', 'focus', 'notepad'), win('many', 'maximize', 'a very long name'), win('notread', 'focus', 'notepad'), win('notread', 'focus', '0x1A'),
  ...['notepad', 'chrome', 'youtube', '0x1A', '0x001A', '0x2B', '0x4E', '0x99', 'nothing', 'code', ''].map((t) => win('usual', 'close', t)), ...['notepad', '0x5E', 'whatsapp', 'photos'].map((t) => win('many', 'close', t)),
  win('usual', 'close', '0x4E', { no: true }), win('usual', 'close', 'code', { no: true }), win('odd', 'close', '0x8A'), win('odd', 'close', 'Something'), win('notread', 'close', 'notepad'), win('notread', 'close', '0x1A'), win('shell', 'close', 'paint'),
  ...[0, 1, 4].flatMap((front) => [win('usual', 'close_current', '', { front }), win('usual', 'close_current', '', { front, no: true })]), win('odd', 'close_current', ''), win('odd', 'close_current', '', { no: true }), win('none', 'close_current', ''), win('shell', 'close_current', '', { no: true }), win('many', 'close_current', '', { front: 8 }),
  program('list'), program('fly'), ...['note', 'NOTEPAD.exe', '101', 'nothing', ''].map((t) => program('find', t)), ...['notepad', '102', 'nothing', 'chrome', 'lsass', 'svchost', 'code', 'Antigravity', 'msmpeng'].map((t) => program('kill', t)),
  program('kill', 'notepad', { no: true }), program('list', undefined, { programs: 'not read' }), program('kill', 'notepad', { programs: 'refused' }), program('kill', 'notepad', { programs: 'stays' }),
  program('restart', 'nothing'), program('restart', 'chrome'), program('restart', 'notepad'), program('restart', 'notepad', { programs: 'does not start' }),
  hands('control_system', { action: 'shell', target: 'dir' }), hands('control_system', { action: 'powershell', target: 'Get-Date' }), hands('control_system', { action: 'fly' }), hands('control_system', { action: 'restart_jarvis' }),
  ...['start_service', 'stop_service', 'restart_service'].flatMap((action) => ['spooler', "a'; b", ''].map((target) => hands('control_system', { action, target }))),
  ...[['alt', 'f4'], ['Win', 'R'], ['ctrl', 'shift', 'esc'], ['ctrl', 'a', 'delete']].map((keys) => hands('control_keyboard', { action: 'press_hotkey', keys })),
];

const file = (action: string, at: string, more: Record<string, unknown> = {}, no = false): Step => ({ desk: 'none', tool: 'control_file', args: { action, path: at, ...more }, ...(no ? { no } : {}) });
/** In this order, in the test's own folder. The place outside does not exist. */
const FILES: Step[] = [
  file('create_folder', '<work>/box/in'), file('write', '<work>/box/a.txt', { content: 'one' }), file('write', '<work>/box/a.txt', { content: 'two' }), file('read', '<work>/box/a.txt'), file('write', '<work>/box/a.json', { content: '{}' }, true), file('write', '<work>/box/a.json', { content: '{}' }),
  file('read', '<work>/box/none.txt'), file('read', '<work>/box'), file('copy', '<work>/box/a.txt', { destination: '<work>/box/b.txt' }), file('copy', '<work>/box/none', { destination: '<work>/box/c.txt' }), file('move', '<work>/box/b.txt', { destination: '<work>/box/in/b.txt' }), file('rename', '<work>/box/in/b.txt', { destination: '<work>/box/in/c.txt' }),
  file('move', '<work>/box/none', { destination: '<work>/box/x' }), file('copy', '<work>/box/a.txt', { destination: '/no-such-place/a.txt' }), file('copy', '/no-such-place/a', { destination: '<work>/box/h' }), file('read', '/no-such-place/a'), file('read', '<work>/box/.env'), file('write', '<work>/box/.env', { content: 'A=1' }, true), file('write', '', { content: 'x' }),
  file('delete', '<work>/box/a.txt', {}, true), file('delete', '<work>/box/a.txt'), file('delete', '<work>/box/none'), file('delete_folder', '<work>/box/in', {}, true), file('delete_folder', '<work>/box/in'), file('delete_folder', '<work>/box/none'), file('fly', 'x'),
];

const OPENS: Array<{ args: Record<string, unknown>; usual?: string; say?: string; no?: boolean; how?: string }> = [
  ...['notepad', 'Calculator', 'vs code', 'settings', 'downloads', 'spotify', 'edge', 'youtube', 'chrome', 'gmail', 'whats app'].map((target) => ({ args: { target } })), { args: { target: 'youtube' }, say: 'open youtube in my chrome' }, { args: { target: 'youtube' }, usual: 'obscura' },
  { args: { target: 'cmd' } }, { args: { target: 'cmd' }, no: true }, { args: { target: 'cmd', dryRun: true } }, { args: { target: 'notepad', dryRun: true } },
  ...['https://evil.example', 'www.x.example', 'C:\\x.exe', '\\\\nas\\x', 'a|b', 'x.bat', 'notes.exe', 'paint', '', ' '].map((target) => ({ args: { target } })), { args: {} }, { args: { target: 'notepad' }, how: 'code 1' }, { args: { target: 'notepad' }, how: 'broken' }, { args: { target: 'youtube' }, how: 'code 2' },
];

export const steering = (work: string): Recording => ({
  name: 'steering',
  about: 'Windows, apps, programs and files: which one is meant, what is asked, what is refused',
  notHere: () => (process.platform === 'win32' ? 'its desktops were made up on a Unix system' : undefined),
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const match = await import('../../control/appMatch.js') as any;
    const { windowController } = await import('../../control/windowController.js') as any;
    const { appController } = await import('../../control/appController.js') as any;
    const { processController } = await import('../../control/processController.js') as any;
    const { permissionSession } = await import('../../control/permissionSession.js') as any;
    const { approvalGate } = await import('../../security/approvalGate.js') as any;
    const { openAppDeps } = await import('../../skills/automation/skill.js') as any;
    const browser = await import('../../core/browserChoice.js') as any;
    const { beginTrace, endTrace } = await import('../../core/traceContext.js');
    const real = { window: windowController.deps, app: appController.deps, process: processController.deps, ask: approvalGate.requestApproval, may: permissionSession.checkPermission, open: { ...openAppDeps } };

    const windowsOf = (desk: string) => DESKS[desk]!.map(([name, windowTitle, hwnd], i) => ({ name, pid: 100 + i, windowTitle, ...(hwnd ? { hwnd } : {}) }));
    const list = ['notepad', 'notepad++', 'chrome', 'lsass', 'svchost', 'Code', 'Antigravity', 'MsMpEng'].map((name, i) => ({ ProcessName: name, Id: 101 + i, CPU: 1.5, WorkingSet: 4096 }));
    let now: Step = STEPS[0]!;
    let told: unknown[] = [];
    let asked: string[] = [];
    let running = [...list];
    const deps = {
      windows: async () => {
        const open = windowsOf(now.desk); const front = open[now.front ?? 0];
        return { activeWindow: { title: front?.windowTitle ?? '', processName: front?.name ?? '', pid: front?.pid ?? 0, hwnd: front?.hwnd ?? '' }, openApps: open, ...(now.desk === 'notread' ? { unavailable: 'Windows did not answer' } : {}) };
      },
      automate: async (args: string[]) => { told.push(args.join(' ')); return `done: ${args.slice(2).join(' ')}`; },
      approve: async (title: string, what: string) => { asked.push(`${title}: ${what}`); return !now.no; },
      allWindows: async () => { if (now.desk === 'notread') throw new Error('Windows did not answer'); return windowsOf(now.desk); },
      // The list of programs is the one above, and only that list changes.
      powershell: async (script: string) => {
        if (/^Get-Process \|/.test(script)) return now.programs === 'not read' ? { exitCode: 1, stdout: '', stderr: 'no answer' } : { exitCode: 0, stdout: JSON.stringify(running), stderr: '' };
        const id = Number(/-Id (\d+)/.exec(script)![1]);
        if (!/^Stop-Process/.test(script)) return { exitCode: 0, stdout: running.some((p) => p.Id === id) ? 'running' : 'gone', stderr: '' };
        told.push(`end ${id}`);
        if (now.programs === 'refused') return { exitCode: 1, stdout: '', stderr: 'Access is denied\nmore' };
        if (now.programs !== 'stays') running = running.filter((p) => p.Id !== id);
        return { exitCode: 0, stdout: '', stderr: '' };
      },
      start: async (name: string) => { told.push(`start ${name}`); if (now.programs === 'does not start') throw new Error('no such program'); },
      spawn: () => { throw new Error('nothing is started in a recording'); },
    };
    const tidy = (value: unknown): unknown => {
      let v: any = value;
      try { v = JSON.parse(String(value)); } catch { /* not data */ }
      if (v && typeof v === 'object' && 'durationMs' in v) { delete v.durationMs; delete v.permissionLevel; }
      return JSON.parse(JSON.stringify(v ?? null).split(work).join('<work>'));
    };
    const cases: Case[] = [];
    try {
      windowController.deps = deps; appController.deps = deps; processController.deps = deps;
      approvalGate.requestApproval = deps.approve;
      permissionSession.checkPermission = () => true;
      for (const desk of Object.keys(DESKS).slice(0, 6)) cases.push({ in: { desk }, out: windowsOf(desk) });
      for (const desk of Object.keys(DESKS).slice(0, 6)) for (const name of NAMES) {
        const open = windowsOf(desk);
        const by = match.matchAppWindows(name, open); const plan = match.planAppClose(name, open);
        const handles = (all: any[] | undefined) => all?.map((w) => w.hwnd ?? null);
        cases.push({ in: { on: desk, name }, out: { by: by.by, windows: handles(by.windows), plan: { ...plan, windows: handles(plan.windows) } } });
      }
      for (const step of [...STEPS, ...FILES]) {
        now = step; told = []; asked = []; running = [...list];
        const got = await answer(() => toolRegistryV2.get(step.tool).execute(here(step.args, work)));
        cases.push({ in: step, out: { got: tidy(got), told: tidy(told), asked: tidy(asked) } });
      }

      openAppDeps.platform = () => 'win32';
      let how = '';
      openAppDeps.spawn = (cmd: string, args: string[], options: { windowsHide?: boolean }) => {
        if (how === 'broken') throw new Error('no such program');
        told.push([path.basename(cmd), ...args, ...(options.windowsHide ? ['(hidden)'] : [])]);
        return { on: (event: string, fn: (code: number) => void) => { if (event === 'exit') setTimeout(() => fn(how ? Number(how.slice(5)) : 0), 2); }, unref: () => undefined };
      };
      process.env['JARVIS_CHROME_PATH'] = path.join(work, 'chrome.exe'); fs.writeFileSync(path.join(work, 'chrome.exe'), '');
      for (const { args, ...more } of OPENS) {
        how = more.how ?? ''; told = []; asked = []; now = { ...STEPS[0]!, no: more.no };
        browser.forgetTaskBrowser();
        fs.mkdirSync(path.dirname(browser.settingsFile()), { recursive: true });
        fs.writeFileSync(browser.settingsFile(), JSON.stringify({ browser: { default: more.usual ?? 'everyday' } }));
        beginTrace('voice', more.say ?? 'open it');
        const got = await answer(() => toolRegistryV2.get('open_app').execute(args));
        endTrace();
        cases.push({ in: { open_app: args, ...more }, out: { got: tidy(got), told: tidy(told), asked: tidy(asked), now: browser.currentTaskBrowser() ?? null } });
      }
    } finally {
      endTrace(); browser.forgetTaskBrowser(); fs.rmSync(browser.settingsFile(), { force: true });
      delete process.env['JARVIS_CHROME_PATH'];
      windowController.deps = real.window; appController.deps = real.app; processController.deps = real.process;
      approvalGate.requestApproval = real.ask; permissionSession.checkPermission = real.may; Object.assign(openAppDeps, real.open);
    }
    return cases;
  },
});
