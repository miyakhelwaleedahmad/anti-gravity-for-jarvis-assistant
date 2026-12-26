/**
 * tests/pastTasksTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "What did I ask you yesterday?" (phase 7 of the self-aware plan): the tool
 * action_history reads the log of past tasks by day and by subject, only
 * reads it, survives damaged lines, and says when there is no record.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-past-tasks-'));
fs.mkdirSync(path.join(root, 'data'), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { actionHistoryTool, dayAsked, pastTasks } = await import('../core/tools/historyTool.js');

let passed = 0, failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const log = path.join(root, 'data', 'episodes.jsonl');
const run = async (args: Record<string, unknown>) => String(await actionHistoryTool.execute(args as any, undefined as any));
const at = (days: number, hour: number) => { const d = new Date(); d.setDate(d.getDate() - days); d.setHours(hour, 5, 0, 0); return d.getTime(); };
const task = (t: number, goal: string, outcome = 'success') => JSON.stringify({ id: `ep_${t}`, timestamp: t, type: 'task_complete', summary: 's', data: { goal, outcome }, importance: 4 });

console.log('\n=== Past tasks ===\n');

ok('no log yet: no record, and not to guess', /no record/.test(await run({ day: 'yesterday' })) && /do not guess/.test(await run({ day: 'yesterday' })));
fs.writeFileSync(log, [
  task(at(3, 9), 'play a cricket song on youtube'),
  task(at(1, 10), 'search the web for cheap flights to Karachi', 'failed'),
  '{"id":"broken',
  JSON.stringify({ id: 'x', timestamp: at(1, 11), type: 'observation', summary: 'not a task' }),
  task(at(1, 18), 'open notepad'),
  task(Date.now() - 1000, 'what is the time'),
  '',
].join('\n'));
const before = fs.readFileSync(log, 'utf8');

const y = JSON.parse(await run({ day: 'yesterday' })).tasks;
ok('yesterday: its two tasks, the latest first, with how they ended', y.length === 2 && y[0].asked === 'open notepad' && y[1].ended === 'failed' && / 10:05$/.test(y[1].at), JSON.stringify(y));
const c = JSON.parse(await run({ about: 'cricket' })).tasks;
ok('by subject, over all days', c.length === 1 && /cricket/.test(c[0].asked), JSON.stringify(c));
ok('by day and subject', JSON.parse(await run({ day: 'yesterday', about: 'flights to Karachi' })).tasks.length === 1);
ok('a subject that was never asked for', /No task about "chess"/.test(await run({ about: 'chess' })));
ok('a date', JSON.parse(await run({ day: dayAsked('today') })).tasks.length >= 1);
ok('a day it cannot read is an error, not an empty answer', /^Error: .*YYYY-MM-DD/.test(await run({ day: 'last monday' })));
ok('the limit holds', pastTasks({}, 2).length === 2);
ok('without a day or subject it answers as before', 'calls' in JSON.parse(await run({})));
ok('the log is only read', fs.readFileSync(log, 'utf8') === before);

const key = `sk-ant-${'a1B2'.repeat(8)}`;
fs.appendFileSync(log, `${task(Date.now(), `use ${key} for the cloud`)}\n`);
ok('a key in an old line is not shown', !(await run({ about: 'cloud' })).includes(key));

const big = path.join(root, 'big.jsonl');
fs.writeFileSync(big, `${Array.from({ length: 30_000 }, (_, i) => task(at(1, 1) + i, `task number ${i}`)).join('\n')}\n`);
const started = performance.now();
const found = pastTasks({ about: 'something that is not there' }, 10, big);
ok('a very long log is read quickly', found.length === 0 && performance.now() - started < 1000, `${Math.round(performance.now() - started)} ms`);
ok('and its latest part whole', pastTasks({}, 1, big)[0]?.asked === 'task number 29999');

const { registerAllTools } = await import('../core/tools/index.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
registerAllTools();
for (const [q, want] of [
  ['what did I ask you yesterday', 'action_history'], ['when did I last ask about flights', 'action_history'], ['what were we doing on Monday', 'action_history'],
  ['where did I live before', 'search_memory'], ['where do I live', 'search_memory'], ["what's my favourite colour", 'search_memory'], ['who is my dentist', 'search_memory'],
  ['what did I tell you about my brother', 'search_memory'],
] as const) ok(`"${q}" can be answered with ${want}`, selectPlanningToolNames(q).includes(want), selectPlanningToolNames(q).join(', '));
for (const q of ['forget my favourite colour', 'forget that I live in Lahore']) {
  const got = selectPlanningToolNames(q);
  ok(`"${q}" can be done`, got.includes('forget_memory') && got.includes('search_memory'), got.join(', '));
}
for (const q of ["don't forget my birthday", 'remember that I live in Lahore']) ok(`"${q}" forgets nothing`, !selectPlanningToolNames(q).includes('forget_memory'), selectPlanningToolNames(q).join(', '));
for (const q of ['open notepad', 'what is on my screen', 'what is the weather', 'close my browser']) {
  ok(`"${q}" does not look into memory`, !selectPlanningToolNames(q).some((t) => t === 'search_memory' || t === 'action_history'), selectPlanningToolNames(q).join(', '));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
fs.rmSync(root, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
