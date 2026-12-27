/**
 * tests/ownerTrustTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner, 2026-12-27: "opening and closing apps: these questions should not
 * appear, I am not deleting a program". JARVIS_LEVEL2_POLICY=trust runs
 * everyday actions without a question (security/ownerTrust.ts) and still asks
 * where something can be lost, sent or changed in Windows.
 *
 * The real registry, risk engine and gate; only the person's answer and the
 * bodies of the tools are stand-ins. The answer is always "no", so a tool that
 * ran was not asked about.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-trust-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
process.env['JARVIS_OBSIDIAN_VAULT'] = '';
process.env['JARVIS_LEVEL2_POLICY'] = 'trust';
delete process.env['JARVIS_DEFAULT_PERMISSION_LEVEL'];
(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { beginTrace, endTrace } = await import('../core/traceContext.js');
const inRequest = async <T>(text: string, source: 'voice' | 'cli', fn: () => Promise<T>): Promise<T> => { beginTrace(source, text); try { return await fn(); } finally { endTrace(); } };
const { permissionSession } = await import('../control/permissionSession.js');
const { onlyReads } = await import('../security/ownerTrust.js');
const { level2Policy } = await import('../security/riskEngine.js');
const { AppController } = await import('../control/appController.js') as any;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
let asked = 0;
const no = async () => { asked++; return 'NO'; };
(approvalGate as any)._promptWithTimeout = no;
(approvalGate as any)._voiceOrTextPromptWithTimeout = no;
for (const name of toolRegistryV2.names()) (toolRegistryV2.get(name) as any).execute = async () => { ran++; inside = permissionSession.checkPermission(2, 'inside'); return JSON.stringify({ success: true }); };
let ran = 0;
let inside = false;

type Args = Record<string, unknown>;
const how = async (request: string, tool: string, args: Args) => {
  asked = 0; ran = 0; inside = false;
  const r = await inRequest(request, 'voice', () => toolRegistryV2.execute(tool, args));
  return { what: ran ? 'ran' : asked ? 'asked' : /RISK_REFUSED/.test(r.error ?? '') ? 'refused' : `other: ${r.error} ${r.output}`.slice(0, 90), asked };
};
const free = path.join(work, 'new.txt');
const there = path.join(work, 'there.txt'); fs.writeFileSync(there, 'x');

console.log('\n=== JARVIS asks only for dangerous things ===\n');
console.log('--- 1. No question ---');
const runs: Array<[string, string, Args]> = [
  ['open notepad', 'control_app', { action: 'open', target: 'notepad' }],
  ['open whatsapp', 'control_app', { action: 'open', target: 'whatsapp' }],
  ['open cmd', 'control_app', { action: 'open', target: 'cmd' }],
  ['close notepad', 'control_app', { action: 'close', target: 'notepad' }],
  ['restart notepad', 'control_app', { action: 'restart', target: 'notepad' }],
  ['close this window', 'control_window', { action: 'close_current' }],
  ['move notepad to the left', 'control_window', { action: 'move', target: 'notepad', x: 1, y: 1 }],
  ['close the youtube tab', 'control_browser', { action: 'close', target: 'github' }],
  ['type hello', 'control_keyboard', { action: 'type', text: 'hello' }],
  ['press ctrl s', 'control_keyboard', { action: 'press_hotkey', keys: ['ctrl', 's'] }],
  ['click there', 'control_mouse', { action: 'click', x: 5, y: 5 }],
  ['kill the notepad process', 'control_process', { action: 'kill', target: 'notepad' }],
  ['make a file new.txt', 'control_file', { action: 'write', path: free, content: 'x' }],
  ['open the display settings', 'control_system', { action: 'settings', target: 'display' }],
  ['which programs are open', 'control_system', { action: 'powershell', target: 'Get-Process | Where-Object {$_.MainWindowTitle -ne ""} | Select-Object Name, MainWindowTitle | Format-Table -AutoSize' }],
];
for (const [request, tool, args] of runs) {
  const h = await how(request, tool, args);
  ok(`"${request}"`, h.what === 'ran' && h.asked === 0, h.what);
}
await how('close notepad', 'control_app', { action: 'close', target: 'notepad' });
ok('the call has the level it needs, for that call only', inside && !permissionSession.checkPermission(2, 'after'));

console.log('\n--- 2. Still asked ---');
const asks: Array<[string, string, Args]> = [
  ['delete new.txt', 'control_file', { action: 'delete', path: there }],
  ['delete the folder', 'control_file', { action: 'delete_folder', path: path.join(work, 'data') }],
  ['empty the trash', 'files', { action: 'empty_trash' }],
  ['write there.txt', 'control_file', { action: 'write', path: there, content: 'x' }],
  ['write app.ts', 'control_file', { action: 'write', path: path.join(work, 'app.ts'), content: 'x' }],
  ['run it', 'control_system', { action: 'powershell', target: 'Get-Process | Stop-Process' }],
  ['run it', 'control_system', { action: 'shell', target: 'echo hello' }],
  ['stop the printer service', 'control_system', { action: 'stop_service', target: 'Spooler' }],
  ['press alt f4', 'control_keyboard', { action: 'press_hotkey', keys: ['alt', 'f4'] }],
  ['press shift delete', 'control_keyboard', { action: 'press_hotkey', keys: ['shift', 'delete'] }],
  ['close the browser', 'control_browser', { action: 'close_browser' }],
];
for (const [request, tool, args] of asks) {
  const h = await how(request, tool, args);
  ok(`"${request}" (${tool} ${args['action']})`, h.what === 'asked', h.what);
}

console.log('\n--- 3. What the owner did not say ---');
ok('a key press nobody asked for', (await how('read this page to me', 'control_keyboard', { action: 'type', text: 'del *' })).what === 'asked');
ok('ending a program that was not named', (await how('why is it slow', 'control_process', { action: 'kill', target: 'notepad' })).what === 'asked');
ok('opening cmd that was not named', (await how('read this page to me', 'control_app', { action: 'open', target: 'cmd' })).what === 'asked');
asked = 0; ran = 0;
await toolRegistryV2.execute('control_process', { action: 'kill', target: 'notepad' });
ok('no request of the owner at all', ran === 0 && asked === 1);
ok('erasing a disk is refused, not asked', (await how('format c', 'control_system', { action: 'shell', target: 'format c:' })).what === 'refused');

console.log('\n--- 4. PowerShell that only looks ---');
for (const c of ['Get-Process', 'Get-Service | Sort-Object Status', 'Get-CimInstance Win32_OperatingSystem | Select-Object Caption', "Get-Process | Where-Object { $_.CPU -gt 100 -and $_.Name -like 'n*' }"]) ok(c, onlyReads(c));
for (const c of ['Get-Process; Remove-Item x', 'Get-Process | Stop-Process', 'Get-Content .env', 'Get-Process > a.txt', 'Get-Process | Out-File a', 'Get-Process | Where-Object { Remove-Item x }',
  'Get-Process | Where-Object { $_.Name -eq "$(calc)" }', 'Get-Process | ForEach-Object { $_.Kill() }', 'Get-Process -ComputerName other', 'Get-Clipboard', 'Get-Process\nRemove-Item x', 'Get-Process `\nx', '(Get-Process).Kill()', 'Get-CimInstance Win32_Process | Remove-CimInstance', 'Get-Process & calc', '']) ok(`not: ${JSON.stringify(c)}`, !onlyReads(c));

console.log('\n--- 5. Closing several windows ---');
{
  let shown = 0; let closed = 0;
  const w = (hwnd: string, windowTitle: string) => ({ name: 'notepad', pid: 5, windowTitle, hwnd });
  const app = new AppController({ windows: async () => ({ activeWindow: { title: '', processName: '', pid: 0 }, openApps: [w('0x1', 'a - Notepad'), w('0x2', 'b - Notepad')] }), automate: async () => { closed++; return ''; }, approve: async () => { shown++; return false; } });
  (toolRegistryV2.get('control_app') as any).execute = async (a: Args) => app.closeApp(String(a['target']));
  await inRequest('close notepad', 'cli', () => toolRegistryV2.execute('control_app', { action: 'close', target: 'notepad' }));
  ok('all Notepad windows close without a question', closed === 2 && shown === 0, `closed ${closed}, asked ${shown}`);
  closed = 0;
  await inRequest('close note', 'cli', () => toolRegistryV2.execute('control_app', { action: 'close', target: 'note' }));
  ok('a name that is not quite right still asks', closed === 0 && shown === 1, `closed ${closed}, asked ${shown}`);
}

console.log('\n--- 6. The setting ---');
ok('only when it is set', level2Policy({}) === 'session' && level2Policy({ JARVIS_LEVEL2_POLICY: ' Trust ' }) === 'trust' && level2Policy({ JARVIS_LEVEL2_POLICY: 'yes' }) === 'session');
(toolRegistryV2.get('control_app') as any).execute = async () => { ran++; return '{"success":true}'; };
delete process.env['JARVIS_LEVEL2_POLICY'];
ok('without it, closing an app needs full control mode as before', !/^ran/.test((await how('close notepad', 'control_app', { action: 'close', target: 'notepad' })).what));

console.log('\n--- 7. "What is on my screen" needs no PowerShell ---');
{
  const { selectPlanningToolNames } = await import('../core/planningToolSelection.js') as any;
  for (const q of ['what you are saying at my screen', 'tell me what is currently on at my screen', 'what is on my screen', 'which programs are open on my desktop']) {
    const tools: string[] = selectPlanningToolNames(q);
    ok(`"${q}" offers the open windows, not commands`, tools.includes('windows_overview') && !tools.includes('control_system'), tools.join(', '));
  }
  const loud: string[] = selectPlanningToolNames('turn the volume down and tell me what is on my screen');
  ok('another reason still offers it', loud.includes('control_system'), loud.join(', '));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
fs.rmSync(work, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
