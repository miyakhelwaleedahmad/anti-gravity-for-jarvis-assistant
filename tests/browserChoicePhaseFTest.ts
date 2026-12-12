/**
 * tests/browserChoicePhaseFTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase F (owner-approved 2026-12-12): automatic browser choice with Obscura.
 *
 *   A. Obscura is a third browser: named, the task's, or the saved default.
 *      Explicit words always win; follow-ups stay in the task's browser.
 *   B. "Set Obscura as default browser" (only when Obscura is set up; never by
 *      an agent), and an honest status.
 *   C. The planner follows the choice: Obscura's tools when Obscura is the
 *      browser; a site's results on screen ("show me GitHub results for X").
 *   D. Search results on screen in the everyday Chrome: only an address JARVIS
 *      builds; read again separately by Obscura, said as such, never "the
 *      same"; Obscura gets only the address (no cookies, sessions or
 *      credentials); with Obscura as the default, the everyday Chrome is used
 *      and said so; agents keep the old path.
 *   E. What JARVIS says.
 *
 * Owner's PC, 2026-12-12: "in GitHub search Mia Khalifa" was answered from
 * GitHub's servers and nothing was shown; asked to show it, JARVIS brought the
 * GitHub home page forward and said the results "should be on screen".
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const skillsDir = path.resolve(here, '..', 'skills');
const FAKE = path.join(here, 'fixtures', 'fakeObscuraMcp.mjs');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-phase-f-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
const profile = path.join(workspace, 'jarvis-chrome-profile');
const chromeExe = path.join(workspace, 'chrome.exe');
fs.writeFileSync(chromeExe, '');
const obscuraExe = path.join(workspace, 'obscura');
fs.writeFileSync(obscuraExe, '');
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_PROFILE'] = profile;
process.env['JARVIS_CHROME_PATH'] = chromeExe;
delete process.env['JARVIS_CHROME_AUTOSTART'];
delete process.env['JARVIS_CDP_PORT'];
delete process.env['JARVIS_OBSCURA_PATH'];
delete process.env['OBSCURA_STORAGE_DIR'];
process.chdir(workspace);
const settingsFile = path.join(workspace, 'data', 'models', 'model-selection.json');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
async function load<T>(spec: string): Promise<T | undefined> {
  try { return (await import(spec)) as T; } catch (err) { console.error(`  (cannot load ${spec}: ${(err as Error).message.split('\n')[0]})`); return undefined; }
}

// ── The Obscura stand-in ─────────────────────────────────────────────────────
const control = path.join(workspace, 'control.json');
const setControl = (c: Record<string, unknown>) => fs.writeFileSync(control, JSON.stringify(c));
setControl({});
const obscuraLog = (): any[] => {
  try { return fs.readFileSync(`${control}.log`, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)); } catch { return []; }
};
const obscuraCalls = () => obscuraLog().filter((e) => e.type === 'msg' && e.msg.method === 'tools/call').map((e) => e.msg.params as { name: string; arguments: Record<string, unknown> });
const clearObscuraLog = () => fs.rmSync(`${control}.log`, { force: true });

// ── JARVIS's own Chrome: never started unless the request is for it ──────────
const jarvisLaunches: string[][] = [];
const { jarvisChrome } = await import('../control/jarvisChrome.js');
Object.assign((jarvisChrome as unknown as { deps: Record<string, unknown> }).deps, {
  findBinary: () => '/fake/jarvis-chrome',
  startTimeoutMs: 400,
  launch: (_binary: string, args: string[]) => { jarvisLaunches.push(args); return { exitCode: () => null }; },
});

// ── The everyday Chrome: open_app's launch and Phase F's launch are recorded ──
const everydayLaunches: Array<{ cmd: string; args: string[]; opts: Record<string, unknown> }> = [];
const fakeSpawn = ((cmd: string, args: string[], opts: Record<string, unknown>) => {
  everydayLaunches.push({ cmd, args, opts });
  const proc = { on: (event: string, fn: (...a: unknown[]) => void) => { if (event === 'exit') setTimeout(() => fn(0), 5); return proc; }, unref: () => undefined };
  return proc;
}) as any;
const automation = await import('../skills/automation/skill.js');
automation.openAppDeps.platform = () => 'win32';
automation.openAppDeps.spawn = fakeSpawn;
type EverydayModule = typeof import('../control/everydayChrome.js');
const everyday = await load<EverydayModule>('../control/everydayChrome.js');
if (everyday) Object.assign(everyday.everydayChromeDeps, { platform: () => 'win32', spawn: fakeSpawn });

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { beginTrace, endTrace } = await import('../core/traceContext.js');
const { runAsAgent } = await import('../core/agents/agentScope.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { ObscuraSupervisor } = await import('../control/obscura/obscuraSupervisor.js');
const obscuraTools = await import('../core/tools/obscuraBrowserTools.js');
const { desktopReply } = await import('../core/replyText.js');
const everydaySearch = await load<typeof import('../core/everydaySearch.js')>('../core/everydaySearch.js');
(approvalGate as any).requestApproval = async () => true;
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
type ChoiceModule = typeof import('../core/browserChoice.js');
const choice = (await load<ChoiceModule>('../core/browserChoice.js'))!;
const c = choice as any;

const sup = new ObscuraSupervisor({ command: () => ({ command: process.execPath, args: [FAKE, control, 'mcp'] }), callTimeoutMs: 3_000 });
obscuraTools.obscuraToolDeps.supervisor = sup;

async function request<T>(words: string, fn: () => Promise<T>): Promise<T> {
  beginTrace('voice', words);
  try { return await fn(); } finally { endTrace(); }
}
const run = async (tool: string, args: Record<string, unknown>) => {
  const r = await toolRegistryV2.execute(tool, args);
  return { success: r.success, output: r.output ?? '', text: `${r.output ?? ''} ${r.error ?? ''}`.replace(/\s+/g, ' ') };
};
const parse = (s: string): any => { try { return JSON.parse(s); } catch { return {}; } };
const setDefault = (b: string) => c.setDefaultBrowser(b, 'test');
const asAgent = <T>(words: string, fn: () => Promise<T>) =>
  runAsAgent({ agentId: 'a1', taskId: 't1', rootTaskId: 't1', agentPath: 'jarvis>research', source: 'voice', request: words } as any, fn);

const GH_URL = 'https://github.com/search?q=mia%20khalifa&type=repositories';
const LINKS = [
  { text: 'Sign in', href: 'https://github.com/login' },
  { text: 'Features', href: 'https://github.com/features' },
  { text: 'lacleary/mia-not-khalifa', href: 'https://github.com/lacleary/mia-not-khalifa' },
  { text: 'Tyson9311/Mia_Khalifa', href: 'https://github.com/Tyson9311/Mia_Khalifa' },
  { text: 'someone/third-repo', href: 'https://github.com/someone/third-repo' },
  { text: 'someone/fourth-repo', href: 'https://github.com/someone/fourth-repo' },
];
const SAME = /\b(same|identical|exactly what (?:you|your chrome) (?:see|shows))\b/i;

console.log('\n=== Phase F: automatic browser choice ===\n');

try {
  // ── A. Obscura as a third browser ───────────────────────────────────────────
  console.log('--- A. The choice ---');
  for (const [words, want] of [
    ['open wikipedia in obscura', 'obscura'], ['use Obscura to read example.com', 'obscura'], ['open of secure browser', 'obscura'],
    ['open youtube in my chrome', 'everyday'], ['open youtube in jarvis chrome', 'jarvis'],
    ['open it in my chrome and in obscura', undefined], ['open youtube', undefined], ['play an obscure song', undefined],
  ] as Array<[string, string | undefined]>) {
    ok(`A. "${words}" names ${want ?? 'no browser'}`, choice.browserNamedIn(words) === want, String(choice.browserNamedIn(words)));
  }
  ok('A. "obscura" is a browser word', choice.browserFromWord('obscura') === 'obscura' && choice.browserFromWord('Obscura browser') === 'obscura', String(choice.browserFromWord('obscura')));
  ok('A. its name', (choice.BROWSER_NAMES as any).obscura === 'Obscura', String((choice.BROWSER_NAMES as any).obscura));

  fs.mkdirSync(path.dirname(settingsFile), { recursive: true });
  fs.writeFileSync(settingsFile, JSON.stringify({ schemaVersion: 1, selections: { brain: { provider: 'gemini' } }, changes: [{ x: 1 }] }));
  ok('A. Obscura can be saved as the default', setDefault('obscura') === undefined && choice.defaultBrowser() === 'obscura', String(choice.defaultBrowser()));
  const savedFile = JSON.parse(fs.readFileSync(settingsFile, 'utf8'));
  ok('A. …the model choices in the same file are kept', savedFile.selections?.brain?.provider === 'gemini' && savedFile.changes?.length === 1, JSON.stringify(savedFile).slice(0, 160));

  choice.forgetTaskBrowser();
  ok('A. with Obscura as the default, a request naming no browser is for Obscura', (await request('read the page about web browsers', async () => choice.requestBrowser())) === 'obscura');
  ok('A. explicit words win over the default (my Chrome)', (await request('open github in my chrome', async () => choice.requestBrowser())) === 'everyday');
  ok('A. explicit words win over the default (JARVIS Chrome)', (await request('read it in jarvis chrome', async () => choice.requestBrowser())) === 'jarvis');
  setDefault('everyday');
  ok('A. explicit words win over the default (Obscura, default everyday)', (await request('read wikipedia in obscura', async () => choice.requestBrowser())) === 'obscura');

  c.noteObscuraTask?.();
  ok('A. after an Obscura task, a follow-up naming no browser stays in Obscura', (await request('now read the links', async () => choice.requestBrowser())) === 'obscura' && c.currentTaskBrowser?.() === 'obscura', String(c.currentTaskBrowser?.()));
  ok('A. …but explicit words still win', (await request('now open it in my chrome', async () => choice.requestBrowser())) === 'everyday');
  choice.noteTaskBrowser('obscura' as any);
  ok('A. a page open_app showed while Obscura was the default is in the everyday Chrome (its task browser)', c.currentTaskBrowser?.() === 'everyday', String(c.currentTaskBrowser?.()));
  choice.forgetTaskBrowser();
  ok('A. outside a request (a background reader) nothing is chosen', choice.requestBrowser() === undefined);

  setDefault('obscura');
  const obscuraLimit = await request('read this page', async () => choice.jarvisChromeLimit());
  ok('A. a JARVIS-Chrome-only tool with Obscura as the browser: refused, and it says Obscura', !!obscuraLimit && /Obscura/.test(obscuraLimit) && /JARVIS Chrome/.test(obscuraLimit), String(obscuraLimit));
  ok('A. …and JARVIS recognises it as a browser limit (not a tool failure)', !!obscuraLimit && choice.isEverydayChromeLimit(obscuraLimit));
  const pause = parse((await request('pause the video', () => run('youtube_play', { action: 'pause' }))).output);
  ok('A. "pause the video" with Obscura as the default: the limit is said as it is, nothing done in JARVIS Chrome', pause.success === false && String(pause.error ?? '').startsWith('Obscura is the browser for this') && jarvisLaunches.length === 0, JSON.stringify(pause).slice(0, 200));
  setDefault('jarvis');
  ok('A. JARVIS Chrome as the default: JARVIS-Chrome tools still run (unchanged)', (await request('read this page', async () => choice.jarvisChromeLimit())) === undefined);
  setDefault('everyday');
  ok('A. everyday Chrome as the default: the Phase B limit is unchanged', (await request('read this page', async () => choice.jarvisChromeLimit())) === choice.EVERYDAY_CHROME_LIMIT);

  // ── B. The setting ─────────────────────────────────────────────────────────
  console.log('\n--- B. "Set Obscura as default browser" ---');
  const notSetUp = parse((await request('set obscura as default browser', () => run('browser_settings', { action: 'set', browser: 'obscura' }))).output);
  ok('B. Obscura not set up (no JARVIS_OBSCURA_PATH): nothing changed, and it says why', notSetUp.ok === false && notSetUp.changed === false && /JARVIS_OBSCURA_PATH/.test(notSetUp.text ?? '') && choice.defaultBrowser() === 'everyday', JSON.stringify(notSetUp));
  process.env['JARVIS_OBSCURA_PATH'] = obscuraExe;
  const set = parse((await request('set obscura as default browser', () => run('browser_settings', { action: 'set', browser: 'obscura' }))).output);
  ok('B. set: saved, and it survives a re-read of the file', set.ok === true && set.changed === true && choice.defaultBrowser() === 'obscura' && JSON.parse(fs.readFileSync(settingsFile, 'utf8')).browser?.default === 'obscura', JSON.stringify(set));
  ok('B. …and it says what that means: no window, so on-screen pages open in the everyday Chrome', /no window/i.test(set.text ?? '') && /everyday Chrome/.test(set.text ?? ''), set.text);
  const status = parse((await request('which browser is my default', () => run('browser_settings', { action: 'status' }))).output);
  ok('B. status: Obscura, and honestly what it can and cannot do', status.default === 'obscura' && /Obscura/.test(status.text ?? '') && /sign/i.test(status.text ?? '') && /no window/i.test(status.text ?? ''), status.text);
  const agentSet = await asAgent('set my everyday chrome as default browser', () => run('browser_settings', { action: 'set', browser: 'everyday' }));
  ok('B. an agent cannot change it', !agentSet.success && choice.defaultBrowser() === 'obscura', agentSet.text.slice(0, 160));
  const back = parse((await request('set my everyday chrome as default browser', () => run('browser_settings', { action: 'set', browser: 'everyday' }))).output);
  ok('B. back to the everyday Chrome', back.changed === true && choice.defaultBrowser() === 'everyday', JSON.stringify(back).slice(0, 160));

  // ── C. The planner ─────────────────────────────────────────────────────────
  console.log('\n--- C. The planner follows the choice ---');
  const JARVIS_PAGE_TOOLS = ['browser_read_page', 'browser_page_structure', 'browser_navigate', 'browser_click', 'browser_type', 'browser_scroll'];
  choice.forgetTaskBrowser();
  setDefault('obscura');
  for (const words of ['read the wikipedia page about web browsers', 'open example.com and tell me the title', 'what links are on this page']) {
    const offered = selectPlanningToolNames(words);
    ok(`C. default Obscura, "${words}": Obscura offered, JARVIS Chrome's page tools not`, offered.includes('obscura_browse') && offered.includes('obscura_read') && !offered.some((t) => JARVIS_PAGE_TOOLS.includes(t)) && offered.length <= 8, offered.join(', '));
  }
  for (const words of ['read this page in jarvis chrome', "read this page in jarvis's chrome", 'read this page in my chrome']) {
    const offered = selectPlanningToolNames(words);
    ok(`C. default Obscura, but "${words}": Obscura not offered`, !offered.some((t) => t.startsWith('obscura_')), offered.join(', '));
  }
  setDefault('everyday');
  {
    const offered = selectPlanningToolNames('read the wikipedia page about web browsers');
    ok('C. default everyday Chrome: Obscura not offered for the same words (unchanged)', !offered.some((t) => t.startsWith('obscura_')), offered.join(', '));
  }
  c.noteObscuraTask?.();
  {
    const offered = selectPlanningToolNames('now read the links on the page');
    ok('C. after an Obscura task, a follow-up gets Obscura without naming it', offered.includes('obscura_read'), offered.join(', '));
  }
  choice.forgetTaskBrowser();
  for (const words of ['show me github results for mia khalifa', 'open github and search for jarvis assistant', 'search github for mia khalifa and show it on my screen']) {
    const offered = selectPlanningToolNames(words);
    ok(`C. "${words}": the on-screen site search is offered`, offered.includes('site_search'), offered.join(', '));
  }
  {
    const offered = selectPlanningToolNames('search github for jarvis assistant');
    ok('C. "search github for jarvis assistant" (no screen words): GitHub\'s own search, as before', offered.includes('github_search') && !offered.includes('site_search'), offered.join(', '));
  }

  // ── D. Search results on screen in the everyday Chrome ─────────────────────
  console.log('\n--- D. On screen in the everyday Chrome; read separately by Obscura ---');
  setControl({ links: LINKS });
  clearObscuraLog();
  everydayLaunches.length = 0;
  setDefault('everyday');
  const d1 = await request('show me github results for mia khalifa', () => run('site_search', { site: 'github', query: 'mia khalifa' }));
  const r1 = parse(d1.output);
  const launch = everydayLaunches[0];
  ok('D. opened in the everyday Chrome with the address JARVIS built, and nothing else', !!launch && launch.cmd === chromeExe && launch.args.length === 1 && launch.args[0] === GH_URL, JSON.stringify(everydayLaunches));
  ok('D. …no JARVIS profile, no debugging port, not hidden', !!launch && !launch.args.some((a) => /user-data-dir|remote-debugging|profile/.test(a)) && launch.opts?.['shell'] === false && !launch.opts?.['windowsHide'], JSON.stringify(launch?.opts ?? {}));
  ok('D. …JARVIS\'s own Chrome was not started', jarvisLaunches.length === 0, String(jarvisLaunches.length));
  ok('D. the result says where it is shown', d1.success && r1.shown?.browser === 'everyday' && r1.shown?.url === GH_URL, JSON.stringify(r1.shown));
  ok('D. Obscura read the same address separately', r1.obscura?.read === true && obscuraCalls().some((x) => x.name === 'browser_navigate' && x.arguments.url === GH_URL), JSON.stringify(obscuraCalls()));
  ok('D. Obscura was given the address only (no cookies, sessions or credentials)', obscuraCalls().filter((x) => x.name === 'browser_navigate').every((x) => Object.keys(x.arguments).join() === 'url')
    && !obscuraCalls().some((x) => /cookie|storage|session|credential|password/i.test(x.name)), JSON.stringify(obscuraCalls().map((x) => x.name)));
  const startEnv: string[] = obscuraLog().find((e) => e.type === 'start')?.env ?? [];
  ok('D. …and Obscura started with no stored state and none of Chrome\'s data', startEnv.length > 0 && !startEnv.some((k) => /OBSCURA_STORAGE_DIR|COOKIE|CHROME_PROFILE|JARVIS_CHROME/i.test(k)), startEnv.join(','));
  ok('D. the results Obscura named: repositories only, not "Sign in" or "Features"', Array.isArray(r1.obscura?.results) && r1.obscura.results.slice(0, 2).join('|') === 'lacleary/mia-not-khalifa|Tyson9311/Mia_Khalifa' && !r1.obscura.results.includes('Sign in'), JSON.stringify(r1.obscura?.results));
  ok('D. what Obscura read is marked as a separate copy, not signed in', /Obscura/.test(r1.obscura?.note ?? '') && /sign/i.test(r1.obscura?.note ?? '') && /differ/i.test(r1.obscura?.note ?? ''), r1.obscura?.note);
  ok('D. the page\'s words go back marked as untrusted', /^<untrusted_context source="obscura-page">/.test(String(r1.obscura?.page_text ?? '')), String(r1.obscura?.page_text ?? '').slice(0, 120));
  ok('D. the check is honest: JARVIS cannot read the everyday Chrome', r1.check?.status === 'unverifiable' && /everyday Chrome/.test(r1.check?.evidence ?? ''), JSON.stringify(r1.check));
  ok('D. a follow-up stays in the everyday Chrome (the task\'s browser)', c.currentTaskBrowser?.() === 'everyday', String(c.currentTaskBrowser?.()));

  // Obscura as the default: the everyday Chrome, said so.
  everydayLaunches.length = 0;
  setDefault('obscura');
  const d2 = await request('show me github results for mia khalifa', () => run('site_search', { site: 'github', query: 'mia khalifa' }));
  const r2 = parse(d2.output);
  ok('D. default Obscura: the page needs a window, so the everyday Chrome shows it', everydayLaunches.length === 1 && everydayLaunches[0]!.args[0] === GH_URL && r2.shown?.browser === 'everyday', JSON.stringify(everydayLaunches));
  ok('D. …and it says so', /Obscura has no window/.test(r2.windowNote ?? '') && /Obscura has no window/.test(r2.spoken ?? ''), r2.spoken);

  // Explicit words win: JARVIS Chrome.
  everydayLaunches.length = 0;
  const d3 = await request('show me github results for mia khalifa in jarvis chrome', () => run('site_search', { site: 'github', query: 'mia khalifa' }));
  ok('D. "… in jarvis chrome" with Obscura as the default: JARVIS Chrome is used, not the everyday Chrome', everydayLaunches.length === 0 && jarvisLaunches.length > 0, `${everydayLaunches.length} everyday, ${jarvisLaunches.length} JARVIS; ${d3.text.slice(0, 120)}`);
  jarvisLaunches.length = 0;

  // Obscura not set up: shown, not read; said so.
  everydayLaunches.length = 0;
  setDefault('everyday');
  delete process.env['JARVIS_OBSCURA_PATH'];
  obscuraTools.obscuraToolDeps.supervisor = new ObscuraSupervisor();
  const d4 = parse((await request('show me github results for mia khalifa', () => run('site_search', { site: 'github', query: 'mia khalifa' }))).output);
  ok('D. Obscura not set up: still shown in the everyday Chrome', everydayLaunches.length === 1 && d4.shown?.browser === 'everyday', JSON.stringify(d4).slice(0, 200));
  ok('D. …not read, and it says it could not read the results', d4.obscura?.read === false && /could not read|can't read|cannot read/i.test(d4.spoken ?? ''), d4.spoken);
  obscuraTools.obscuraToolDeps.supervisor = sup;
  process.env['JARVIS_OBSCURA_PATH'] = obscuraExe;

  // Obscura too slow for the sandbox's budget: shown, not read, said so, and the call returns in time.
  if (everydaySearch) {
    everydayLaunches.length = 0;
    everydaySearch.everydaySearchDeps.readBackMs = 400;
    setControl({ links: LINKS, tools: { browser_navigate: 'slow:2500' } });
    const t0 = Date.now();
    const slow = parse((await request('show me github results for mia khalifa', () => run('site_search', { site: 'github', query: 'mia khalifa' }))).output);
    const took = Date.now() - t0;
    ok('D. Obscura slower than its limit: the page is still shown in the everyday Chrome', everydayLaunches.length === 1 && slow.success === true, JSON.stringify(slow).slice(0, 160));
    ok('D. …the call returns within the limit, not after Obscura', took < 2_400, `${took} ms`);
    ok('D. …and it says the results could not be read in time', slow.obscura?.read === false && /within/.test(String(slow.obscura?.why)) && /could not read/i.test(slow.spoken ?? ''), slow.spoken);
    everydaySearch.everydaySearchDeps.readBackMs = 14_000;
    setControl({ links: LINKS });
    await sup.stop();
  } else {
    ok('D. core/everydaySearch.ts loads', false);
  }

  // An agent: the old path (no everyday Chrome, no Obscura).
  everydayLaunches.length = 0;
  clearObscuraLog();
  await asAgent('show me github results for mia khalifa', () => run('site_search', { site: 'github', query: 'mia khalifa' }));
  ok('D. an agent: nothing opened in the everyday Chrome and nothing sent to Obscura', everydayLaunches.length === 0 && obscuraCalls().length === 0, `${everydayLaunches.length} launches, ${obscuraCalls().length} Obscura calls`);
  jarvisLaunches.length = 0;

  // Only addresses JARVIS builds.
  const unknown = await request('show me https://evil.example results', () => run('site_search', { site: 'https://evil.example', query: 'x' }));
  ok('D. a site JARVIS has no address for: refused, nothing opened', unknown.success === false && everydayLaunches.length === 0, unknown.text.slice(0, 160));
  if (everyday) {
    for (const bad of ['https://evil.example/', 'http://github.com/search?q=x', 'https://user:pw@github.com/search?q=x', 'https://github.com:8443/search?q=x', 'javascript:alert(1)', 'file:///C:/x']) {
      const r = await everyday.openShownPage(bad, ['github.com']);
      ok(`D. the launcher refuses ${bad}`, r.ok === false && everydayLaunches.length === 0, JSON.stringify(r));
    }
  } else {
    ok('D. control/everydayChrome.ts exists', false);
  }

  // YouTube: results shown; a video cannot be picked in the everyday Chrome.
  everydayLaunches.length = 0;
  setControl({ links: [{ text: 'Sanam Re (Official)', href: 'https://www.youtube.com/watch?v=abc' }] });
  const y1 = parse((await request('search sanam re on youtube', () => run('youtube_search', { query: 'sanam re' }))).output);
  ok('D. YouTube results: shown in the everyday Chrome', everydayLaunches.length === 1 && /^https:\/\/www\.youtube\.com\/results\?search_query=sanam/.test(everydayLaunches[0]!.args[0] ?? '') && y1.shown?.browser === 'everyday', JSON.stringify(everydayLaunches));
  everydayLaunches.length = 0;
  const y2 = parse((await request('play sanam re on youtube', () => run('youtube_search', { query: 'sanam re', open: 'first' }))).output);
  ok('D. "play …" in the everyday Chrome: the results are shown, and it says it cannot pick or play a video there', everydayLaunches.length === 1 && /pick|play/i.test(y2.spoken ?? '') && /can't|cannot/i.test(y2.spoken ?? ''), y2.spoken);

  // An Obscura call makes Obscura the task's browser.
  choice.forgetTaskBrowser();
  setControl({});
  await request('use obscura to open example.com', () => run('obscura_browse', { action: 'navigate', url: 'https://example.com/' }));
  ok('D. after "use obscura to open …", Obscura is the task\'s browser', c.currentTaskBrowser?.() === 'obscura', String(c.currentTaskBrowser?.()));

  // ── E. What JARVIS says ────────────────────────────────────────────────────
  console.log('\n--- E. What JARVIS says ---');
  const spoken = desktopReply('site_search', { site: 'github', query: 'mia khalifa' }, { success: true, output: d1.output } as any);
  ok('E. it says where it opened the page', /opened .+ in your everyday Chrome/.test(spoken) && !/could not do that|can't read or control/.test(spoken), spoken);
  ok('E. it says what Obscura read separately, without your sign-in', /Obscura/.test(spoken) && /sign/i.test(spoken) && /lacleary\/mia-not-khalifa/.test(spoken), spoken);
  ok('E. it says your Chrome may show different results, and never that they are the same', /differ/i.test(spoken) && !SAME.test(spoken), spoken);
  ok('E. the reply the tool carries is the same sentence (used when no other reply model runs)', r1.message === spoken, `${r1.message} | ${spoken}`);
  ok('E. short enough to be spoken', spoken.length <= 400, `${spoken.length} characters`);
  const spoken2 = desktopReply('site_search', { site: 'github', query: 'mia khalifa' }, { success: true, output: d2.output } as any);
  ok('E. with Obscura as the default, the reply starts with why the everyday Chrome was used', /^Obscura has no window/.test(spoken2), spoken2);
} catch (err) {
  ok('test ran without an exception', false, err instanceof Error ? err.stack ?? err.message : String(err));
}

try { await sup.stop(); } catch { /* best effort */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
