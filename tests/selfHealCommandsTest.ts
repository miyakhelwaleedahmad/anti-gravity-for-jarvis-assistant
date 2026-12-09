/**
 * tests/selfHealCommandsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 4 step 3 (owner-approved 2026-12-08): the self-healing commands in
 * CMD and by voice, the mode switches, and manual healing that investigates
 * before it repairs.
 *
 *   1. one parser (core/selfHealCommands.ts) for typed and spoken text:
 *      `self-heal status|now|issues [id]|history|idle on|off|conversation
 *      on|off` (also "self heal", and "selfheal" as the voice input has it),
 *      plus plain phrasings ("turn off idle healing", "show your pending
 *      issues", "show your repair history"). The existing spoken routes
 *      ("heal yourself now", "self healing", "repair report", "what are your
 *      open issues") are left to the orchestrator.
 *   2. idle and conversation healing are OFF by default; switching them is
 *      saved in data/repairs/self-heal-settings.json; a broken file means
 *      off; detection and recording are always on and cannot be switched off;
 *      by voice a switch counts only when said with "Jarvis" (not from the
 *      follow-up window); a switched-on mode says what it does, and that it
 *      does not act while the scheduler is not running (step 4)
 *   3. `self-heal issues` / `issues <id>` / `history` / `status` show the
 *      issue store and the repair runs (no other store), as plain data a
 *      future UI can use
 *   4. `self-heal now` works with both modes off: it reads the pending
 *      errors, searches the owner's Obsidian notes (read only: a note is
 *      never changed), relates the errors, states possible causes with
 *      confidence, reviews earlier attempts, then runs the existing repair
 *      (one restart, as before) and reports what was fixed and what remains;
 *      the investigation is saved on each issue
 *   5. "heal yourself" (self_repair) does the same investigation; its reply is
 *      as before
 *   6. jarvis.ts sends typed and spoken text through the parser before the
 *      orchestrator, with the follow-up label for voice
 *
 * Stand-in store, runner restarts and vault; no process, model or network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-self-heal-commands-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
delete process.env['JARVIS_REPAIR_RECURRENCE_LIMIT'];

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const { IssueStore } = await import('../core/issueStore.js');
const { HealthLedger } = await import('../monitoring/healthLedger.js');
const { RepairRunner } = await import('../core/repairRun.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let cmds: typeof import('../core/selfHealCommands.js') | undefined;
let svc: typeof import('../core/selfHealService.js') | undefined;
try { cmds = await import('../core/selfHealCommands.js'); } catch (err) { ok('(setup) core/selfHealCommands.ts exists', false, (err as Error).message.slice(0, 100)); }
try { svc = await import('../core/selfHealService.js'); } catch (err) { ok('(setup) core/selfHealService.ts exists', false, (err as Error).message.slice(0, 100)); }

let caseN = 0;
function world(notes?: (q: string) => { searched: boolean; reason?: string; hits: { path: string; title: string }[] }) {
  const dir = path.join(root, `case-${++caseN}`);
  const store = new IssueStore(dir);
  const ledger = new HealthLedger();
  store.attachLedger(ledger);
  const restarts: string[] = [];
  const runner = new RepairRunner({
    store, ledger, dir: path.join(dir, 'runs'),
    restart: async (l) => { restarts.push(l); return { ok: true, reason: `${l} restarted` }; },
    connected: () => true,
    speakProbe: () => {},
    notify: () => {},
    timing: { pollMs: 5, reconnectMs: 200, probeMs: 200 },
  });
  const service = new svc!.SelfHealService({ store, runner, dir, ...(notes ? { notes } : {}) });
  return { dir, store, ledger, runner, restarts, service };
}

if (cmds && svc) {
  const { parseSelfHealCommand, handleSelfHealCommand } = cmds;

  console.log('\n=== 1. One parser for typed and spoken text ===\n');
  const want: [string, string][] = [
    ['self-heal status', 'status'], ['self heal status', 'status'], ['selfheal status', 'status'], ['SELF-HEAL STATUS', 'status'],
    ['self-heal now', 'now'], ['selfheal now', 'now'],
    ['self-heal issues', 'issues'], ['self-heal issues iss-0123456789ab', 'issues:iss-0123456789ab'],
    ['self-heal history', 'history'],
    ['self-heal idle on', 'mode:idle:on'], ['self-heal idle off', 'mode:idle:off'],
    ['self-heal conversation on', 'mode:conversation:on'], ['self-heal conversation off', 'mode:conversation:off'],
    ['self-heal', 'help'], ['self-heal sideways', 'help'],
    ['turn on idle healing', 'mode:idle:on'], ['turn idle healing off', 'mode:idle:off'], ['enable idle self healing', 'mode:idle:on'],
    ['disable conversation healing', 'mode:conversation:off'], ['switch off during conversation healing', 'mode:conversation:off'],
    ['Jarvis, turn off idle healing.', 'mode:idle:off'], ['please turn on conversation healing', 'mode:conversation:on'],
    ['show your pending issues', 'issues'], ['show me your pending issues', 'issues'],
    ['show your repair history', 'history'], ['show repair history', 'history'],
    ['show your self heal status', 'status'],
    ['self-heal detection off', 'always-on'], ['turn off error recording', 'always-on'],
  ];
  const key = (c: any) => c ? `${c.kind}${c.kind === 'mode' ? `:${c.mode}:${c.on ? 'on' : 'off'}` : c.kind === 'issues' && c.id ? `:${c.id}` : ''}` : 'none';
  const wrong = want.filter(([t, k]) => key(parseSelfHealCommand(t)) !== k).map(([t, k]) => `${t} → ${key(parseSelfHealCommand(t))} (want ${k})`);
  ok('1. the commands and plain phrasings are understood', wrong.length === 0, JSON.stringify(wrong));
  const leave = ['heal yourself now', 'heal yourself', 'jarvis heal yourself now', 'self healing', 'self healing status', 'repair report',
    'what are your open issues', 'show pending issues', 'turn on the lights', 'show my calendar', 'what is the history of Peshawar', 'idle', 'status', 'history'];
  const taken = leave.filter((t) => parseSelfHealCommand(t) !== undefined);
  ok('1. the existing routes and everything else are left alone', taken.length === 0, JSON.stringify(taken));

  console.log('\n=== 2. The mode switches ===\n');
  {
    const w = world();
    const s0 = w.service.status();
    ok('2. idle and conversation healing are off by default', s0.idle === false && s0.conversation === false, JSON.stringify(s0));
    ok('2. detection and recording are always on', s0.detection === 'always on' && s0.recording === 'always on');
    const st = handleSelfHealCommand('self-heal status', { source: 'cli', viaWake: true }, w.service)!;
    ok('2. `self-heal status` says so', /detection: on \(always\)/i.test(st.text) && /recording: on \(always\)/i.test(st.text) && /idle healing: off/i.test(st.text) && /conversation healing: off/i.test(st.text), st.text);

    const on = handleSelfHealCommand('self-heal idle on', { source: 'cli', viaWake: true }, w.service)!;
    const saved = JSON.parse(fs.readFileSync(path.join(w.dir, 'self-heal-settings.json'), 'utf8'));
    ok('2. `self-heal idle on` is saved in self-heal-settings.json', saved.idle === true && saved.conversation === false && saved.schemaVersion === 1, JSON.stringify(saved));
    // Step 4 built the modes: the reply says what idle healing does, and (no scheduler in this test) that it is not running.
    ok('2. …and says what idle healing does, and honestly that nothing acts while the scheduler is not running', /saved/i.test(on.text) && /3 minutes/.test(on.text) && /not running/i.test(on.text), on.text);
    const again = new svc.SelfHealService({ store: w.store, runner: w.runner, dir: w.dir });
    ok('2. the setting is read back by a new start', again.status().idle === true);
    handleSelfHealCommand('self-heal idle off', { source: 'cli', viaWake: true }, w.service);
    ok('2. `self-heal idle off` switches it off', w.service.status().idle === false);

    const heard = handleSelfHealCommand('turn on conversation healing', { source: 'voice', viaWake: false }, w.service)!;
    ok('2. by voice from the follow-up window: nothing changes, and it says to use "Jarvis"', w.service.status().conversation === false && /jarvis/i.test(heard.spoken), heard.spoken);
    handleSelfHealCommand('turn on conversation healing', { source: 'voice', viaWake: true }, w.service);
    ok('2. by voice with "Jarvis": switched on', w.service.status().conversation === true);
    const always = handleSelfHealCommand('self-heal detection off', { source: 'cli', viaWake: true }, w.service)!;
    ok('2. detection cannot be switched off; it says so', /always on/i.test(always.text) && w.service.status().detection === 'always on', always.text);

    const bad = world();
    fs.mkdirSync(bad.dir, { recursive: true });
    fs.writeFileSync(path.join(bad.dir, 'self-heal-settings.json'), '{"idle": tru');
    const b = new svc.SelfHealService({ store: bad.store, runner: bad.runner, dir: bad.dir });
    ok('2. a broken settings file means off, no crash', b.status().idle === false && b.status().conversation === false);
    const odd = world();
    fs.mkdirSync(odd.dir, { recursive: true });
    fs.writeFileSync(path.join(odd.dir, 'self-heal-settings.json'), JSON.stringify({ schemaVersion: 1, idle: 'yes', conversation: 1 }));
    ok('2. a value that is not true or false means off', new svc.SelfHealService({ store: odd.store, runner: odd.runner, dir: odd.dir }).status().idle === false);
  }

  console.log('\n=== 3. Issues, history, status as data ===\n');
  {
    const w = world();
    const none = handleSelfHealCommand('self-heal issues', { source: 'cli', viaWake: true }, w.service)!;
    ok('3. no issues: says so', /no open issue/i.test(none.text), none.text);
    const i1 = w.store.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com' }).issue;
    const i2 = w.store.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', message: 'fetch failed: ECONNRESET' }).issue;
    const list = handleSelfHealCommand('self-heal issues', { source: 'cli', viaWake: true }, w.service)!;
    ok('3. `self-heal issues` lists each open issue with its id, part and status', [i1, i2].every((i) => list.text.includes(i.issueId) && list.text.includes(i.component)) && /OPEN/.test(list.text), list.text);
    ok('3. …with related issues and a possible cause', /related/i.test(list.text) && /network|internet|outside service/i.test(list.text), list.text);
    const one = handleSelfHealCommand(`self-heal issues ${i1.issueId}`, { source: 'cli', viaWake: true }, w.service)!;
    ok('3. `self-heal issues <id>` shows that issue in detail', one.text.includes(i1.issueId) && one.text.includes(i2.issueId) && /confidence/i.test(one.text) && /ENOTFOUND/.test(one.text), one.text);
    const missing = handleSelfHealCommand('self-heal issues iss-000000000000', { source: 'cli', viaWake: true }, w.service)!;
    ok('3. an unknown id: says so', /no issue/i.test(missing.text), missing.text);

    const data = w.service.issues();
    ok('3. the issue list is plain data (for a future UI)', Array.isArray(data.issues) && data.issues.length === 2 && JSON.parse(JSON.stringify(data)).issues[0].issueId !== undefined);
    const hist0 = handleSelfHealCommand('self-heal history', { source: 'cli', viaWake: true }, w.service)!;
    ok('3. no repairs yet: history says so', /no repair/i.test(hist0.text), hist0.text);
  }

  console.log('\n=== 4. self-heal now: investigate, then repair ===\n');
  {
    // The owner's vault with a note of their own.
    const vault = path.join(root, 'vault');
    fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
    fs.mkdirSync(path.join(vault, 'PC'), { recursive: true });
    const own = path.join(vault, 'PC', 'Speech recognition fixes.md');
    fs.writeFileSync(own, '# Speech recognition fixes\n\nWhen speech recognition stops and the process exited, unplug the headset and start it again.\n');
    const ownBefore = fs.readFileSync(own, 'utf8');
    const ownMtime = fs.statSync(own).mtimeMs;
    process.env['JARVIS_OBSIDIAN_VAULT'] = vault;

    const w = world();   // the default notes search: the second brain's, over this vault
    let issue = w.store.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 1 (stt.py)' }).issue;
    for (let n = 0; n < 3; n++) {
      w.ledger.record('stt_to_brain', true, 'a transcript was produced');
      issue = w.store.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 2 (stt.py)' }).issue;
    }
    const s = w.service.status();
    ok('4. (setup) both modes are off', s.idle === false && s.conversation === false);
    const r = handleSelfHealCommand('self-heal now', { source: 'cli', viaWake: true }, w.service)!;
    ok('4. it reads the pending errors', /1 open/.test(r.text) && r.text.includes(issue.issueId), r.text);
    ok('4. it searches your Obsidian notes and names what may help', /Speech recognition fixes/.test(r.text), r.text);
    ok('4. it states a possible cause with its confidence', /restart/i.test(r.text) && /confidence (?:low|medium|high)/i.test(r.text), r.text);
    ok('4. it reviews earlier repair attempts', /earlier repair attempts?/i.test(r.text), r.text);
    ok('4. it gives the plan (the existing repair)', /restarting speech recognition/.test(r.text), r.text);
    const done = await r.settled!;
    ok('4. one restart, as before', w.restarts.join() === 'STT', w.restarts.join());
    ok('4. it reports what was fixed and what remains', /speech recognition/.test(done) && /remain|open issue|still open|nothing else/i.test(done), done);
    const after = w.store.get(issue.issueId)!;
    const dx = after.diagnosis as any;
    ok('4. the investigation is saved on the issue', typeof dx.analyzedAt === 'string' && dx.notes?.some((n: any) => n.path === 'PC/Speech recognition fixes.md') && dx.causes?.some((c: any) => /restart/i.test(c.cause)), JSON.stringify(dx).slice(0, 300));
    ok('4. your note is read only: not changed', fs.readFileSync(own, 'utf8') === ownBefore && fs.statSync(own).mtimeMs === ownMtime);
    w.store.flush();
    const mirrored = fs.readFileSync(path.join(vault, 'JARVIS', '01 Active Errors', `${issue.issueId}.md`), 'utf8');
    ok('4. the issue\'s own note links your note', mirrored.includes('[[PC/Speech recognition fixes|Speech recognition fixes]]'), mirrored.slice(0, 120));
    const hist = handleSelfHealCommand('self-heal history', { source: 'cli', viaWake: true }, w.service)!;
    ok('4. `self-heal history` shows the run and its result', hist.text.includes(done ? w.runner.latest()!.runId : 'x') && /WAITING_FOR_EVIDENCE|SUCCEEDED|BLOCKED|FAILED/.test(hist.text), hist.text);
    delete process.env['JARVIS_OBSIDIAN_VAULT'];

    const nothing = world();
    const n = handleSelfHealCommand('self-heal now', { source: 'cli', viaWake: true }, nothing.service)!;
    ok('4. nothing open: says there is nothing to repair', /no open issue|nothing to repair/i.test(n.text) && nothing.restarts.length === 0, n.text);
    const novault = world();
    novault.store.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com' });
    const nv = handleSelfHealCommand('self-heal now', { source: 'cli', viaWake: true }, novault.service)!;
    ok('4. without a vault: says the notes were not searched, and why', /not searched/i.test(nv.text) && /JARVIS_OBSIDIAN_VAULT/.test(nv.text), nv.text);
    await nv.settled;
    const voice = world();
    voice.store.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com' });
    const v = handleSelfHealCommand('selfheal now', { source: 'voice', viaWake: true }, voice.service)!;
    ok('4. by voice: a short spoken reply', v.spoken.length > 0 && v.spoken.length < 400, `${v.spoken.length}: ${v.spoken}`);
    await v.settled;
  }

  console.log('\n=== 5. "heal yourself" investigates too ===\n');
  {
    const { selfHealService } = svc;
    const { issueStore } = await import('../core/issueStore.js');
    const { selfRepairTool } = await import('../core/tools/selfRepairTool.js');
    const { repairRunner } = await import('../core/repairRun.js');
    ok('(setup) the tool uses the shared service', selfHealService instanceof svc.SelfHealService);
    const i = issueStore.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com' }).issue;
    const out = JSON.parse(await selfRepairTool.execute({ action: 'heal' }));
    for (let k = 0; k < 100 && repairRunner.active(); k++) await new Promise((res) => setTimeout(res, 20));
    ok('5. the reply is as before (the plan or result of the run)', typeof out.spoken === 'string' && /sir/.test(out.spoken) && typeof out.runId === 'string', JSON.stringify(out));
    ok('5. the issue was investigated', typeof (issueStore.get(i.issueId)!.diagnosis as any).analyzedAt === 'string');
  }

  console.log('\n=== 6. jarvis.ts uses the parser for typed and spoken text ===\n');
  {
    const main = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
    const line = main.indexOf("rl.on('line'");
    const typed = main.indexOf("handleSelfHealCommand(input, { source: 'cli', viaWake: true })", line);
    const typedOrch = main.indexOf("orchestrator.process(input, 'cli')", line);
    const tools = main.indexOf("input.toLowerCase() === 'tools'", line);
    ok('6. typed text: after the existing commands, before the orchestrator', line > 0 && typed > tools && tools > 0 && typed < typedOrch, `${tools} < ${typed} < ${typedOrch}`);
    const stt = main.indexOf("nodeBridge.on('stt_result'");
    const offer = main.indexOf('approvalGate.offerVoiceAnswer(rawText', stt);
    const echo = main.indexOf('isEcho(text, nodeBridge.lastTtsText)', stt);
    const spoken = main.indexOf("handleSelfHealCommand(text, { source: 'voice', viaWake: !viaFollowUp })", stt);
    const spokenOrch = main.indexOf("orchestrator.process(text, 'voice')", stt);
    ok('6. spoken text: after the approval answer and the echo check, before the orchestrator, with the follow-up label', stt > 0 && offer < echo && echo < spoken && spoken < spokenOrch, `${offer} < ${echo} < ${spoken} < ${spokenOrch}`);
  }
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
