/**
 * tests/whichWindowQuestionTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "Maximize the Chrome you are using" (owner's PC, 2026-12-10): JARVIS
 * maximized a Chrome window and its check said "the window is maximised", but
 * it was not the window the owner meant. Two Chrome windows were open (the
 * owner's everyday Chrome and JARVIS's own); control_window took the first one
 * that matched "chrome" (control/windowController.ts, findHwnd).
 *
 * Owner's decision (2026-12-11): when a name matches more than one window,
 * JARVIS asks which one, naming each by its title, and never picks one itself.
 *
 *   1. two Chrome windows, "maximize chrome": nothing is maximized; the
 *      answer is a question that names both windows
 *   2. the same for minimize, focus, move and resize, and for control_app
 *      focus and control_window close; three windows are all named
 *   3. the question is final: not retried by the action queue
 *   4. the question is what JARVIS says, not "One of my tools failed"
 *   5. answered by a title: only that window is maximized
 *   6. unchanged: one matching window is acted on with no question
 *
 * Every dependency is a stand-in (window list, window actions, permission).
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-which-window-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_PROFILE'] = path.join(workspace, 'no-chrome-profile');
process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
delete process.env['JARVIS_CDP_PORT'];
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const { pcControlKernel } = await import('../control/pcControlKernel.js');
const { windowController } = await import('../control/windowController.js');
const { permissionSession } = await import('../control/permissionSession.js');
const { actionAuditLog } = await import('../control/actionAuditLog.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { psSession } = await import('../perception/windowsState.js');

const { appController } = await import('../control/appController.js');
// The window tools need Windows; the platform is stood in for (core/capabilities.ts).
(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';
(permissionSession as any).checkPermission = () => true;
(approvalGate as any).requestApproval = async () => true;
psSession.stop();
(psSession as any).isAlive = () => true;
(psSession as any).query = async () => { throw new Error('PowerShell is not used in this test'); };
(psSession as any).queryWhenFree = (psSession as any).query;
(actionAuditLog as any).log = async () => undefined;

const EVERYDAY = { name: 'chrome', pid: 100, windowTitle: 'Gmail - Google Chrome', hwnd: '0x100' };
const JARVIS = { name: 'chrome', pid: 200, windowTitle: 'YouTube - Google Chrome', hwnd: '0x200' };
const NOTEPAD = { name: 'notepad', pid: 7, windowTitle: 'notes.txt - Notepad', hwnd: '0x1A2B' };
let reads = 0;
const automated: string[][] = [];
const deskDeps = (apps: any[]) => ({
  windows: async () => { reads++; return { activeWindow: { title: '', processName: '', pid: 0 }, openApps: apps }; },
  allWindows: async () => apps.map((a) => ({ hwnd: a.hwnd, title: a.windowTitle, process: a.name, pid: a.pid })),
  automate: async (args: string[]) => { automated.push(args); return `Done for window ${args[args.length - 1]}`; },
  approve: async () => true,
});
const handles = () => automated.map((a) => a[a.indexOf('-Hwnd') + 1]);
// The registry's check after a window action (core/verifiers.ts) reads the
// window back. These windows are stand-ins, so the check reads what was done
// to them here, the same on Windows and Linux.
const { windowChecks } = await import('../core/verifiers.js');
windowChecks.onWindows = () => true;
windowChecks.windowState = async (hwnd: string) => {
  const done = automated.filter((a) => String(a[a.indexOf('-Hwnd') + 1]).toLowerCase() === hwnd.toLowerCase()).map((a) => a[a.indexOf('-ActionType') + 1]);
  return { exists: true, visible: true, foreground: done.includes('focus'), minimized: done.includes('minimize'), maximized: done.includes('maximize') };
};

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { TaskGraphBuilder } = await import('../core/taskGraphEngine.js');
const { reflectionEngine } = await import('../core/reflectionEngine.js');
const { agentMemory } = await import('../memory/agentMemory.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();

console.log('\n=== More than one matching window: JARVIS asks which ===\n');

try {
  // 1. The owner's case, through the tool the planner calls.
  (windowController as any).deps = deskDeps([EVERYDAY, JARVIS, NOTEPAD]);
  automated.length = 0; reads = 0;
  const r = await toolRegistryV2.execute('control_window', { action: 'maximize', target: 'chrome' });
  const said = `${r.error ?? ''} ${r.output ?? ''}`;
  ok('1. two Chrome windows: neither is maximized', automated.length === 0, JSON.stringify(automated));
  ok('1. …the tool does not report success', r.success === false, said.slice(0, 200));
  ok('1. …it asks which window, naming both by title', /Which chrome window, sir\?/.test(said) && said.includes('Gmail - Google Chrome') && said.includes('YouTube - Google Chrome'), said.slice(0, 240));

  // 3. Final: the action queue does not try it again (each try reads the window list once).
  ok('3. the question is not retried', reads === 1, `window list read ${reads} times`);

  // 4. What JARVIS says.
  const b = new TaskGraphBuilder('maximize the google chrome that we are using');
  b.addTask({ tool: 'control_window', args: { action: 'maximize', target: 'chrome' }, description: 'control_window', maxRetries: 0 });
  const graph = b.build();
  for (const n of graph.nodes.values()) { n.status = 'failed'; n.error = r.error ?? ''; n.retryCount = 1; n.startedAt = Date.now() - 1_000; n.completedAt = Date.now(); }
  graph.status = 'failed';
  const spoken = (await reflectionEngine.reflect(graph, agentMemory)).voiceMessage ?? '';
  ok('4. JARVIS says the question itself', /^Which chrome window, sir\?/.test(spoken) && !/One of my tools failed/.test(spoken), spoken);
  ok('4. …short enough to be spoken whole', spoken.length <= 160, `${spoken.length} characters`);

  // 2. The other window actions.
  for (const [name, run] of [
    ['minimize', () => pcControlKernel.minimizeWindow('chrome')],
    ['focus', () => pcControlKernel.focusWindow('chrome')],
    ['move', () => pcControlKernel.moveWindow('chrome', 10, 10)],
    ['resize', () => pcControlKernel.resizeWindow('chrome', 800, 600)],
  ] as Array<[string, () => Promise<any>]>) {
    automated.length = 0;
    const k = await run();
    ok(`2. ${name}: nothing done, and the same question`, automated.length === 0 && k.success === false && /Which chrome window, sir\?/.test(String(k.error)), String(k.error ?? k.message).slice(0, 160));
  }

  // 2. control_app focus picked the first window the same way ("chrome is in front").
  (appController as any).deps = deskDeps([EVERYDAY, JARVIS, NOTEPAD]);
  automated.length = 0;
  const app = await pcControlKernel.focusApp('chrome');
  ok('2. control_app focus: nothing done, and the same question', automated.length === 0 && app.success === false && /Which chrome window, sir\?/.test(String(app.error)), String(app.error ?? app.message).slice(0, 160));

  // 2. Three windows of one program: all three are named.
  const NOTEPAD2 = { name: 'notepad', pid: 8, windowTitle: 'todo.txt - Notepad', hwnd: '0x2B3C' };
  const NOTEPAD3 = { name: 'notepad', pid: 9, windowTitle: 'ideas.txt - Notepad', hwnd: '0x3C4D' };
  (windowController as any).deps = deskDeps([NOTEPAD, NOTEPAD2, NOTEPAD3]);
  automated.length = 0;
  const three = await pcControlKernel.minimizeWindow('notepad');
  const q3 = String(three.error ?? '');
  ok('2. three Notepad windows: nothing done, and all three are named', automated.length === 0 && /Which notepad window, sir\?/.test(q3)
    && ['notes.txt - Notepad', 'todo.txt - Notepad', 'ideas.txt - Notepad'].every((t) => q3.includes(t)), q3.slice(0, 200));
  // 2. control_window close by name: closing the wrong one of two windows is worse still.
  automated.length = 0;
  const closeTwo = await pcControlKernel.closeWindow('notepad');
  const qc = String(closeTwo.error ?? '');
  ok('2. close "notepad" with three Notepad windows: nothing closed, and all three are named', automated.length === 0 && closeTwo.success === false
    && /Which notepad window, sir\?/.test(qc) && ['notes.txt - Notepad', 'todo.txt - Notepad', 'ideas.txt - Notepad'].every((t) => qc.includes(t)), qc.slice(0, 200));
  (windowController as any).deps = deskDeps([NOTEPAD]);
  automated.length = 0;
  const closeOne = await pcControlKernel.closeWindow('notepad');
  ok('6. close "notepad" with one Notepad window: it is closed, no question', closeOne.success === true && handles().join(',') === '0x1A2B', `${closeOne.success} ${handles().join(',')} ${String(closeOne.error ?? '').slice(0, 100)}`);
  (windowController as any).deps = deskDeps([EVERYDAY, JARVIS, NOTEPAD]);

  // 5. The owner answers with a title.
  automated.length = 0;
  const a = await toolRegistryV2.execute('control_window', { action: 'maximize', target: 'YouTube' });
  ok('5. answered "YouTube": only that window is maximized', a.success === true && handles().join(',') === '0x200', `${a.success} ${handles().join(',')} ${(a.error ?? '').slice(0, 120)}`);

  // 6. Unchanged: one match, no question.
  (windowController as any).deps = deskDeps([JARVIS, NOTEPAD]);
  automated.length = 0;
  const one = await toolRegistryV2.execute('control_window', { action: 'maximize', target: 'chrome' });
  ok('6. one Chrome window: it is maximized, no question', one.success === true && handles().join(',') === '0x200', `${one.success} ${handles().join(',')} ${(one.error ?? '').slice(0, 120)}`);
  (appController as any).deps = deskDeps([JARVIS, NOTEPAD]);
  automated.length = 0;
  const oneApp = await pcControlKernel.focusApp('chrome');
  ok('6. control_app focus with one Chrome window: focused, no question', oneApp.success === true && handles().join(',') === '0x200', `${oneApp.success} ${handles().join(',')}`);
  // A window handle names exactly one window: never a question.
  (windowController as any).deps = deskDeps([EVERYDAY, JARVIS, NOTEPAD]);
  automated.length = 0;
  const byHandle = await pcControlKernel.maximizeWindow('0x100');
  ok('6. a window handle is never a question', byHandle.success === true && handles().join(',') === '0x100', `${byHandle.success} ${handles().join(',')}`);
} finally {
  try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
