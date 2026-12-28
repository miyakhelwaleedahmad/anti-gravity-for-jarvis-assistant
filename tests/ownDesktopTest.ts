/**
 * tests/ownDesktopTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "Create a folder at my desktop" (owner's PC, 2026-12-28): a model does not
 * know the name of the owner's Windows folder. "Desktop/x" became a folder
 * inside JARVIS, and "C:\Users\User\Desktop\x" was refused.
 *
 *   1. Desktop, Documents and Downloads are the owner's own
 *   2. nothing else is reached by it
 *   3. through the registry: made on the Desktop, and said to be there
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-own-desktop-')));
const home = path.join(base, 'home', 'me');
const workspace = path.join(base, 'jarvis');
for (const dir of [path.join(home, 'Desktop'), path.join(home, 'Documents'), path.join(workspace, 'memory'), path.join(workspace, 'data')]) fs.mkdirSync(dir, { recursive: true });
process.env['HOME'] = home;
process.env['USERPROFILE'] = home;
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_OBSIDIAN_VAULT'] = '';
process.env['JARVIS_LEVEL2_POLICY'] = 'ask';

const { checkFilePath } = await import('../security/fsPolicy.js');
const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { approvalGate } = await import('../security/approvalGate.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const at = (raw: string) => { const c = checkFilePath(raw); return c.ok ? c.path : `refused: ${c.reason}`; };

console.log('\n=== The owner\'s own Desktop ===\n--- 1. What it means ---');
const windows = process.platform === 'win32';
const wants: Array<[string, string]> = [
  ['Desktop/my folder', path.join(home, 'Desktop', 'my folder')],
  ['desktop/a/b.txt', path.join(home, 'Desktop', 'a', 'b.txt')],
  ['~/Documents/x', path.join(home, 'Documents', 'x')],
  ['Downloads', path.join(home, 'Downloads')],
  [path.join(home, 'Desktop', 'x'), path.join(home, 'Desktop', 'x')],
  // Only Windows reads these as paths of its own.
  ...(windows ? [
    ['C:\\Users\\NoSuchUserHere\\Desktop\\x', path.join(home, 'Desktop', 'x')],
    ['C:/Users/<username>/Downloads/x', path.join(home, 'Downloads', 'x')],
    ['Desktop\\x', path.join(home, 'Desktop', 'x')],
  ] as Array<[string, string]> : []),
];
for (const [raw, want] of wants) ok(`"${raw}"`, at(raw) === want, at(raw));

console.log('\n--- 2. What it does not mean ---');
for (const raw of ['notes/Desktop/x', 'desktop2/x', 'my desktop/x']) ok(`"${raw}" stays in the JARVIS folder`, at(raw) === path.resolve(workspace, raw), at(raw));
const up = `Desktop/${'../'.repeat(12)}etc/passwd`;
ok('a way out of the Desktop is refused', at(up).startsWith('refused'), at(up));
if (windows) {
  // A real other user of this PC: not silently the owner's.
  ok('another user\'s Desktop is still refused', at('C:\\Users\\Public\\Desktop\\x').startsWith('refused'), at('C:\\Users\\Public\\Desktop\\x'));
  ok('…and so is Windows itself', at('C:\\Windows\\Desktop\\x').startsWith('refused'), at('C:\\Windows\\Desktop\\x'));
}

console.log('\n--- 3. Through the registry ---');
registerAllTools();
(approvalGate as any).requestApproval = async () => true;
const files = async (args: Record<string, unknown>) => { const r = await toolRegistryV2.execute('files', args); let body: any; try { body = JSON.parse(r.output); } catch { /* plain text */ } return { ...r, did: String(body?.did ?? r.output) }; };
let r = await files({ action: 'create', path: 'Desktop/holiday', folder: true });
ok('the folder is on the Desktop, not inside JARVIS', r.success && fs.statSync(path.join(home, 'Desktop', 'holiday')).isDirectory() && !fs.existsSync(path.join(workspace, 'Desktop')), r.output);
ok('…and it is said where', /holiday on your Desktop/.test(r.did), r.did);
r = await files({ action: 'create', path: 'plans', folder: true });
ok('without a place it is made in the JARVIS folder, and that is said', r.success && fs.existsSync(path.join(workspace, 'plans')) && /plans in the JARVIS folder/.test(r.did), r.did);
r = await files({ action: 'move', path: 'plans', to: 'Desktop' });
ok('"move it to my desktop"', r.success && fs.existsSync(path.join(home, 'Desktop', 'plans')) && !fs.existsSync(path.join(workspace, 'plans')), r.output);
r = await files({ action: 'delete', path: 'Desktop' });
ok('the Desktop itself is not deleted', !r.success && fs.existsSync(path.join(home, 'Desktop', 'plans')), r.output);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
fs.rmSync(base, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
