/**
 * tests/realWindowAgeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Old window information shows its real age.
 *
 *   1. While PowerShell is busy, a background poll gets the last window list
 *      again. It was stored with the time of the poll, so the planner read
 *      "apps (0s ago)" for a list that could be minutes old.
 *   2. The read tools gave such a list without a word about its age. Older
 *      than a minute, they now say that the windows cannot be read.
 *   3. When the script failed inside PowerShell it answered "no window is
 *      open". Now it says that it could not read them.
 *
 * A stand-in for the PowerShell session; no PowerShell runs.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-window-age-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { getWindowsState, INLINE_SCRIPT, PSBusyError, psSession, freshWindowList } = await import('../perception/windowsState.js');
const { WorldState, worldState } = await import('../core/worldState.js');
const { systemStateObserver } = await import('../perception/systemStateObserver.js');
const openApps = (await import('../skills/get_open_apps/skill.js')).default;
const activeWindow = (await import('../skills/get_active_window/skill.js')).default;
const isAppOpen = (await import('../skills/is_app_open/skill.js')).default;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

// The session every reader uses, answering what the test says.
let answer: () => Promise<string> = async () => { throw new Error('no answer yet'); };
const session = psSession as any;
session.stop?.();
session.isAlive = () => true;
session.query = () => answer();
session.queryWhenFree = () => answer();
const list = (title: string) => async () => JSON.stringify({ activeWindow: { title, processName: 'notepad', pid: 4, hwnd: '4' }, openApps: [{ name: 'notepad', pid: 4, windowTitle: title, hwnd: '4' }] });
const busy = async () => { throw new PSBusyError('PS session busy'); };
const realNow = Date.now;
let shift = 0;
Date.now = () => realNow() + shift;
const poll = () => (systemStateObserver as any).pollWindowsState();

console.log('\n=== Old window information shows its real age ===\n--- 1. The time of the reading ---');
answer = list('Notes');
await poll();
const readAt = worldState.get('apps')!.observedAt;
ok('a fresh list has the time it was read', Math.abs(readAt - Date.now()) < 2000);
shift += 45_000; answer = busy;
await poll();
ok('PowerShell is busy: the old list keeps its old time', worldState.get('apps')!.observedAt === readAt, `${worldState.get('apps')!.observedAt - readAt} ms newer`);
ok('…and the planner reads its real age', /apps \(4[5-7]s ago\)/.test(worldState.summarize('which apps are open')), worldState.summarize('which apps are open'));
ok('…so it counts as stale', worldState.isStale('apps'));
const own = new WorldState();
await own.refresh(['apps']);
ok('the same when a request reads it itself', Math.abs(own.get('apps')!.observedAt - readAt) < 5, String(own.get('apps')!.observedAt - readAt));
let state = systemStateObserver.getState();
ok('get_system_state says how old it is', state.windowsAgeSeconds >= 45 && state.windowsAgeSeconds < 48, String(state.windowsAgeSeconds));

console.log('\n--- 2. The read tools ---');
ok('under a minute old: answered as before', JSON.parse(await openApps.execute()).length === 1 && JSON.parse(await activeWindow.execute()).title === 'Notes' && (await isAppOpen.execute({ appName: 'notepad' })) === 'true');
shift += 30_000;
await poll();
for (const [name, said] of [['get_open_apps', await openApps.execute()], ['get_active_window', await activeWindow.execute()], ['is_app_open', await isAppOpen.execute({ appName: 'notepad' })]] as const) {
  const r = JSON.parse(said);
  ok(`${name}: too old is said to be not readable`, r.success === false && /75 s ago/.test(r.error) && /can't read the open windows/.test(r.spoken), said);
}
answer = list('Letter');
await poll();
state = systemStateObserver.getState();
ok('PowerShell answers again: the new list, at once', JSON.parse(await activeWindow.execute()).title === 'Letter' && state.windowsAgeSeconds < 2 && !worldState.isStale('apps'), JSON.stringify(state.activeWindow));

console.log('\n--- 3. "Could not read" is not "nothing is open" ---');
answer = async () => JSON.stringify({ error: 'Add-Type : access denied' });
let r = await getWindowsState({ allowStale: true });
ok('an error inside PowerShell is a reason, not an empty list', /access denied/.test(r.unavailable ?? ''), JSON.stringify(r));
freshWindowList.read = async () => [{ process: 'notepad', pid: 4, title: 'Letter', hwnd: '0x4' } as any];
r = await getWindowsState();
ok('…and an action reads the windows another way', !r.unavailable && r.openApps.length === 1, JSON.stringify(r));
const caught = /catch \{([\s\S]*)\}\s*$/.exec(INLINE_SCRIPT)?.[1] ?? '';
ok('the script reports its error', /error/.test(caught) && /Exception\.Message/.test(caught) && !/openApps/.test(caught), caught.trim());
answer = async () => JSON.stringify({ activeWindow: { title: '', processName: '', pid: 0, hwnd: '0' }, openApps: [] });
r = await getWindowsState({ allowStale: true });
ok('really nothing open is still an empty list', !r.unavailable && r.openApps.length === 0, JSON.stringify(r));

Date.now = realNow;
console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
