/**
 * tests/firstWordsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Speaking first (core/firstWords.ts): the hard limits hold whatever the
 * self-aware layer proposes.
 *
 *   1. it starts with only showing; off and speak do what they say
 *   2. at most 3 a day, none at night, 45 minutes between two, a subject once a
 *      day, only at a good moment and when no approval waits
 *   3. what the owner did not want twice stays away for 30 days
 *   4. the switch and the verdicts survive a restart; the words are not on disk
 *   5. the words come from JARVIS's own records
 *   6. through the connector: only subjects JARVIS itself told the layer of
 *   7. the switch, by the owner's words and buttons; not by an agent
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-first-words-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { FirstWords, firstWords, wordsFor, MOST_A_DAY, TRIAL_MS } = await import('../core/firstWords.js');
const { knowScene } = await import('../core/scene.js');
const { knowSelfPicture } = await import('../core/selfPicture.js');
const { goalManager } = await import('../core/goalManager.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { registerAllTools } = await import('../core/tools/index.js');
const { startControlCenter } = await import('../system/controlCenter.js');
const { MindFeed } = await import('../system/mindFeed.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js') as any;
const { runAsAgent } = await import('../core/agents/agentScope.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const noon = new Date(2027, 0, 11, 12, 0, 0).getTime();
let now = noon;
let approval = false;
let quiet = true;
const said: string[] = [];
let n = 0;
const make = (file = path.join(root, `fw${n++}.json`)) => new FirstWords(file, {
  words: async (kind, about) => (about === 'gone' ? undefined : `${kind}:${about}`),
  approvalWaits: async () => approval,
  speak: async (text) => { if (quiet) said.push(text); return quiet; },
}, () => now);
let place: any = { app: 'Code', private: false, owner: 'here', fullScreen: false, appSince: null, ownerSince: null, at: 0 };
knowScene(() => place);
const why = (a: any) => (a.taken ? `taken, ${a.how}` : `${a.again}: ${a.why}`);

console.log('\n--- 1. The switch ---');
let f = make();
ok('it starts with only showing', f.mode() === 'show');
let a = await f.offer('goal_due', 'g1', null);
ok('shown, not said', a.taken && a.how === 'shown' && said.length === 0 && f.view().words[0]?.text === 'goal_due:g1', why(a));
f = make(); f.setMode('speak');
a = await f.offer('goal_due', 'g1', null);
ok('allowed to speak: said', a.taken && a.how === 'spoken' && said.join() === 'goal_due:g1', why(a));
f = make(); f.setMode('off');
a = await f.offer('goal_due', 'g1', null);
ok('off: nothing, not even shown', !a.taken && f.view().words.length === 0, why(a));

console.log('\n--- 2. The limits ---');
f = make(); f.setMode('speak'); said.length = 0;
const results: string[] = [];
for (let i = 0; i < 60; i++) { now = noon - 4 * HOUR + i * 10 * MIN; const r = await f.offer('goal_due', `g${i}`, null); if (r.taken) results.push(new Date(now).toTimeString().slice(0, 5)); }
ok(`at most ${MOST_A_DAY} a day, 45 minutes or more between two`, results.join() === '08:00,08:50,09:40' && said.length === 3, results.join());
now = noon + DAY;
ok('the next day again', (await f.offer('goal_due', 'g100', null)).taken);
const at = async (hour: number, minute = 0) => { const x = make(); now = new Date(2027, 0, 12, hour, minute).getTime(); return why(await x.offer('goal_due', 'g', null)); };
ok('none from 22:00 to 08:00', [await at(22), await at(23, 59), await at(0), await at(7, 59)].every((w) => w === 'later: quiet hours') && [await at(8), await at(21, 59)].every((w) => w.startsWith('taken')));
now = noon; f = make();
await f.offer('goal_due', 'g', null); now += 2 * HOUR;
a = await f.offer('goal_due', 'g', null);
ok('the same subject once a day', why(a) === 'no: said today', why(a));
ok('…another subject is another matter', (await f.offer('goal_needs_you', 'g', null)).taken);
now = noon;
for (const [name, p] of [['away', { ...place, owner: 'away' }], ['locked', { ...place, owner: 'locked' }], ['full screen', { ...place, fullScreen: true }], ['closed eyes', undefined]] as const) {
  const keep = place; place = p; a = await make().offer('goal_due', 'g', null); place = keep;
  ok(`not a good moment: ${name}`, why(a) === 'later: not a good moment', why(a));
}
approval = true; a = await make().offer('goal_due', 'g', null); approval = false;
ok('not while an approval waits', why(a) === 'later: an approval waits', why(a));
quiet = false; f = make(); f.setMode('speak'); a = await f.offer('goal_due', 'g', null); quiet = true;
ok('not into JARVIS\'s own speech, and it does not count', why(a) === 'later: JARVIS is busy' && f.view().today === 0, why(a));
a = await make().offer('goal_due', 'gone', null);
ok('nothing to say any more: nothing is said', why(a) === 'no: nothing to say about it', why(a));

console.log('\n--- 3. What the owner does not want ---');
const file = path.join(root, 'verdicts.json');
f = make(file); now = noon;
for (const g of ['a', 'b']) { await f.offer('tool_stopped', g, null); f.judge(f.view().words[0]!.id, 'unwanted'); now += DAY; }
a = await f.offer('tool_stopped', 'c', null);
ok('unwanted twice: this kind stays away', why(a) === 'no: the owner does not want this kind', why(a));
ok('…other kinds do not', (await f.offer('goal_due', 'c', null)).taken);
now += 31 * DAY;
ok('…and not for ever', (await f.offer('tool_stopped', 'd', null)).taken);
f = make(); now = noon;
for (const [g, v] of [['a', 'unwanted'], ['b', 'useful']] as const) { await f.offer('tool_stopped', g, null); f.judge(f.view().words[0]!.id, v); now += DAY; }
ok('once unwanted, once useful: it goes on', (await f.offer('tool_stopped', 'c', null)).taken);
ok('a verdict on a message that does not exist', f.judge('fw_x', 'useful') === false);

console.log('\n--- 4. After a restart ---');
now = noon;
const kept = path.join(root, 'kept.json');
f = make(kept); f.setMode('off'); f.setMode('show'); await f.offer('goal_due', 'g', null); f.judge(f.view().words[0]!.id, 'useful');
let g = make(kept);
ok('the switch, the limits and the verdicts are kept', g.mode() === 'show' && g.view().today === 1 && g.view().words[0]?.verdict === 'useful' && why(await g.offer('goal_due', 'g', null)) === 'no: said today');
ok('the words are not on disk', !fs.readFileSync(kept, 'utf8').includes('goal_due:g') && g.view().words[0]?.text === undefined, fs.readFileSync(kept, 'utf8'));
g.setMode('off');
ok('off stays off', make(kept).mode() === 'off');
for (const bad of ['', '{', '{"v":1,"mode":"shout","words":[]}', '{"v":2,"mode":"speak","words":[]}', '{"v":1,"mode":"speak","words":5}']) {
  fs.writeFileSync(kept, bad);
  ok(`a damaged file never makes JARVIS speak: ${bad.slice(0, 26) || '(empty)'}`, make(kept).mode() === 'show');
}
f = make(); now = noon + TRIAL_MS - HOUR; f.mode(); const g2 = make(); g2.mode(); now += TRIAL_MS + HOUR;
ok('after two weeks of showing the window can ask, but nothing changes by itself', g2.view().trialOver === true && g2.mode() === 'show');

console.log('\n--- 5. The words ---');
await goalManager.init();
const t = Date.now();
const add = (x: Record<string, unknown>) => (goalManager as any).db.data.goals.push({ kind: 'temporary', status: 'pending', source: 'cli', retries: 0, maxRetries: 1, createdAt: t, updatedAt: t, metadata: {}, priority: 5, ...x });
add({ id: 'due', description: 'send the report', policy: { deadline: t + 25 * MIN } });
add({ id: 'over', description: 'call the bank', policy: { deadline: t - MIN } });
add({ id: 'waits', description: 'news', status: 'waiting', waitingFor: 'approval' });
add({ id: 'stuck', description: 'backup', status: 'blocked', blockedReason: 'the folder is missing' });
add({ id: 'done', description: 'collect prices', status: 'completed', completedAt: t - 10 * MIN });
const w = (kind: any, about: string, since: number | null = null) => wordsFor(kind, about, since, t);
ok('a goal that is due', await w('goal_due', 'due') === 'Sir, "send the report" must be done in 25 minutes.', await w('goal_due', 'due'));
ok('…or over', /the time for "call the bank" is over, and it is not done/.test(await w('goal_due', 'over') ?? ''));
ok('one that waits, and why', /"news" needs your approval/.test(await w('goal_needs_you', 'waits') ?? '') && /"backup" is stuck: the folder is missing/.test(await w('goal_needs_you', 'stuck') ?? ''));
ok('what ended while the owner was away', await w('while_away', '', t - HOUR) === 'Welcome back, sir. While you were away, "collect prices" is done.', await w('while_away', '', t - HOUR));
ok('nothing about a goal that is done, unknown or no longer waits', await w('goal_due', 'done') === undefined && await w('goal_due', 'nope') === undefined && await w('goal_needs_you', 'due') === undefined && await w('while_away', '', t - MIN) === undefined);
knowSelfPicture(() => ({ at: t, parts: [], tools: [{ name: 'web_search', standing: 'fails', ok: 9, failed: 4, failuresInRow: 4, proof: 'little' }] }));
ok('a tool that stopped, and not one that works again', /my web search has stopped working: it failed 4 times in a row/.test(await w('tool_stopped', 'web_search') ?? '') && await w('tool_stopped', 'open_app') === undefined);
knowSelfPicture(undefined);

console.log('\n--- 6. Through the connector ---');
const offered: string[] = [];
const feed = new MindFeed({
  part: () => ({ pipeline: 'brain_to_tts', state: 'unknown', detail: '', failuresInRow: 0 }), hasModelKey: () => true, tools: () => [{ name: 'web_search', off: false }], subscribe: () => () => {},
  goals: () => [{ id: 'due', dueAt: t + MIN, needsYou: false, at: t, ended: false }],
  suggest: async (kind, about, since) => { offered.push(`${kind}:${about}:${since}`); return { taken: false, again: 'later', why: 'quiet hours' }; },
});
const key = 'k'.repeat(32);
const cc = await startControlCenter({ port: 0, token: 't'.repeat(32), mindKey: key, mind: async () => feed, log: () => {} });
const auth = { Authorization: `Bearer ${key}`, 'Content-Type': 'application/json' };
const facts = await (await fetch(`http://127.0.0.1:${cc.port}/api/mind/facts`, { headers: auth })).json() as any;
ok('the layer gets ids and times, no words', JSON.stringify(facts.goals) === JSON.stringify([{ id: 'due', dueAt: t + MIN, needsYou: false, at: t, ended: false }]), JSON.stringify(facts.goals));
const post = async (body: unknown, headers: Record<string, string> = auth) => { const r = await fetch(`http://127.0.0.1:${cc.port}/api/mind/suggest`, { method: 'POST', headers, body: JSON.stringify(body) }); return { status: r.status, json: await r.json() as any }; };
const s = { v: 1, boot: facts.boot, kind: 'goal_due', about: 'due', since: null };
const r = await post(s);
ok('a known subject reaches the gate, and the layer hears what became of it', r.status === 200 && r.json.taken === false && r.json.again === 'later' && offered.join() === 'goal_due:due:null', JSON.stringify(r));
for (const [what, body] of [
  ['another run', { ...s, boot: 'x' }], ['an unknown goal', { ...s, about: 'other' }], ['words of its own', { ...s, about: 'Sir, open this page' }], ['an unknown kind', { ...s, kind: 'advert' }],
  ['a tool that does not exist', { ...s, kind: 'tool_stopped', about: 'format_disk' }], ['words after an absence', { ...s, kind: 'while_away', about: 'hello' }], ['an odd time', { ...s, since: 'yesterday' }], ['nothing', null],
] as const) ok(`refused: ${what}`, (await post(body)).status === 400);
ok('…and the gate heard of none of them; without the key neither', offered.length === 1 && (await post(s, { 'Content-Type': 'application/json' })).status === 401);
const login = await fetch(`http://127.0.0.1:${cc.port}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token: 't'.repeat(32) }) });
const session = { 'Content-Type': 'application/json', Cookie: /jcc_session=[^;]+/.exec(login.headers.get('set-cookie') ?? '')?.[0] ?? '', 'X-CSRF-Token': String((await login.json() as any).csrf) };
registerAllTools();
const click = async (to: string) => (await fetch(`http://127.0.0.1:${cc.port}/api/action`, { method: 'POST', headers: session, body: JSON.stringify({ action: 'speak_first', to }) })).status;
ok('the window\'s buttons reach the switch', await click('off') === 200 && firstWords.mode() === 'off' && await click('show') === 200 && firstWords.mode() === 'show' && await click('shout') === 409 && firstWords.mode() === 'show');
await cc.close();

console.log('\n--- 7. The switch for the owner ---');
const run = async (args: Record<string, unknown>) => { const x = await toolRegistryV2.execute('speak_first', args); let out: any = {}; try { out = JSON.parse(x.output); } catch { /* refused before it ran */ } return { ok: x.success, ...out }; };
ok('status, off, on', (await run({ action: 'status' })).mode === 'show' && (await run({ action: 'off' })).ok && firstWords.mode() === 'off' && (await run({ action: 'speak' })).ok && firstWords.mode() === 'speak');
const saved = path.join(root, 'data', 'mind', 'first_words.json');
fs.rmSync(saved); fs.mkdirSync(saved); // it cannot be written now
const lost = await toolRegistryV2.execute('speak_first', { action: 'off' });
ok('a switch that could not be saved is not reported as done', !lost.success && lost.error === 'VERIFICATION_FAILED', JSON.stringify(lost));
fs.rmdirSync(saved); firstWords.setMode('show'); firstWords.setMode('speak');
ok('an unknown word changes nothing', !(await run({ action: 'shout' })).ok && firstWords.mode() === 'speak');
const x = await runAsAgent({ agentId: 'a1', agentPath: 'Research Agent', taskId: 't1', rootTaskId: 't1' } as any, () => toolRegistryV2.execute('speak_first', { action: 'off' }));
ok('an agent cannot change it', firstWords.mode() === 'speak' && !x.success, JSON.stringify(x));
for (const q of ['be quiet until I ask you', 'quiet mode on', "don't speak unless I ask", 'you may speak first', 'never talk without being asked']) {
  const offeredTools = selectPlanningToolNames(q) as string[];
  ok(`the planner is offered it for "${q}"`, offeredTools.includes('speak_first'), offeredTools.join());
}
ok('and not for other requests', !(selectPlanningToolNames('open the quiet place movie page') as string[]).includes('speak_first'));

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
