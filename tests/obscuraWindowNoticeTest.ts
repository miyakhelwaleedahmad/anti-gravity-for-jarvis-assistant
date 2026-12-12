/**
 * tests/obscuraWindowNoticeTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase F, owner's requirement (2026-12-12): whenever JARVIS uses the everyday
 * Chrome because a task needs a window and Obscura (which has none) is the
 * browser, it says so. "Open YouTube" with Obscura as the default opened the
 * everyday Chrome without a word about why.
 *
 *   1. The fast route ("open youtube"): a launch that worked starts the reply
 *      with "Obscura has no window, so I used your everyday Chrome."
 *   2. The AI-planned route (the model calls open_app): the same.
 *   3. Never before the launch, never for a launch that failed, never when the
 *      everyday Chrome or JARVIS Chrome is the browser (by default or by name),
 *      never for an app that is not a web page, never left over for a later
 *      request.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-window-notice-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
const chromeExe = path.join(workspace, 'chrome.exe');
fs.writeFileSync(chromeExe, '');
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_PATH'] = chromeExe;
process.env['JARVIS_CHROME_PROFILE'] = path.join(workspace, 'no-chrome-profile');
process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
delete process.env['JARVIS_CDP_PORT'];
delete process.env['JARVIS_OBSCURA_PATH'];
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ── Launches are recorded; each says how many things had been spoken by then ──
const spoken: string[] = [];
const launches: Array<{ cmd: string; args: string[]; spokenBefore: number }> = [];
let exitCode = 0;
const skill = await import('../skills/automation/skill.js');
skill.openAppDeps.platform = () => 'win32';
skill.openAppDeps.spawn = ((cmd: string, args: string[]) => {
  launches.push({ cmd, args, spokenBefore: spoken.length });
  const code = exitCode;
  const proc = { on: (event: string, fn: (...a: unknown[]) => void) => { if (event === 'exit') setTimeout(() => fn(code), 5); return proc; }, unref: () => undefined };
  return proc;
}) as any;
const { jarvisChrome } = await import('../control/jarvisChrome.js');
const jarvisLaunches: string[][] = [];
Object.assign((jarvisChrome as unknown as { deps: Record<string, unknown> }).deps, {
  findBinary: () => '/fake/jarvis-chrome', startTimeoutMs: 300,
  launch: (_b: string, args: string[]) => { jarvisLaunches.push(args); return { exitCode: () => null }; },
});

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { orchestrator } = await import('../core/orchestrator.js');
{ const { worldState } = await import('../core/worldState.js'); (worldState as any).refresh = async () => {}; }
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { agentStateMachine } = await import('../core/agentStateMachine.js');
const choice = await import('../core/browserChoice.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

let script: Array<{ name: string; args: Record<string, unknown> }> = [];
modelRouter.chat = async (req: any) => {
  if (req.tools && script.length) {
    const calls = script;
    script = [];
    return { content: '', tool_calls: calls.map((c, i) => ({ id: `call_${i}`, type: 'function', function: { name: c.name, arguments: JSON.stringify(c.args) } })) } as any;
  }
  return { content: 'The model answered, sir.' } as any;
};
modelRouter.streamChat = async function* () { yield 'The model answered, sir.'; } as any;
installFakeTts(orchestrator, (await import('../bridge/nodeBridge.js')).nodeBridge, 5, spoken, true);

/** One request; what was spoken (joined), and the launches it made. */
async function say(input: string, opts: { calls?: typeof script; code?: number } = {}) {
  spoken.length = 0;
  launches.length = 0;
  jarvisLaunches.length = 0;
  exitCode = opts.code ?? 0;
  script = opts.calls ?? [];
  agentStateMachine.reset();
  await orchestrator.process(input, 'cli').catch((e: Error) => spoken.push(`THROWN: ${e.message}`));
  await sleep(250);
  return { said: spoken.join(' | '), utterances: [...spoken], launches: [...launches] };
}
const NOTICE = 'Obscura has no window, so I used your everyday Chrome.';
const count = (s: string) => s.split(NOTICE).length - 1;
const youtubeLaunch = (l: typeof launches) => l.length === 1 && l[0]!.cmd === chromeExe && /youtube\.com/.test(l[0]!.args.join(' '));
const noticeAfterLaunch = (r: Awaited<ReturnType<typeof say>>) => {
  const at = r.utterances.findIndex((u) => u.includes(NOTICE));
  return at >= 0 && r.launches.length > 0 && at >= r.launches[0]!.spokenBefore;
};
const OPEN_APP = [{ name: 'open_app', args: { target: 'youtube' } }];

try {
  // ── 1. The fast route ───────────────────────────────────────────────────────
  console.log('--- 1. Fast route: "open youtube" ---');
  choice.setDefaultBrowser('obscura', 'test');
  let r = await say('open youtube');
  ok('1. default Obscura, launch worked: opened in the everyday Chrome', youtubeLaunch(r.launches), JSON.stringify(r.launches));
  ok('1. …and the reply starts with why', r.utterances.length > 0 && r.utterances[r.utterances.length - 1]!.startsWith(NOTICE), r.said);
  ok('1. …said once', count(r.said) === 1, r.said);
  ok('1. …and only after the launch', noticeAfterLaunch(r), `${JSON.stringify(r.utterances)} launch after ${r.launches[0]?.spokenBefore} utterance(s)`);
  ok('1. …JARVIS Chrome not started', jarvisLaunches.length === 0, String(jarvisLaunches.length));

  r = await say('open youtube', { code: 1 });
  ok('1. default Obscura, launch failed: no notice at any point', count(r.said) === 0 && r.said.length > 0 && !/^Opening/.test(r.said), r.said);


  choice.setDefaultBrowser('everyday', 'test');
  r = await say('open youtube');
  ok('1. default everyday Chrome: opened there, no notice', youtubeLaunch(r.launches) && count(r.said) === 0, r.said);

  choice.setDefaultBrowser('jarvis', 'test');
  r = await say('open youtube');
  ok('1. default JARVIS Chrome: the everyday Chrome not used, no notice', r.launches.length === 0 && count(r.said) === 0, `${r.said} | ${r.launches.length} everyday launches`);

  // ── 2. The AI-planned route ─────────────────────────────────────────────────
  console.log('\n--- 2. AI-planned route: the model calls open_app ---');
  choice.setDefaultBrowser('obscura', 'test');
  r = await say('bring youtube up for me', { calls: OPEN_APP });
  ok('2. default Obscura, launch worked: opened in the everyday Chrome', youtubeLaunch(r.launches), JSON.stringify(r.launches));
  ok('2. …the reply starts with why, once, after the launch', r.utterances.length > 0 && r.utterances[r.utterances.length - 1]!.startsWith(NOTICE) && count(r.said) === 1 && noticeAfterLaunch(r), r.said);

  r = await say('bring youtube up for me', { calls: OPEN_APP, code: 1 });
  ok('2. default Obscura, launch failed: no notice at any point', count(r.said) === 0 && r.said.length > 0, r.said);

  r = await say('open youtube in my chrome', { calls: OPEN_APP });
  ok('2. "open youtube in my chrome" with Obscura as the default: everyday Chrome named, no notice', youtubeLaunch(r.launches) && count(r.said) === 0, r.said);

  choice.setDefaultBrowser('everyday', 'test');
  r = await say('bring youtube up for me', { calls: OPEN_APP });
  ok('2. default everyday Chrome: no notice', youtubeLaunch(r.launches) && count(r.said) === 0, r.said);

  choice.setDefaultBrowser('jarvis', 'test');
  r = await say('bring youtube up for me', { calls: OPEN_APP });
  ok('2. default JARVIS Chrome: no notice', r.launches.length === 0 && count(r.said) === 0, r.said);

  // ── 3. Never left over ──────────────────────────────────────────────────────
  console.log('\n--- 3. Never left over for a later request ---');
  choice.setDefaultBrowser('obscura', 'test');
  await say('bring youtube up for me', { calls: OPEN_APP, code: 1 });
  r = await say('open notepad');
  ok('3. after a failed launch, "open notepad" (not a web page): no notice', count(r.said) === 0, r.said);
  r = await say('open youtube');
  ok('3. the next "open youtube" with Obscura as the default: one notice, its own', count(r.said) === 1, r.said);
  r = await say('open notepad');
  ok('3. then "open notepad": no notice', count(r.said) === 0, r.said);
  choice.setDefaultBrowser('everyday', 'test');
  r = await say('open youtube');
  ok('3. then default everyday Chrome, "open youtube": no notice', count(r.said) === 0, r.said);

  // The helper on its own.
  choice.forgetTaskBrowser();
  const take = (choice as any).openAppWindowNotice as ((success: boolean, output: string) => string | undefined) | undefined;
  ok('3. browserChoice gives the notice once', typeof take === 'function');
  if (take) {
    choice.noteTaskBrowser('obscura');
    const everydayOk = JSON.stringify({ success: true, method: 'everyday-chrome', target: 'youtube' });
    ok('3. after open_app chose the everyday Chrome for Obscura: the notice', take(true, everydayOk) === NOTICE);
    ok('3. …only once', take(true, everydayOk) === undefined);
    choice.noteTaskBrowser('obscura');
    ok('3. a failed launch: none (and it is used up)', take(false, everydayOk) === undefined && take(true, everydayOk) === undefined);
    choice.noteTaskBrowser('obscura');
    ok('3. a dry run: none', take(true, JSON.stringify({ success: true, dryRun: true, method: 'everyday-chrome' })) === undefined);
    choice.noteTaskBrowser('obscura');
    ok('3. JARVIS Chrome\'s launch: none', take(true, JSON.stringify({ success: true, method: 'jarvis-chrome' })) === undefined);
    choice.noteTaskBrowser('everyday');
    ok('3. the everyday Chrome chosen for itself: none', take(true, everydayOk) === undefined);
  }
} catch (err) {
  ok('test ran without an exception', false, err instanceof Error ? err.stack ?? err.message : String(err));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
