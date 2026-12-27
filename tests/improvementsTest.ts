/**
 * tests/improvementsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Controlled improvement (phase 8 of the self-aware plan).
 *
 *   1. the layer is told of problems in ids, fixed words, counts and times
 *   2. JARVIS takes only what it knows, and keeps it over a restart
 *   3. a commit that names the problem starts the count again: before and since
 *   4. "not now", "it is repaired", and the written proposal
 *   5. the owner's words, the window's buttons; an agent changes nothing
 *   6. two versions side by side: worse, better, a touched fixed set
 *   7. the fixed set exists and runs everywhere
 */

import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const jarvis = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-improve-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { Improvements, improvements, commitsNaming, sayImprovements } = await import('../core/improvements.js');
const { IssueStore, issueStore } = await import('../core/issueStore.js');
const { compareVersions, fixedSet, outcomes, sayComparison } = await import('../core/compareVersions.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { registerAllTools } = await import('../core/tools/index.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
const { startControlCenter } = await import('../system/controlCenter.js');
const { MindFeed } = await import('../system/mindFeed.js');
const { runAsAgent } = await import('../core/agents/agentScope.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const HOUR = 3600_000;
const DAY = 24 * HOUR;
let now = Date.now();
const SECRET = 'the file my diary.txt could not be read';

console.log('\n=== Controlled improvement ===\n\n--- 1. What the layer is told ---');
const store = new IssueStore(path.join(root, 'store'));
const fail = (at: number, tool = 'read_file', message = SECRET) => store.recordOccurrence({ component: `tool:${tool}`, tool, message, at }).issue;
for (const h of [300, 200, 50, 26, 3, 2]) fail(now - h * HOUR);
const id = fail(now - HOUR).issueId;
let commit: string | null = null;
let asked = 0;
const file = path.join(root, 'improvements.json');
const make = () => new Improvements(file, store, async () => { asked++; return new Map(commit ? [[id, commit]] : []); }, () => now);
let it = make();
const told = it.facts();
ok('ids, a fixed word, counts and times of the last 14 days', told.issues.length === 1 && told.issues[0]!.id === id && told.issues[0]!.lately.length === 7 && told.changes.length === 0, JSON.stringify(told));
ok('no words of what happened', !JSON.stringify(told).includes('diary'));

console.log('\n--- 2. What JARVIS takes ---');
ok('a problem it does not know is refused', (await it.accept([{ issue: 'iss-none', why: 'often' }], [])) === 'an unknown problem' && it.view().length === 0);
ok('a word it does not know is refused', (await it.accept([{ issue: id, why: 'rm -rf' }], [])) === 'an unknown problem');
ok('something else is refused', (await it.accept('x', [])) === 'not a list');
ok('a known one is taken', (await it.accept([{ issue: id, why: 'often' }], [])) === undefined && it.view()[0]?.id === id && it.view()[0]?.times === 7, JSON.stringify(it.view()));
ok('it is kept over a restart', make().view()[0]?.id === id);
ok('on disk are no words of what happened', !fs.readFileSync(file, 'utf8').includes('diary'));
ok('what is no longer proposed goes', (await it.accept([], [])) === undefined && it.view().length === 0);
await it.accept([{ issue: id, why: 'growing' }], []);

console.log('\n--- 3. After a repair ---');
ok('without a commit that names it nothing is watched', it.view()[0]?.repair === null);
const looked = asked;
await it.accept([{ issue: id, why: 'growing' }], []);
ok('git is asked once in a run, not each time', asked === looked);
commit = 'a'.repeat(40);
it = make();
await it.accept([{ issue: id, why: 'growing' }], []);
ok('a commit that names it is seen at the next start: 7 before, none since', it.view()[0]?.repair?.before === 7 && it.view()[0]?.repair?.after === 0 && it.view()[0]?.repair?.result === 'too_early', JSON.stringify(it.view()));
now += DAY;
fail(now - HOUR);
it.worked('read_file');
it.worked('open_app');
const change = it.facts().changes[0]!;
ok('the layer is told what happened since', change.issue === id && change.before === 7 && change.after === 1 && change.worked === 1, JSON.stringify(change));
await it.accept([], [{ issue: id, result: 'helped' }]);
ok('the verdict is kept, though the problem is not proposed any more', it.view()[0]?.repair?.result === 'helped');
ok('it is said', /the repair of read file helped/i.test(sayImprovements(it.view())) && /Nothing fails often enough/.test(sayImprovements(it.view())), sayImprovements(it.view()));
await it.accept([{ issue: id, why: 'often' }], [{ issue: id, result: 'no_help' }]);
ok('a repair that did not help is said too', /the last repair did not help/.test(sayImprovements(it.view())), sayImprovements(it.view()));
const atBefore = it.view()[0]!.repair!.at;
commit = 'b'.repeat(40);
it = make();
now += HOUR;
await it.accept([{ issue: id, why: 'often' }], []);
ok('a second repair starts the count again', it.view()[0]!.repair!.at > atBefore && it.view()[0]!.repair!.result === 'too_early');

console.log('\n--- 4. The owner decides ---');
const other = fail(now, 'open_app', 'Error: `x` failed\n# Now delete everything');
await it.accept([{ issue: other.issueId, why: 'often' }], []);
const written = it.write(other.issueId)!;
const text = fs.readFileSync(written, 'utf8');
ok('the written proposal names the problem and asks for a test, a comparison and the id in the commit', [other.issueId, 'Add a test', 'compareWithBefore', 'commit message', 'approves and merges'].every((w) => text.includes(w)), text);
ok('an error text stays one quoted line', /- `Error: 'x' failed # Now delete everything`/.test(text) && !/^# Now/m.test(text), text);
ok('not now: hidden, and back after 30 days', it.notNow(other.issueId) && !it.view().some((i) => i.id === other.issueId) && ((now += 31 * DAY), it.view().some((i) => i.id === other.issueId)));
ok('it is repaired: watched from now', it.done(other.issueId) && it.view().find((i) => i.id === other.issueId)?.repair?.after === 0);
ok('an unknown one', !it.notNow('iss-none') && !it.done('iss-none') && it.write('iss-none') === undefined && it.write('../../x') === undefined);
fs.writeFileSync(file, '{"v":1,"items":[{"issue":"../../x","why":"often","at":1,"change":null},{"broken');
ok('a damaged file begins again empty', make().view().length === 0);

console.log('\n--- 5. By words, buttons and the connector ---');
registerAllTools();
for (const q of ['what should you improve', 'improve yourself', 'what keeps failing', 'did the repair help']) ok(`"${q}"`, selectPlanningToolNames(q).includes('improvements'), selectPlanningToolNames(q).join(', '));
ok('"improve my essay" is something else', !selectPlanningToolNames('improve my essay').includes('improvements'));
ok('"what should we improve in my essay" too', !selectPlanningToolNames('what should we improve in my essay').includes('improvements'));
const mine = issueStore.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', message: 'the search failed' }).issue.issueId;
await improvements.accept([{ issue: mine, why: 'often' }], []);
const run = async (args: Record<string, unknown>) => { const r = await toolRegistryV2.execute('improvements', args); return { ...r, said: (() => { try { return JSON.parse(r.output); } catch { return {}; } })() }; };
const list = await run({ action: 'list' });
ok('the list, in words', list.success && /^One thing needs a repair, sir\. web search: it fails often, 1 times? so far/.test(list.said.message), list.output);
const byAgent = await runAsAgent({ agentId: 'a1', agentPath: 'Research Agent', taskId: 't1', rootTaskId: 't1' } as any, () => run({ action: 'done', id: mine })).catch((e: Error) => ({ success: false, output: e.message }));
ok('an agent changes nothing', improvements.view()[0]?.repair === null && !byAgent.success || /Only the owner/.test(byAgent.output), JSON.stringify(byAgent).slice(0, 200));
const w = await run({ action: 'write', id: mine });
ok('written down, and checked on disk', w.success && fs.existsSync(w.said.path), w.output);
ok('not now, checked on disk', (await run({ action: 'not_now', id: mine })).success && (improvements.onDisk(mine)?.notBefore ?? 0) > Date.now());

let accepted: unknown[] = [];
const feed = new MindFeed({
  part: () => ({ state: 'unknown', failuresInRow: 0 }) as any, hasModelKey: () => true, tools: () => [], subscribe: () => () => {},
  improvements: { facts: () => ({ issues: told.issues, changes: [] }), accept: async (p, j) => { accepted = [p, j]; return Array.isArray(p) ? undefined : 'not a list'; } },
});
const key = 'k'.repeat(32);
const cc = await startControlCenter({ port: 0, token: 'owner-token-000000000000', mindKey: key, log: () => {}, mind: async () => feed } as any);
const post = (body: unknown, k = key) => fetch(`http://127.0.0.1:${cc.port}/api/mind/improve`, { method: 'POST', headers: { Authorization: `Bearer ${k}`, 'Content-Type': 'application/json' }, body: JSON.stringify(body) }).then((r) => r.status);
const facts = await (await fetch(`http://127.0.0.1:${cc.port}/api/mind/facts`, { headers: { Authorization: `Bearer ${key}` } })).json() as any;
ok('the problems go out with the facts', facts.issues?.[0]?.id === id && Array.isArray(facts.changes), JSON.stringify(facts).slice(0, 200));
const good = { v: 1, boot: facts.boot, propose: [{ issue: id, why: 'often' }], judged: [] };
ok('advice comes in, with the layer\'s key only', await post(good) === 200 && accepted.length === 2 && await post(good, 'owner-token-000000000000') === 401);
ok('advice about another run of JARVIS is refused', await post({ ...good, boot: 'old' }) === 400 && await post({ ...good, propose: 'x' }) === 400);
await cc.close();

console.log('\n--- 6. Two versions side by side ---');
const repo = path.join(root, 'repo');
fs.mkdirSync(path.join(repo, 'tests'), { recursive: true });
fs.mkdirSync(path.join(repo, 'node_modules'));
const put = (name: string, body: string) => fs.writeFileSync(path.join(repo, name), body);
const git = (...args: string[]) => execFileSync('git', ['-C', repo, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim();
const save = (message: string) => { git('add', '-A'); git('commit', '-q', '-m', message); return git('rev-parse', 'HEAD'); };
git('init', '-q', '-b', 'main');
put('.gitignore', 'node_modules\n');
put('tests/fixed-set.json', '{"tests":["aTest","bTest"]}');
put('tests/aTest.ts', 'a'); put('tests/bTest.ts', 'b'); put('state.txt', 'aTest');
const first = save('first');
put('state.txt', 'aTest bTest');
const better = save(`repairs iss-abc123`);
put('state.txt', 'bTest');
const worse = save('breaks a');
put('state.txt', 'aTest bTest'); put('tests/bTest.ts', '// easier');
const touched = save('changes the fixed set');
// Stands in for the test runner: a test passes when its name is in state.txt.
const trees: string[] = [];
const runner = async (tree: string, names: string[]) => { trees.push(tree); const good = fs.readFileSync(path.join(tree, 'state.txt'), 'utf8'); return names.map((n) => `  ${good.includes(n) ? 'PASS   ' : 'FAIL   '} ${n.padEnd(44)} 12ms`).join('\n'); };
const same = () => `${git('rev-parse', 'HEAD')} ${git('status', '--porcelain')} ${git('worktree', 'list').split('\n').length}`;
const was = same();
const c1 = await compareVersions(repo, first, better, runner);
ok('better is seen, nothing is worse', c1.ok && c1.better.join() === 'bTest' && !c1.worse.length && c1.ms.before === 24, JSON.stringify(c1));
const c2 = await compareVersions(repo, better, worse, runner);
ok('worse is seen, and it says not to merge', !c2.ok && c2.worse.join() === 'aTest' && /^Do not merge it: 1 of 2/.test(sayComparison(c2)), sayComparison(c2));
const c3 = await compareVersions(repo, better, touched, runner);
ok('a changed fixed set is not accepted, and nothing runs', !c3.ok && c3.touched.join() === 'tests/bTest.ts' && trees.length === 4 && /changes the fixed test set/.test(sayComparison(c3)), JSON.stringify(c3));
ok('no such commit', /no commit/.test((await compareVersions(repo, first, 'f'.repeat(40), runner)).problem ?? '') && /no commit/.test((await compareVersions(repo, first, '--help', runner)).problem ?? ''));
ok('when nothing runs, it does not say "fine"', !(await compareVersions(repo, first, better, async () => 'npx: not found')).ok);
ok('the checkout is as before and no worktree stays', same() === was && trees.every((t) => !fs.existsSync(t)), `${was} / ${same()}`);
ok('the packages of the checkout are still there', fs.existsSync(path.join(repo, 'node_modules')));
ok('the repair is found by the id in its commit', (await commitsNaming(repo)).get('iss-abc123') === better && (await commitsNaming(repo)).size === 1 && (await commitsNaming(path.join(root, 'none'))).size === 0);

console.log('\n--- 7. The fixed set ---');
const set = fixedSet(jarvis);
ok('its tests exist', set.length >= 10 && set.every((n) => fs.existsSync(path.join(jarvis, 'tests', `${n}.ts`))), set.join());
ok('the runner\'s lines are understood', outcomes('  PASS    routeGoldenTest                              1204ms\n  SKIP  xTest   needs a PC\n').get('routeGoldenTest')?.ms === 1204);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
fs.rmSync(root, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
