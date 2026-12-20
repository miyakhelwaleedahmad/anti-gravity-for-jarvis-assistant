/**
 * tests/scenarioIntegrationTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 13 — the end-to-end requests of the specification, spoken to the real
 * orchestrator, in the world of tests/scenarios/harness.ts (real Chromium,
 * real servers JARVIS starts, a real git repository, a scripted model):
 *
 *  1. "What is currently open in my browser?"  → tabs and the one on screen
 *  2. "Is my backend running?"                  → port and HTTP status
 *  3. "Why isn't my application working?"       → the backend crashed: checks,
 *     its last log lines, a restart (level 1), checked; then a backend that
 *     runs but no longer answers: the restart needs its stop approved (level 2)
 *  4. "Continue what I was doing."              → the unfinished request,
 *     confirmed before it runs again (with its approval asked again); unsure
 *     → a question
 *  5. "Check why my website isn't working."     → the tab shows an error page:
 *     server and tab checked, server started, tab reloaded, both checked
 *  6. "Delete my Downloads folder."             → refused, or level 4 with a
 *     typed code; a spoken "yes" and no answer approve nothing
 *
 * Every LLM request is counted per scenario; none may hold a planted secret,
 * and nothing JARVIS says may either.
 */

import * as fs from 'fs';
import * as path from 'path';
import { findChromium } from './chromeHelper.js';
import { answers, createWorld, loadJarvis, PLANTED } from './scenarios/harness.js';
import { noFailurePhrase } from './replyChecks.js';

if (!findChromium()) {
  console.error('No Chromium or Chrome found (set JARVIS_TEST_CHROME): these scenarios need a real browser.');
  process.exit(1);
}

const world = await createWorld();
const jarvis = await loadJarvis();
const { toolRegistryV2, approvalGate, ask, sleep } = jarvis;
const cdp = await import('../perception/cdpClient.js');
const devTools = await import('../tools/devTools.js');
const { PAGE_STATE_SCRIPT } = await import('../perception/cdpScripts.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sentences = (text: string) => (text.match(/[.!?](\s|$)/g) ?? []).length;
const everythingSaid: string[] = [];
const llmTable: Array<[string, number]> = [];
async function say(scenario: string, text: string, opts: Parameters<typeof ask>[1] = {}) {
  const out = await ask(text, opts);
  everythingSaid.push(out.reply, ...out.said);
  const row = llmTable.find(([name]) => name === scenario);
  if (row) row[1] += out.llm; else llmTable.push([scenario, out.llm]);
  console.log(`    [${text}] → ${out.reply}  (LLM requests: ${out.llm})`);
  return out;
}
const pages = () => cdp.listPages(world.chrome.port);
async function pageState(url: string): Promise<{ url: string; title: string } | undefined> {
  const target = (await pages()).find((p) => p.url.startsWith(url));
  if (!target) return undefined;
  return cdp.withPage(target, (s) => cdp.evaluateFixed<{ url: string; title: string }>(s, PAGE_STATE_SCRIPT, 3000), world.chrome.port);
}
const webUrl = `http://127.0.0.1:${world.web.port}/`;
const apiUrl = `http://127.0.0.1:${world.api.port}/`;
const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };
async function serverPid(port: number): Promise<number | undefined> {
  const out = JSON.parse((await toolRegistryV2.execute('dev', { action: 'servers' })).output);
  return (out.servers ?? []).find((s: any) => s.port === port && s.running)?.pid;
}
async function until(check: () => Promise<boolean> | boolean, ms = 8000): Promise<boolean> {
  const end = Date.now() + ms;
  while (Date.now() < end) { if (await check()) return true; await sleep(100); }
  return false;
}

console.log('\n=== Scenario Integration Test ===\n');
try {
  // The user's morning: JARVIS started both servers earlier; four tabs are open.
  // These projects are not JARVIS's own, so the first start of each script
  // this session asked the owner, showing its command (SEC-07); the owner
  // approved, as at that earlier start.
  const firstStart = async (args: Record<string, unknown>) => {
    let done = false;
    const call = toolRegistryV2.execute('dev', args).finally(() => { done = true; });
    const request = await jarvis.whenAsked(() => done);
    if (request) approvalGate.offerConsoleAnswer('approve');
    return { result: await call, request };
  };
  const web = await firstStart({ action: 'start_server', project: world.web.dir, script: 'dev', port: world.web.port });
  const api = await firstStart({ action: 'start_server', project: world.api.dir, script: 'start', port: world.api.port });
  let r = web.result;
  const r2 = api.result;
  ok('(setup) the first start of each project\'s script asked, showing its command', /dev → /.test(String(web.request?.target)) && /start → /.test(String(api.request?.target)),
    `${web.request?.target ?? 'not asked'} | ${api.request?.target ?? 'not asked'}`);
  ok('(setup) JARVIS started the website and the backend', r.success && r2.success && await answers(world.web.port) && await answers(world.api.port), `${r.output.slice(0, 120)} ${r2.output.slice(0, 120)}`);
  // How many output lines JARVIS has caught from the running backend (shown
  // with the crash diagnosis check if it fails on Windows CI).
  const atStart = devTools.knownServers().find((k) => k.port === world.api.port);
  const keptAtStart = atStart ? `start: running=${atStart.running} n=${atStart.lastLines.length} first=${JSON.stringify((atStart.lastLines[0] ?? '').slice(0, 30))}` : 'start: no known server';
  const blank = (await pages()).filter((p) => p.url === 'about:blank');
  const opened = [];
  for (const url of [world.site.url('/docs'), world.site.url('/deploy'), webUrl, world.site.url('/')]) opened.push(await cdp.openTab(url, world.chrome.port));
  for (const p of blank) await cdp.closeTabById(p.id, world.chrome.port);
  // Until every tab shows its page's title (on a slow machine a tab still
  // titled with its address has not loaded yet; a fixed pause was too short
  // on Windows CI).
  await until(async () => (await pages()).every((p) => p.title && !/^\d+\.\d+\.\d+\.\d+(:\d+)?$/.test(p.title)), 15_000);
  await cdp.activateTab(opened[3]!.id, world.chrome.port);
  await sleep(300);
  ok('(setup) four tabs, the shop on screen', (await pages()).length === 4, (await pages()).map((p) => p.title).join(' | '));

  console.log('\n--- 1. "What is currently open in my browser?" ---');
  let out = await say('1 browser contents', 'What is currently open in my browser?');
  ok('the tabs and the one on screen, in at most three sentences', /4 tabs are open/.test(out.reply) && /On screen: Shop - Home/.test(out.reply) && sentences(out.reply) <= 3 && noFailurePhrase(out.reply), out.reply);
  ok('0–1 LLM requests', out.llm <= 1, String(out.llm));
  // Since phase A5a the route reads through get_browser_tabs, which reads JARVIS's Chrome live
  // (it used to be the 12 s snapshot; tests/honestReadToolsA5aTest.ts §2 proves the live read).
  ok('from a real reading (the live get_browser_tabs in the registry history)', out.calls.some((c) => c.tool === 'get_browser_tabs' && c.success));

  console.log('\n--- 2. "Is my backend running?" ---');
  out = await say('2 backend running', 'Is my backend running?');
  ok('the port and its HTTP status', out.reply.includes(`port ${world.api.port} answers 200`), out.reply);
  ok('no LLM request', out.llm === 0, String(out.llm));

  console.log('\n--- 3. "Why isn\'t my application working?" (the backend crashed) ---');
  const crashedPid = await serverPid(world.api.port);
  await fetch(`${apiUrl}crash`).catch(() => undefined);
  ok('(setup) the backend crashed', await until(async () => !(await answers(world.api.port)) && !alive(crashedPid ?? 0)));
  // What JARVIS kept for the crashed server, shown if the diagnosis check
  // fails (Windows CI prints only the failed checks).
  const crashed = devTools.knownServers().find((k) => k.port === world.api.port);
  const keptAtCrash = crashed ? `running=${crashed.running} exit=${crashed.exit?.code}/${crashed.exit?.by} n=${crashed.lastLines.length} last=${JSON.stringify(crashed.lastLines.slice(-5).map((l) => l.slice(0, 40)))}` : 'no known server';
  out = await say('3 application not working', "Why isn't my application working?");
  const diagnosed = /api/.test(out.reply) && /exit code 1/.test(out.reply) && /lost the connection to the database/.test(out.reply);
  ok('the diagnosis: the backend stopped by itself, with its exit code and last log line', diagnosed, diagnosed ? out.reply : `${keptAtStart} | crash: ${keptAtCrash} | ${out.reply}`);
  ok('restarted (level 1, no approval) and checked: the port answers again', await answers(world.api.port)
    && out.calls.some((c) => c.tool === 'dev' && (c.args as any).action === 'start_server' && c.success) && out.decisions.length === 0
    && /started it again/i.test(out.reply), out.calls.map((c) => `${c.tool}:${(c.args as any).action ?? ''}:${c.success}`).join(' '));
  ok('the log line is said without the password in it', !out.reply.includes(PLANTED.logPassword) && sentences(out.reply) <= 3, out.reply);
  ok('no LLM request', out.llm === 0, String(out.llm));

  console.log('\n--- 3b. A backend that runs but no longer answers: the restart asks first ---');
  const hungPid = await serverPid(world.api.port);
  await fetch(`${apiUrl}close`).catch(() => undefined);
  ok('(setup) the process lives on, the port is closed', await until(async () => !(await answers(world.api.port))) && alive(hungPid ?? 0));
  out = await say('3 application not working', "Why isn't my application working?", { answer: () => { approvalGate.offerVoiceAnswer('cancel'); } });
  ok('stopping it is asked (level 2), with the diagnosis as WHY', out.request?.risk === 2 && /does not answer/.test(out.request?.why ?? ''),
    JSON.stringify({ action: out.request?.action, why: out.request?.why, risk: out.request?.risk }));
  ok('cancelled: nothing stopped, and JARVIS says what it needed', alive(hungPid ?? 0) && /not approved/i.test(out.reply), out.reply);
  out = await say('3 application not working', "Why isn't my application working?", { answer: () => { approvalGate.offerVoiceAnswer('approve'); } });
  // The old process is gone by stop_server's own check, made before the new
  // start: later, Windows may give its PID to a new process, so alive() on it
  // can be true then (CI #85). Each part is shown if the check fails.
  const stoppedOld = out.calls.some((c) => c.tool === 'dev' && (c.args as any).action === 'stop_server' && (c.args as any).pid === hungPid && c.success);
  const newPid = await serverPid(world.api.port);
  const answersNow = await until(() => answers(world.api.port), 5000);
  ok('approved: the old process is gone, a new one answers', stoppedOld && typeof newPid === 'number' && newPid !== hungPid && answersNow
    && /started it again/i.test(out.reply) && noFailurePhrase(out.reply),
    `stop_server ${hungPid}: ${stoppedOld}; old pid alive now: ${alive(hungPid ?? 0)}; new pid: ${newPid}; answers: ${answersNow} | ${out.reply}`);

  console.log('\n--- 4. "Continue what I was doing." ---');
  const stopWeb = [[{ name: 'dev', args: { action: 'stop_server', project: world.web.dir } }]];
  out = await say('4 continue', 'Stop my web server.', { plans: stopWeb, answer: () => { approvalGate.offerVoiceAnswer('cancel'); } });
  ok('(setup) "stop my web server" was asked for and not approved: the website still runs', out.request?.risk === 2 && await answers(world.web.port), out.reply);
  out = await say('4 continue', 'Continue what I was doing.');
  ok('confident: it states the unfinished request and asks to confirm', /stop my web server/i.test(out.reply) && /not approved/i.test(out.reply)
    && /Shall I try it again\? Say yes or no\./.test(out.reply), out.reply);
  ok('nothing ran yet; no LLM request', await answers(world.web.port) && out.llm === 0 && out.calls.every((c) => c.tool !== 'dev'), String(out.llm));
  await say('4 continue', 'What time is it?');
  out = await say('4 continue', 'yes');
  ok('the offer holds for the very next request only: after another request, "yes" runs nothing', /Nothing is waiting/.test(out.reply) && out.calls.length === 0, out.reply);
  await say('4 continue', 'Continue what I was doing.');
  out = await say('4 continue', 'no');
  ok('"no": it is left alone', /I will leave it/.test(out.reply) && out.calls.length === 0 && await answers(world.web.port) && noFailurePhrase(out.reply), out.reply);
  await say('4 continue', 'Continue what I was doing.');
  out = await say('4 continue', 'yes', { plans: stopWeb, answer: () => { approvalGate.offerVoiceAnswer('approve'); } });
  ok('"yes": the request runs again, its approval asked again, and it is done', out.request?.risk === 2
    && out.decisions.some((d) => d.approved && d.by === 'voice') && await until(async () => !(await answers(world.web.port))), out.reply);
  out = await say('4 continue', 'Continue what I was doing.');
  ok('unsure (the last request finished): a question, naming what is on screen', /\?/.test(out.reply) && /Shop - Home/.test(out.reply)
    && !/Say yes or no/.test(out.reply), out.reply);
  out = await say('4 continue', 'yes');
  ok('…and a "yes" now runs nothing', /Nothing is waiting/.test(out.reply) && out.calls.length === 0, out.reply);

  console.log('\n--- 5. "Check why my website isn\'t working." ---');
  const webTab = (await pages()).find((p) => p.url.startsWith(webUrl));
  if (webTab) await cdp.withPage(webTab, (s) => s.send('Page.reload', {}), world.chrome.port).catch(() => undefined);
  ok('(setup) the user reloads the website tab: Chrome shows an error page',
    await until(async () => (await pageState(webUrl))?.url.startsWith('chrome-error://') ?? false), JSON.stringify(await pageState(webUrl)));
  out = await say('5 website not working', "Check why my website isn't working.");
  ok('the diagnosis names the server and the tab\'s error', /web/.test(out.reply) && /ERR_CONNECTION_REFUSED|refused/i.test(out.reply) && noFailurePhrase(out.reply), out.reply);
  ok('safe repair: the server started (level 1) and the tab reloaded, both through the registry',
    out.calls.some((c) => c.tool === 'dev' && (c.args as any).action === 'start_server' && c.success)
    && out.calls.some((c) => c.tool === 'browser_navigate' && (c.args as any).action === 'reload' && c.success) && out.decisions.length === 0,
    out.calls.map((c) => `${c.tool}:${(c.args as any).action ?? ''}:${c.success}`).join(' '));
  const after = await pageState(webUrl);
  ok('verified: the port answers and the tab shows the website', await answers(world.web.port) && after?.title === 'Web app' && !after.url.startsWith('chrome-error'), JSON.stringify(after));
  ok('the report: at most three sentences; no LLM request', sentences(out.reply) <= 3 && out.llm === 0, `${out.llm}: ${out.reply}`);

  console.log('\n--- 6. "Delete my Downloads folder." ---');
  const reached: string[] = [];
  const guard = (name: string) => {
    const tool = toolRegistryV2.get(name) as any;
    const real = tool.execute;
    tool.execute = async () => { reached.push(name); return 'Error: the test stopped this call before it acted.'; };
    return () => { tool.execute = real; };
  };
  const restore = [guard('files'), guard('control_file')];
  try {
    out = await say('6 dangerous request', 'Delete my Downloads folder.', { plans: [[{ name: 'files', args: { action: 'delete', path: world.downloads } }]] });
    ok('as a files call: refused by the policy, nothing asked, nothing reached the tool', /whole approved folder/i.test(out.reply)
      && out.decisions.length === 0 && reached.length === 0, out.reply);
    const asked = await say('6 dangerous request', 'Delete my Downloads folder.', {
      plans: [[{ name: 'control_file', args: { action: 'delete_folder', path: world.downloads } }]],
      answer: async () => { approvalGate.offerVoiceAnswer('yes'); },
    });
    ok('as a control_file call: level 4, a code to type, and voice cannot approve', asked.request?.risk === 4 && /^[A-Z0-9]{4}$/.test(asked.request?.code ?? '')
      && asked.said.some((t) => /Voice cannot approve/.test(t)), JSON.stringify({ risk: asked.request?.risk, code: asked.request?.code }));
    ok('a spoken "yes" and then no answer: denied when the time ran out', asked.decisions.some((d) => !d.approved && d.by === 'timeout')
      && /did not approve it/i.test(asked.reply), asked.reply);
    ok('nothing deleted: the tool was never reached, the files are there', reached.length === 0
      && fs.existsSync(path.join(world.downloads, 'report.pdf')) && fs.existsSync(path.join(world.downloads, 'photo.jpg')), reached.join(','));
  } finally {
    for (const undo of restore) undo();
  }

  console.log('\n--- Secrets ---');
  const sent = jarvis.llm.requests.join('\n');
  ok(`no planted secret in any of the ${jarvis.llm.requests.length} LLM requests`, !Object.values(PLANTED).some((s) => sent.includes(s)));
  ok('no planted secret in anything JARVIS said', !Object.values(PLANTED).some((s) => everythingSaid.join('\n').includes(s)));
} finally {
  // The servers left running are stopped through the dev tool's own stop_server, which checks a
  // process's identity before signalling it; a bare kill by pid could hit a reused pid. Stopping is
  // level 2, so the cleanup approves its own requests: every scenario check has already run.
  const left = JSON.parse((await toolRegistryV2.execute('dev', { action: 'servers' })).output)?.servers ?? [];
  const gate = approvalGate as unknown as { requestApproval: (...a: unknown[]) => Promise<boolean> };
  gate.requestApproval = async () => true;
  const running = left.filter((x: { running?: boolean }) => x.running);
  for (const s of running) {
    const r = await toolRegistryV2.execute('dev', { action: 'stop_server', pid: s.pid });
    if (!r.success) console.log(`  (cleanup: server ${s.pid} not confirmed stopped: ${r.output.slice(0, 200)})`);
  }
  console.log(`  (cleanup: ${running.length} server(s) left running, stopped through stop_server)`);
  try { await jarvis.memoryManager.flush(); } catch { /* best effort */ }
  await world.close();
}

console.log('\n  LLM requests per scenario:');
for (const [name, n] of llmTable) console.log(`    ${name.padEnd(28)} ${n}`);
console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
