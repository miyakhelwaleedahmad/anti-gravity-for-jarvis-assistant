/** Agents and goals: who may do what, when work is split, how a failure is treated, when something runs again (core/agents/, core/goal*.ts): tests/record/recorder.ts. */

import { plain, type Case, type Recording } from './recorder.js';

const NOW = Date.UTC(2026, 11, 28, 12);
const iso = (t: number | undefined) => (t === undefined ? null : new Date(t).toISOString());

export const agents = (work: string): Recording => ({
  name: 'agents',
  about: 'Agents: which tools each kind may use, what a child may get, when work is split, and the limits',
  async cases() {
    const p = await import('../../core/agents/permissions.js');
    const { decideSpawn } = await import('../../core/agents/spawnPolicy.js');
    const { configWarnings, loadAgentLimits } = await import('../../core/agents/config.js');
    const { SPECIALIST_ROLES } = await import('../../core/agents/specialists.js');
    const { chooseSpecialist } = await import('../../core/agents/jarvisAgents.js');
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js');
    const text = await import('../../core/agents/similarity.js');
    const cases: Case[] = [];
    const root = p.rootScope(toolRegistryV2);
    cases.push({ in: 'what JARVIS may hand down', out: root });
    const scopes = Object.fromEntries(SPECIALIST_ROLES.map((r) => [r.role, p.deriveChildScope({ parent: root, role: { tools: r.tools, maxRisk: r.maxRisk, canSpawn: r.canSpawn }, depthAllowsSpawn: true, registry: toolRegistryV2 })]));
    for (const r of SPECIALIST_ROLES) { const { behavior: _b, ...rest } = r; cases.push({ in: { role: r.role }, out: { ...rest, gets: scopes[r.role] } }); }
    // Every tool and action, for each kind of agent.
    for (const tool of toolRegistryV2.getAll()) for (const action of [undefined, ...Object.keys(tool.meta?.actions ?? {})]) {
      const args = { ...(action ? { action } : {}), target: 'notepad', path: 'notes.txt', url: 'https://example.com', command: 'git status' };
      const checks = Object.fromEntries(Object.entries(scopes).map(([role, s]) => { const c = p.checkCall(s.scope, tool.name, args, toolRegistryV2); return [role, c.allowed ? `may, risk ${c.risk}` : c.reason]; }));
      const all = new Set(Object.values(checks));
      cases.push({ in: { tool: tool.name, ...(action ? { action } : {}) }, out: all.size === 1 ? [...all][0] : checks });
    }
    for (const wish of [{ allowedTools: ['web_search'] }, { allowedTools: ['control_system'] }, { allowedTools: ['files:list'] }, { allowedTools: ['files'] }, { requested: { maxRisk: 4 } }, { requested: { maxRisk: 0 } }, { requested: { canSpawn: true } }, { requested: { canSpawn: false } }, { allowedTools: ['enable_full_control_session', 'git_push', 'make_coffee'] }] as any[]) {
      const parent = scopes['research_agent']!.scope;
      cases.push({ in: { childOf: 'research_agent', wants: wish }, out: p.deriveChildScope({ parent, role: { tools: root.tools, maxRisk: 3, canSpawn: true }, ...wish, depthAllowsSpawn: true, registry: toolRegistryV2 }) });
    }
    const env = { ownTask: 'compare three laptops', ownCapabilities: ['web'], canSpawn: true, childSlotsLeft: 5, globalSlotsLeft: 20, concurrency: 4, llmCallsLeft: 40, toolCallsLeft: 120, allowedChildRoles: ['web_researcher', 'reader'], knownRoles: ['web_researcher', 'reader', 'coder'], activeTasks: [], finishedResults: [] };
    const part = (description: string, more = {}) => ({ description, role: 'web_researcher', estimatedUnits: 2, ...more });
    const three = [part('prices of laptop A'), part('prices of laptop B'), part('reviews of laptop C')];
    for (const [about, subtasks, more] of [
      ['three parts', three, {}], ['one small part', [part('look it up', { estimatedUnits: 1 })], {}], ['its own whole task', [part('compare three laptops'), part('prices of laptop B')], {}], ['one after another', [three[0], { ...three[1], dependsOn: [0] }], {}],
      ['no slot', three, { childSlotsLeft: 0 }], ['two slots', three, { childSlotsLeft: 2 }], ['too deep', three, { canSpawn: false }], ['the system is full', three, { globalSlotsLeft: 0 }], ['nothing left to spend', three, { llmCallsLeft: 0, toolCallsLeft: 0 }],
      ['already running', three, { activeTasks: [{ taskId: 't9', role: 'web_researcher', description: 'prices of laptop A' }] }], ['already done', three, { finishedResults: [{ taskId: 't8', status: 'COMPLETED', role: 'web_researcher', data: { taskDescription: 'prices of laptop B' } }] }],
      ['nobody of that kind', [part('write code', { role: 'coder', capabilities: ['code'] }), three[0]], {}], ['nothing', [], {}],
    ] as any[]) cases.push({ in: { split: about, subtasks, given: more }, out: decideSpawn({ subtasks }, { ...env, ...more }) });
    for (const set of [{}, { JARVIS_AGENT_MAX_DEPTH: '99', JARVIS_AGENT_MAX_CHILDREN: '0', JARVIS_AGENT_BUDGET_TOKENS: 'many', JARVIS_AGENT_MAX_RETRIES: '2' }]) cases.push({ in: { limits: set }, out: { ...loadAgentLimits(set as never), warnings: [...configWarnings] } });
    loadAgentLimits();
    for (const said of ['research the best laptop', 'fix the bug in my code', 'open notepad and type hello', 'check whether this is true', 'summarise this page', 'plan my week', 'analyse these numbers', '']) cases.push({ in: { whoFor: said }, out: chooseSpecialist(said) });
    for (const [a, b] of [['prices of laptop A', 'the price of laptop A'], ['cats', 'dogs'], ['', ''], ['Find the news', 'find news']]) cases.push({ in: { alike: [a, b] }, out: Math.round(text.similarity(a!, b!) * 1e6) / 1e6 });
    return cases.map((c) => ({ in: c.in, out: plain(c.out, work) }));
  },
});

const FAILURES: any[] = [
  { message: 'fetch failed' }, { message: 'HTTP 429 rate limit' }, { code: 'RATE_LIMITED', message: 'x' }, { code: 'APPROVAL_DENIED', message: 'not approved' }, { approval: 'timeout', message: 'no answer' }, { approval: 'unavailable', message: 'nobody there' }, { approval: 'denied', message: 'no' },
  { code: 'PERMISSION_DENIED', message: 'needs full control mode' }, { message: 'sources contradict each other' }, { code: 'NOT_A_SPECIALIST', message: 'unknown' }, { message: 'JARVIS was restarted' }, { code: 'MODEL_UNAVAILABLE', message: 'no answer' }, { code: 'MODEL_IDENTITY_UNCONFIRMED', message: 'x' },
  { code: 'TOOL_BUDGET_EXHAUSTED', message: 'spent' }, { code: 'BUDGET_EXCEEDED', message: 'spent', causes: ['BUDGET_EXCEEDED', 'MODEL_UNAVAILABLE'] }, { code: 'VERIFICATION_INCONCLUSIVE', message: 'x' }, { code: 'DEPENDENCY_FAILED', message: 'depends on a that ended' }, { message: 'something strange' }, { code: 'TIMED_OUT', message: 'ran past its budget' },
];

export const goals = (): Recording => ({
  name: 'goals',
  about: 'Goals: allowed changes, how a failure is treated, plans that are refused, and when something runs again',
  async cases() {
    const life = await import('../../core/goalLifecycle.js');
    const { backoffMs, classifyFailure, decideRecovery } = await import('../../core/goalRecovery.js');
    const when = await import('../../core/goalSchedule.js');
    const planner = await import('../../core/goalPlanner.js');
    const { OUTCOME_UNKNOWN_MARK } = await import('../../core/outcomeUnknown.js');
    const cases: Case[] = [];
    const STATES = ['pending', 'planning', 'ready', 'executing', 'in_progress', 'waiting', 'retry', 'paused', 'blocked', 'failed', 'completed', 'cancelled', 'expired', 'nonsense'] as any[];
    for (const from of STATES) cases.push({ in: { goalFrom: from }, out: Object.fromEntries(STATES.map((to) => [to, life.goalTransitionProblem(from, to) ?? 'may'])) });
    const TASKS = ['pending', 'ready', 'running', 'waiting', 'retry', 'completed', 'failed', 'blocked', 'cancelled', 'needs_review'] as any[];
    for (const from of TASKS) cases.push({ in: { taskFrom: from }, out: TASKS.filter((to) => life.canTransitionTask(from, to)) });
    for (const args of [{}, { kind: 'permanent' }, { kind: 'recurring' }, { kind: 'x' }, { schedule: 'daily at 8' }, { kind: 'temporary', schedule: 'daily' }]) cases.push({ in: { kindFrom: args }, out: life.goalKindFromArgs(args) });

    for (const failure of [...FAILURES, { message: `${OUTCOME_UNKNOWN_MARK} it may still finish` }]) for (const [attempts, sideEffects, toolCalls] of [[1, 'none', undefined], [3, 'none', 2], [1, 'possible', 0], [1, 'possible', 2]] as const) {
      const cls = classifyFailure(failure);
      const task = { id: 't', title: 'look', attempts, maxAttempts: 3, sideEffects } as never;
      const d = decideRecovery({ task, failure, cls, ...(toolCalls === undefined ? {} : { toolCalls }), now: NOW });
      const { signature, nextAttemptAt, ...rest } = d;
      cases.push({ in: { failure, attempts, sideEffects, toolCalls: toolCalls ?? null }, out: { class: cls, ...rest, ...(nextAttemptAt ? { againAfterMs: nextAttemptAt - NOW } : {}), signature: (signature as any)?.key ?? signature } });
    }
    cases.push({ in: { waitBeforeTry: [1, 2, 3, 4, 5, 9] }, out: [1, 2, 3, 4, 5, 9].map((n) => backoffMs(n)) });

    const SCHEDULES: any[] = [
      { type: 'once', at: NOW + 1000 }, { type: 'once', at: NOW - 1 }, { type: 'interval', everyMs: 3_600_000 }, { type: 'interval', everyMs: 1000 }, { type: 'interval', everyMs: 90_000, startAt: NOW + 5000 }, { type: 'daily', time: '09:00', timezone: 'Asia/Karachi' }, { type: 'daily', time: '17:30', timezone: 'Asia/Karachi', weekdays: [1, 5] },
      { type: 'daily', time: '25:00' }, { type: 'daily', time: '9:5' }, { type: 'daily', time: '09:00', timezone: 'Mars/Base' }, { type: 'daily', time: '09:00', timezone: 'UTC', weekdays: [] }, { type: 'daily', time: '00:00', timezone: 'UTC' }, { type: 'weekly' }, undefined,
    ];
    for (const s of SCHEDULES) {
      const problem = when.scheduleProblem(s);
      cases.push({ in: { schedule: s ?? null, now: iso(NOW) }, out: JSON.parse(JSON.stringify({ problem: problem ?? null, ...(problem || !s ? {} : { next: iso(when.nextRunAfter(s, NOW, NOW - 3_600_000)), missedInThreeDays: when.dueTimesBetween(s, NOW - 3 * 86_400_000, NOW, NOW - 10 * 86_400_000, 5).map(iso) }), said: when.describeSchedule(s) })) });
    }
    // The clocks change: a time that does not exist, and one that comes twice.
    for (const [zone, y, mo, d, h, mi] of [['Europe/Berlin', 2026, 3, 29, 2, 30], ['Europe/Berlin', 2026, 10, 25, 2, 30], ['America/New_York', 2026, 3, 8, 2, 30], ['Asia/Karachi', 2026, 6, 1, 0, 0]] as const) cases.push({ in: { localTime: [zone, y, mo, d, h, mi] }, out: iso(when.zonedTime(y, mo, d, h, mi, zone)) });

    const goal = (more = {}) => ({ id: 'g', description: 'find the best laptop', objective: 'find the best laptop', policy: { allowDesktop: false }, ...more }) as never;
    const task = (title: string, more = {}) => ({ title, description: title, specialist: 'research_agent', dependsOn: [], sideEffects: 'none', ...more }) as never;
    const allowed = planner.allowedSpecialists(goal());
    cases.push({ in: { mayWorkOn: 'a goal without the screen' }, out: allowed }, { in: { mayWorkOn: 'a goal with the screen' }, out: planner.allowedSpecialists(goal({ policy: { allowDesktop: true } })) });
    for (const [about, tasks] of [['one', [task('a')]], ['none', []], ['seven', 'abcdefg'.split('').map((t) => task(t))], ['twice the same', [task('a'), task('a')]], ['no words', [task('')]], ['somebody unknown', [task('a', { specialist: 'cook' })]], ['the screen', [task('a', { specialist: 'pc_agent' })]], ['waits for nobody', [task('a', { dependsOn: ['z'] })]], ['a circle', [task('a', { dependsOn: ['b'] }), task('b', { dependsOn: ['a'] })]], ['in order', [task('a'), task('b', { dependsOn: ['a'] })]]] as Array<[string, never[]]>) cases.push({ in: { plan: about, tasks }, out: planner.planProblem(tasks, allowed) ?? 'good' });
    for (const [objective, advice] of [['find the best laptop', []], ['open notepad and write a list', ['notepad was closed']], ['fix the failing test in my project', []]] as Array<[string, string[]]>) cases.push({ in: { withoutModel: objective, advice }, out: planner.fallbackPlan({ goal: goal({ objective, description: objective }), lessons: [], advice, done: [] }, 'no model') });
    // Every time here is a fixed one, so it stays as it is.
    return cases.map((c) => JSON.parse(JSON.stringify(c)) as Case);
  },
});
