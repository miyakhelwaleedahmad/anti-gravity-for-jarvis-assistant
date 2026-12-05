/**
 * tests/goalCriteriaInObjectiveTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-05. Typed: "Create a background goal: find the three
 * best free note-taking apps for Windows and recommend one. Success criteria:
 * names three apps; recommends one of them with a reason."
 *
 * The deterministic goal route (core/agentRouting.ts) passed the whole
 * sentence as the objective, criteria included, and no success_criteria. The
 * goal had no criterion to judge, so only "every task completed with a
 * result" was checked. The research answered with GitHub projects, not
 * note-taking apps, and the goal was still marked done. Jev, the goal judge,
 * was never asked.
 *
 * goal_create now takes "Success criteria: a; b" out of an objective that
 * has no separate success_criteria, and records each as a judge criterion.
 *
 *   1. The owner's sentence, through the same route JARVIS used: objective
 *      without the criteria, two judge criteria.
 *   2. Other wordings: "success criterion", a dash, lower case, new lines,
 *      a trailing full stop.
 *   3. Controls: no marker (unchanged); success_criteria given (unchanged);
 *      a marker with nothing after it (unchanged).
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspaceDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-goal-criteria-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspaceDir, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspaceDir;
process.env['JARVIS_DATA_ROOT'] = workspaceDir;
process.env['JARVIS_AGENT_LOG'] = '0';
process.env['JARVIS_GOAL_RUNTIME'] = '0';
process.chdir(workspaceDir);
globalThis.fetch = (async () => { throw new Error('network is off in this test'); }) as typeof fetch;

const { registerAllTools } = await import('../core/tools/index.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { goalManager } = await import('../core/goalManager.js');
const { matchDeterministicCommand } = await import('../core/deterministicRoutes.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
await goalManager.init();

async function create(args: Record<string, unknown>) {
  const r = await toolRegistryV2.execute('goal_create', args);
  const body = JSON.parse(r.output) as { success: boolean; goalId?: string; error?: string };
  const goal = body.goalId ? goalManager.getGoal(body.goalId) : undefined;
  return { body, goal, criteria: (goal?.successCriteria ?? []).map((c) => c.description), kinds: (goal?.successCriteria ?? []).map((c) => c.kind) };
}

console.log('\n=== Success criteria written inside a goal\'s objective ===\n');

console.log('--- 1. The owner\'s sentence, through the route JARVIS used ---');
{
  const typed = 'Create a background goal: find the three best free note-taking apps for Windows and recommend one. Success criteria: names three apps; recommends one of them with a reason.';
  const route = matchDeterministicCommand(typed);
  ok('1. the goal route matches, as on the PC', route?.type === 'goal_create', JSON.stringify(route).slice(0, 160));
  const args = route?.target ? JSON.parse(route.target) as Record<string, unknown> : {};
  const r = await create(args);
  ok('1. the goal is recorded', r.body.success && !!r.goal, r.body.error ?? '');
  ok('1. the objective no longer holds the criteria', r.goal?.objective === 'find the three best free note-taking apps for Windows and recommend one', r.goal?.objective);
  ok('1. two criteria, as written', JSON.stringify(r.criteria) === JSON.stringify(['names three apps', 'recommends one of them with a reason']), JSON.stringify(r.criteria));
  ok('1. both are judge criteria (the goal judge, Jev first, checks them)', r.kinds.length === 2 && r.kinds.every((k) => k === 'judge'), JSON.stringify(r.kinds));
  ok('1. the goal\'s name has no "Success criteria"', !!r.goal && !/success criteri/i.test(r.goal.description), r.goal?.description);
}

console.log('\n--- 2. Other wordings ---');
for (const [label, objective, want, wantCriteria] of [
  ['"success criterion:", lower case', 'summarise the news. success criterion: mentions three stories', 'summarise the news', ['mentions three stories']],
  ['a dash', 'compare two laptops — Success criteria - names a winner; gives the price of each', 'compare two laptops', ['names a winner', 'gives the price of each']],
  ['new lines', 'plan a trip to Murree\nSuccess criteria:\nlists hotels\nlists the road route', 'plan a trip to Murree', ['lists hotels', 'lists the road route']],
  ['a trailing full stop', 'find a recipe for biryani. Success criteria: lists the ingredients.', 'find a recipe for biryani', ['lists the ingredients']],
] as const) {
  const r = await create({ objective });
  ok(`2. ${label}: objective "${want}"`, r.goal?.objective === want, r.goal?.objective);
  ok(`2. ${label}: criteria ${JSON.stringify(wantCriteria)}`, JSON.stringify(r.criteria) === JSON.stringify(wantCriteria), JSON.stringify(r.criteria));
}

console.log('\n--- 3. Controls ---');
{
  const r = await create({ objective: 'find the best free PDF reader for Windows' });
  ok('3. no marker: objective unchanged, no criteria', r.goal?.objective === 'find the best free PDF reader for Windows' && r.criteria.length === 0, `${r.goal?.objective} / ${JSON.stringify(r.criteria)}`);
}
{
  const objective = 'write a short report. Success criteria: has a title';
  const r = await create({ objective, success_criteria: 'is under 200 words' });
  ok('3. success_criteria given: objective and criteria as given', r.goal?.objective === objective && JSON.stringify(r.criteria) === JSON.stringify(['is under 200 words']), `${r.goal?.objective} / ${JSON.stringify(r.criteria)}`);
}
for (const objective of ['write the success criteria for my project', 'list the success criteria: for a school website', 'Success criteria: decide what they are']) {
  const r = await create({ objective });
  ok(`3. a goal about success criteria is kept whole ("${objective}")`, r.goal?.objective === objective && r.criteria.length === 0, `${r.goal?.objective} / ${JSON.stringify(r.criteria)}`);
}
{
  const objective = 'check my disk space. Success criteria:';
  const r = await create({ objective });
  ok('3. a marker with nothing after it: objective unchanged, no criteria', r.goal?.objective === objective && r.criteria.length === 0, `${r.goal?.objective} / ${JSON.stringify(r.criteria)}`);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
