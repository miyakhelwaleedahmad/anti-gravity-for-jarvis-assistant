/**
 * tests/openAppOneRuleTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Opening something follows one rule, whichever tool does it
 * (security/openAppPolicy.ts). `open_app` had an allow-list and asked before
 * Command Prompt; `control_app open` and `restart` gave any name or path to
 * `cmd /c start` at the default level: PowerShell, the registry editor or a
 * downloaded program started without a question.
 *
 * Nothing is opened: the program starter and the owner's answer are stand-ins.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-open-rule-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_LEVEL2_POLICY'];
delete process.env['JARVIS_DEFAULT_PERMISSION_LEVEL'];
(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { AppController, appController } = await import('../control/appController.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { permissionSession } = await import('../control/permissionSession.js');
const { assessRisk, decide } = await import('../security/riskEngine.js');
const { checkCall } = await import('../core/agents/permissions.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const LISTED = ['notepad', 'Notepad', 'notepad.exe', 'calculator', 'calc', 'edge', 'msedge', 'firefox', 'chrome', 'vs code', 'spotify', 'settings', 'downloads',
  'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', 'https://github.com', 'www.example.com'];
const ASKED_TYPED = ['cmd', 'cmd.exe', 'command prompt', 'powershell', 'PowerShell.exe', 'pwsh', 'windows terminal', 'wt', 'wsl', 'bash', 'regedit', 'registry editor', 'mshta', 'wscript.exe', 'mmc', 'gpedit.msc'];
const ASKED = ['paint', 'mspaint', 'vlc', 'word', 'paint.net', 'mspaint.exe', 'Adobe Reader 11'];
const REFUSED = ['C:\\Users\\me\\Downloads\\setup.exe', 'C:/Windows/System32/cmd.exe', 'D:evil.exe', '\\\\server\\share\\tool.exe', '//server/share', '/usr/bin/xterm', '..\\evil.exe',
  'evil.bat', 'run.ps1', 'x.vbs', 'setup.msi', 'thing.lnk', 'page.hta', 'keys.reg', 'saver.scr', 'old.com', 'notepad&calc', 'a|b', '%comspec%', '"x"', 'file:///C:/x.exe', 'ms-msdt:/id', 'search-ms:q', 'javascript:1',
  '/b notepad', '-x', '', '   ', 'note\npad', '%77ww', 'shell:startup', `paint ${'x'.repeat(200)}`];

console.log('\n=== One rule for opening apps ===\n--- 1. The risk of a call ---');
const LEVELS = [0, 1, 2] as const;
const outcome = (action: string, target: string, sessionLevel: number, policy: 'session' | 'ask' = 'session') => {
  const args = { action, target };
  const risk = assessRisk({ tool: 'control_app', args, baseRisk: toolRegistryV2.riskOf('control_app', args) });
  return { risk, decision: decide(risk, { sessionLevel, policy, floor: 0 }) };
};
for (const target of LISTED) {
  const r = outcome('open', target, 1);
  ok(`open "${target}" runs at the default level, as before`, r.risk.level === 1 && r.decision.outcome === 'allow', JSON.stringify(r));
}
for (const [names, level] of [[ASKED_TYPED, 3], [ASKED, 2]] as const) {
  for (const target of names) {
    const all = LEVELS.map((l) => outcome('open', target, l));
    ok(`open "${target}" asks at every session level, risk ${level}`, all.every((r) => r.risk.level === level && r.decision.outcome === 'approve'), JSON.stringify(all[1]));
  }
}
for (const target of REFUSED) {
  const all = LEVELS.map((l) => outcome('open', target, l));
  ok(`open ${JSON.stringify(target)} is refused, also in full control mode`, all.every((r) => r.decision.outcome === 'deny' && r.decision.code === 'RISK_REFUSED'), JSON.stringify(all[1]));
  const again = outcome('restart', target, 2);
  ok(`…and so is restart`, again.decision.outcome === 'deny', JSON.stringify(again));
}
ok('restart notepad needs full control mode, as before', outcome('restart', 'notepad', 1).decision.outcome === 'deny' && outcome('restart', 'notepad', 2).decision.outcome === 'allow');
ok('restart powershell asks in full control mode', outcome('restart', 'powershell', 2).decision.outcome === 'approve' && outcome('restart', 'powershell', 1).decision.outcome === 'deny');
ok('close and focus are not changed', outcome('close', 'powershell', 2).decision.outcome === 'allow' && outcome('focus', 'C:\\x.exe', 1).decision.outcome === 'allow');

console.log('\n--- 2. Through the registry ---');
let asked: number[] = [];
let answer = true;
// Only a question that really reaches the owner counts; one the owner already answered does not.
(approvalGate as any)._promptWithTimeout = async () => { asked.push(1); return answer ? 'YES' : 'NO'; };
(approvalGate as any)._voiceOrTextPromptWithTimeout = (approvalGate as any)._promptWithTimeout;
const started: string[] = [];
const fakeSpawn = (_cmd: string, args: string[]) => { started.push(String(args.at(-1))); return { on: () => undefined, unref: () => undefined }; };
(appController as any).deps = { ...(appController as any).deps, spawn: fakeSpawn };
const tool = toolRegistryV2.get('control_app') as any;
tool.verify = async () => ({ status: 'unverifiable', evidence: 'nothing is really opened in this test' });
const call = async (target: string, action = 'open') => { asked = []; started.length = 0; return toolRegistryV2.execute('control_app', { action, target }); };

permissionSession.deactivateFullControl('test');
let r = await call('notepad');
ok('notepad opens without a question', r.success && asked.length === 0 && started.join() === 'notepad.exe', `${r.output} asked=${asked.length} started=${started}`);
answer = false;
r = await call('paint');
ok('paint: the owner says no, nothing starts', !r.success && r.error === 'APPROVAL_DENIED' && asked.length === 1 && started.length === 0, `${r.output} ${JSON.stringify(asked)}`);
const decision = approvalGate.recentDecisions(50).at(-1);
ok('…the question names it, at a level the voice may answer', decision?.target === 'paint' && decision.risk === 2 && !decision.approved, JSON.stringify(decision));
answer = true;
r = await call('paint');
ok('paint: the owner says yes, it starts, and is asked about once', r.success && asked.length === 1 && started.join() === 'paint', `${r.output} asked=${asked.length} started=${started}`);
// Owner's PC, 2026-12-26 and 27: Windows was given "camera" and "notifications", which name no program, and nothing opened.
for (const [target, uri] of [['camera', 'microsoft.windows.camera:'], ['webcam', 'microsoft.windows.camera:'], ['webcam camera', 'microsoft.windows.camera:'], ['notification settings', 'ms-settings:notifications']] as const) {
  r = await call(target);
  ok(`"${target}": asked as before, and Windows gets a name it knows`, r.success && asked.length === 1 && started.join() === uri, `${r.output} asked=${asked.length} started=${started}`);
}
// Owner's PC, 2026-12-27 20:20: the model answered this time, was offered the list of cameras too, and only listed them.
{
  const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
  for (const q of ['open my webcam camera', 'open camera', 'Jarvis, please open the camera', 'open notifications', 'show me my notifications', 'maximize the notification bar', 'close the notifications', 'close the camera']) ok(`"${q}": the model is offered the one tool that can open it`, selectPlanningToolNames(q).join() === 'control_app', selectPlanningToolNames(q).join());
  for (const [q, tool] of [['open the camera and tell me the weather', 'get_weather'], ['which camera do I have', 'windows_overview'], ['open notepad', 'open_app']] as const) ok(`"${q}": offered ${tool} as before`, selectPlanningToolNames(q).includes(tool), selectPlanningToolNames(q).join());
}
r = await call('C:\\Users\\me\\Downloads\\setup.exe');
ok('a program by its path: refused, nobody is asked, nothing starts', !r.success && r.error === 'RISK_REFUSED' && asked.length === 0 && started.length === 0, r.output);

console.log('\n--- 3. The controller itself, called without the registry ---');
let windows = 0;
let direct: string[] = [];
let yes = false;
const make = () => new AppController({
  windows: async () => { windows++; return { activeWindow: { title: '', processName: '', pid: 0 }, openApps: [] } as any; },
  automate: async () => '',
  approve: async (_title: string, what: string) => { direct.push(what); return yes; },
  spawn: fakeSpawn as any,
});
const error = async (f: () => Promise<string>) => { try { return `opened: ${await f()}`; } catch (e) { return (e as Error).message; } };
for (const target of REFUSED) {
  started.length = 0; direct = [];
  const m = await error(() => make().openApp(target));
  ok(`${JSON.stringify(target)}: refused by the safety policy`, /safety policy/i.test(m) && started.length === 0 && direct.length === 0, m);
}
started.length = 0; direct = [];
let m = await error(() => make().openApp('powershell'));
ok('powershell: asked, and not opened after a no', started.length === 0 && direct.length === 1 && /not approved/i.test(m), `${m} ${direct}`);
yes = true;
m = await error(() => make().openApp('powershell'));
ok('…and opened after a yes', started.join() === 'powershell.exe', `${m} ${started}`);
started.length = 0; windows = 0;
m = await error(() => make().restartApp('C:\\x\\setup.exe'));
ok('restart of a refused target closes nothing first', /safety policy/i.test(m) && windows === 0 && started.length === 0, `${m} windows=${windows}`);

// Owner's PC, 2026-12-28: "open notification" opened a page of Settings; the owner meant the panel on the right.
{
  let title = 'Inbox - Google Chrome';
  let unavailable: string | undefined;
  const keys: string[] = [];
  const panel = new AppController({
    windows: async () => ({ activeWindow: { title, processName: 'x', pid: 1 }, openApps: [], ...(unavailable ? { unavailable } : {}) }) as any,
    automate: async (args) => { keys.push(args.join(' ')); title = title === 'Action center' ? 'Inbox - Google Chrome' : 'Action center'; return ''; },
    approve: async () => true,
    spawn: fakeSpawn as any,
  });
  const WIN_A = '-Action press-key -Key a -Modifiers win';
  permissionSession.activateFullControl();
  started.length = 0;
  m = await error(() => panel.openApp('Notifications'));
  ok('notifications: Windows+A, and nothing is started', keys.join('|') === WIN_A && started.length === 0 && /on the right of the screen/.test(m), `${m} ${keys} ${started}`);
  m = await error(() => panel.openApp('notification bar'));
  ok('…open already: the keys would close it, so they are not pressed', keys.length === 1 && /already open/.test(m), `${m} ${keys}`);
  m = await error(() => panel.closeApp('notifications'));
  ok('…closed with the same keys', keys.length === 2 && title !== 'Action center' && /I closed/.test(m), `${m} ${keys}`);
  m = await error(() => panel.closeApp('action center'));
  ok('…not open: closing it presses nothing, which would open it', keys.length === 2 && /not open/.test(m), `${m} ${keys}`);
  title = ''; unavailable = 'PowerShell is busy';
  m = await error(() => panel.closeApp('notifications'));
  ok('…the window in front cannot be read: nothing is pressed, and that is said', keys.length === 2 && /could not be read/.test(m), `${m} ${keys}`);
  permissionSession.deactivateFullControl('test');
}

console.log('\n--- 4. Agents ---');
const scope = { tools: ['control_app:open'], maxRisk: 2 } as any;
const may = (target: string) => checkCall(scope, 'control_app', { action: 'open', target }, toolRegistryV2 as any);
ok('the PC agent may open notepad', may('notepad').allowed);
ok('…but not PowerShell, not even by asking', !may('powershell').allowed && may('powershell').code === 'AGENT_RISK_DENIED', JSON.stringify(may('powershell')));

console.log('\n--- 5. open_app keeps its own rule ---');
const { resolveTargetUrl } = await import('../security/openAppPolicy.js');
ok('open_app still refuses a name that is not listed', !resolveTargetUrl('paint').allowed && !resolveTargetUrl('paint').requiresApproval);
ok('open_app still asks for cmd and opens notepad', !!resolveTargetUrl('cmd').requiresApproval && resolveTargetUrl('notepad').allowed);

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
