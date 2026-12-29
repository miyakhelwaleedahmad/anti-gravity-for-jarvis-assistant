/** What becomes of a goal, from the owner's words to its end (core/goal*.ts): the agents and the model follow a script, and the clock moves only when told: tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { plain, type Case, type Recording } from './recorder.js';

/** What the specialist comes back with: the first one that is left whose words are all in the task. */
interface Work { when?: string[]; says?: string; sure?: number; from?: string[]; checked?: string; fails?: string; code?: string; class?: string; approval?: string; tool?: string; causes?: string[]; tools?: number; found?: string[]; hangs?: boolean; times?: number }
interface Says { when?: string[]; says?: string; fails?: string; times?: number }
type Step =
  | { tool: [string, Record<string, unknown>] } | { create: Record<string, unknown> } | { later: number }
  | { change: Record<string, unknown> } | { restart: 'cut off' | 'stopped' } | { archived: Record<string, unknown> } | { tidy: true };
interface Story { about: string; steps: Step[]; work?: Work[]; model?: Says[]; most?: number }

const MIN = 60_000; const HOUR = 60 * MIN; const DAY = 24 * HOUR;
const J = (o: unknown) => JSON.stringify(o);
const plan = (...tasks: Array<[string, string, string[]?]>) => J(tasks.map(([title, specialist, dependsOn = []]) => ({ title, description: `${title}, please`, specialist, dependsOn })));
const PLANS = ['Write the smallest plan']; const JUDGES = ['You check whether work met']; const NEXT = ['You propose the next milestone'];
const create = (objective: string, more = {}): Step => ({ tool: ['goal_create', { objective, ...more }] });
const status: Step = { tool: ['goal_status', {}] };
const control = (action: string, more = {}): Step => ({ tool: ['goal_control', { action, ...more }] });

export const STORIES: Story[] = [
  { about: 'a plan, its tasks in order, and the end', steps: [create('Compare three laptops and recommend one', { title: 'Laptops' }), status, { tool: ['goal_status', { goal: 'laptops' }] }], model: [{ when: PLANS, says: `Here:\n\`\`\`json\n${plan(['Find laptops', 'research_agent'], ['Work out prices', 'data_agent', ['Find laptops']])}\n\`\`\`` }], work: [{ when: ['Find'], says: 'A, B and C.', from: ['https://a.example', 'https://b.example'], found: ['A is light', 'B is cheap'], checked: 'verified' }, { says: 'B costs least.', sure: 0.9 }] },
  { about: 'no model: one task for the one who fits', steps: [create('Calculate the average of 4 and 8')], work: [{ says: 'The mean is 6.' }] },
  { about: 'plans that cannot be used', steps: [create('Read about tea'), create('Read about rice'), create('Read about salt'), create('Open notepad and write a list')], model: [{ when: PLANS.concat('tea'), says: 'I would rather not.' }, { when: PLANS.concat('rice'), says: plan(['Click', 'pc_agent']) }, { when: PLANS.concat('salt'), says: '{"tasks":[{"title":"a","specialist":"research_agent","dependsOn":["b"]},{"title":"b","specialist":"research_agent","dependsOn":["a"]}]}' }], work: [{ says: 'Done.' }] },
  { about: 'the screen, when the owner allowed it', steps: [create('Open notepad and write a list', { allow_desktop: true })], work: [{ says: 'The list is written.', tools: 3 }] },
  { about: 'words that become criteria', steps: [create('Compare Obsidian and Joplin and recommend one. Success criteria: at least two sources; it names one'), status, control('confirm')], model: [{ when: JUDGES.concat('two sources'), says: '{"met": true, "reason": "There are two."}' }, { when: JUDGES, fails: '503 service unavailable' }], work: [{ says: 'Take Joplin.' }] },
  { about: 'criteria that are not met: planned anew, then met', steps: [create('Pick a framework', { success_criteria: 'names a recommendation' })], model: [{ when: JUDGES, says: '{"met": false, "reason": "No name is given."}', times: 1 }, { when: JUDGES, says: 'Yes: {"met": true, "reason": "It names Axum."}' }], work: [{ says: 'There are many.', times: 1 }, { says: 'Take Axum.' }] },
  { about: 'criteria that are never met', steps: [create('Pick a framework', { success_criteria: 'names a recommendation' }), status, control('resume')], model: [{ when: JUDGES, says: '{"met": false, "reason": "No name is given."}' }], work: [{ says: 'There are many.' }] },
  { about: 'an answer of the judge that is none', steps: [create('Pick a framework', { success_criteria: 'names a recommendation' }), control('confirm', { goal: 'framework' }), status], model: [{ when: JUDGES, says: 'maybe' }], work: [{ says: 'Take Axum.', checked: 'issues' }] },
  { about: 'the other kinds of criteria', steps: [{ create: { kind: 'temporary', objective: 'Read about tea', maxRetries: 1, tasks: [{ title: 'read', specialist: 'research_agent' }], successCriteria: [{ kind: 'min_confidence', description: 'sure enough', value: 0.5 }, { kind: 'sources', description: 'enough sources' }, { kind: 'verified', description: 'checked' }, { kind: 'tasks_completed', description: 'all of it' }] } }, { create: { kind: 'temporary', objective: 'Read about rice', tasks: [{ title: 'rice', specialist: 'research_agent' }], successCriteria: [{ kind: 'verified', description: 'checked' }] } }, { create: { kind: 'temporary', objective: 'Read about salt', maxRetries: 1, tasks: [{ title: 'salt', specialist: 'research_agent' }], successCriteria: [{ kind: 'verified', description: 'checked' }] } }], work: [{ when: ['rice'], says: 'Rice.', checked: 'inconclusive' }, { when: ['salt'], says: 'Salt.', checked: 'issues' }, { says: 'Tea.', sure: 0.7, from: ['https://a.example'], checked: 'verified' }] },
  { about: 'the network fails, and later works', steps: [create('Read about tea'), status, { later: 31_000 }, status], work: [{ fails: 'fetch failed: ECONNRESET', times: 1 }, { says: 'Tea is a drink.', checked: 'verified' }] },
  { about: 'the network fails until there is no try left', steps: [create('Read about tea'), { later: 31_000 }, { later: 3 * MIN }, { later: HOUR }, { later: 2 * HOUR }, { later: 5 * HOUR }, { later: DAY }, { later: DAY }, { later: DAY }, status], work: [{ fails: 'fetch failed: ECONNRESET' }] },
  { about: 'the service is not there', steps: [create('Read about tea'), { later: 61_000 }], work: [{ fails: 'no answer', code: 'MODEL_UNAVAILABLE', causes: ['MODEL_UNAVAILABLE', 'BUDGET_EXCEEDED'], times: 1 }, { says: 'Tea.' }] },
  { about: 'weak evidence', steps: [create('Read about tea'), { later: 31_000 }], work: [{ fails: 'the Verification agent found issues: no sources', class: 'evidence', found: ['tea is green'], times: 1 }, { says: 'Tea.' }] },
  { about: 'nobody answered a question', steps: [create('Send the letter', { allow_desktop: true }), { later: DAY }, status, control('resume')], work: [{ fails: 'send on letter was not answered', code: 'APPROVAL_DENIED', class: 'approval', approval: 'timeout', times: 1 }, { says: 'Sent.' }] },
  { about: 'the owner said no', steps: [create('Send the letter', { allow_desktop: true }), status, control('pause'), control('cancel'), control('cancel'), control('resume')], work: [{ fails: 'send on letter was not approved', code: 'APPROVAL_DENIED', class: 'approval', approval: 'denied' }] },
  { about: 'a permission is missing', steps: [create('Tidy my files'), { tool: ['goal_status', { goal: 'tidy' }] }], work: [{ fails: 'Tool "files" requires permission level 2', code: 'PERMISSION_DENIED' }] },
  { about: 'nobody knows whether it happened', steps: [create('Send the letter')], work: [{ fails: 'TIMEOUT (outcome unknown): click ran past 15 s', tool: 'click' }] },
  { about: 'the model is another one', steps: [create('Fix the test in my project')], work: [{ fails: 'the provider said gemini-x', code: 'MODEL_IDENTITY_UNCONFIRMED' }] },
  { about: 'the check did not come to an end', steps: [create('Read about tea'), control('confirm'), control('resume')], work: [{ fails: 'the Verification agent could not check everything: the check did not finish', code: 'VERIFICATION_INCONCLUSIVE', times: 1 }, { says: 'Tea.' }] },
  { about: 'a step that cannot work', steps: [create('Read about tea'), status], work: [{ fails: 'unknown tool "brew"', times: 1 }, { says: 'Tea.' }] },
  { about: 'it failed after it did something', steps: [create('Send the letter', { allow_desktop: true })], model: [{ when: PLANS, says: plan(['Click send', 'pc_agent']) }], work: [{ fails: 'fetch failed', tools: 2 }] },
  { about: 'something strange, and what waits for it', steps: [create('Read about tea'), status], model: [{ when: PLANS, says: plan(['Read', 'research_agent'], ['Write', 'data_agent', ['Read']]) }], work: [{ fails: 'it broke' }] },
  { about: 'a result without words', steps: [create('Read about tea'), { later: 31_000 }], work: [{ says: '', times: 1 }, { says: 'Tea.' }] },
  { about: 'it is worth a lesson when the second try works', steps: [create('Compare laptops for programming'), { later: 31_000 }, create('Compare laptops for programming at home'), create('Bake bread')], work: [{ fails: 'sources contradict each other', times: 1 }, { says: 'Take B.' }] },
  { about: 'what the owner says about it', steps: [create('Compare laptops for programming'), control('feedback', { value: 'Prefer the official documentation.' }), control('feedback', { value: 'Prefer the official documentation.' }), control('feedback'), create('Compare laptops for programming again')], work: [{ says: 'Take B.' }] },
  { about: 'the same trouble three times', steps: [create('Tidy my music'), create('Tidy my pictures'), create('Tidy my letters'), status], work: [{ fails: 'needs full control mode', code: 'PERMISSION_DENIED' }] },
  { about: 'paused, gone on with and cancelled', steps: [create('Read a long book'), control('pause'), status, control('pause'), { later: HOUR }, control('resume', { goal: 'book' }), control('cancel', { goal: 'nothing like it' }), control('cancel'), status], work: [{ hangs: true, times: 2 }] },
  { about: 'what matters more comes first', steps: [{ create: { kind: 'temporary', objective: 'first', tasks: [{ title: 'one', specialist: 'research_agent' }] } }, create('second', { priority: 9 }), create('third', { priority: 99 }), control('priority', { goal: 'first', value: '7.4' }), control('priority', { goal: 'first', value: 'high' })], most: 1, work: [{ hangs: true, times: 1 }, { says: 'Done.' }] },
  { about: 'three at once', steps: [{ create: { kind: 'temporary', objective: 'Many things', policy: { maxParallelTasks: 3 }, tasks: [...'abcd'].map((title) => ({ title, specialist: 'research_agent' })).concat([{ title: 'e', specialist: 'data_agent', dependsOn: ['a', 'b', 'c', 'd'] } as never]) } }], most: 3, work: [{ says: 'Done.', checked: 'verified' }] },
  { about: 'every hour', steps: [create('Check the site', { schedule: 'every hour' }), { later: 20 * MIN }, status, { later: 40 * MIN }, status, { later: HOUR }, { later: HOUR }, control('cancel', { goal: 'latest' }), { later: 5 * HOUR }, status], work: [{ says: 'It is up.', times: 1 }, { hangs: true, times: 1 }, { says: 'It is up again.' }] },
  { about: 'hours that were missed', steps: [create('Check the site', { schedule: 'every hour', max_tasks: 3 }), { restart: 'stopped' }, { later: 5 * HOUR + 2 * MIN }, { change: { policy: { catchUp: 'none' } } }, { restart: 'stopped' }, { later: 3 * HOUR + 30 * MIN }, status], work: [{ says: 'It is up.' }] },
  { about: 'every weekday at eight, somewhere', steps: [create('Read the news to me', { schedule: 'weekdays at 8am', timezone: 'Asia/Karachi' }), create('Water the plants', { schedule: 'daily at 25' }), create('Water the plants', { kind: 'recurring' }), create('Water the plants', { schedule: 'every 2 hours', timezone: 'Mars/Base' }), create('Water the plants', { schedule: 'daily at 9', timezone: 'Mars/Base' }), { later: 15 * HOUR }, status], work: [{ says: 'Nothing new.' }] },
  { about: 'later, and once', steps: [create('Call the bank', { schedule: 'in 30 minutes' }), create('Call the shop', { schedule: 'once at 2026-12-30T09:00' }), { later: 31 * MIN }, status], work: [{ says: 'Called.' }] },
  { about: 'a last moment that passes', steps: [create('Read about tea', { deadline: 'in 1 hour' }), { later: 61 * MIN }, create('Read about rice', { deadline: 'soon' }), status], work: [{ hangs: true }] },
  { about: 'steps on a long way', steps: [create('Keep JARVIS reliable', { kind: 'permanent', milestones: 'fix the flaky tests; start quicker' }), { tool: ['goal_status', { goal: 'reliable' }] }, { later: DAY }, status, { later: DAY }], model: [{ when: NEXT, says: '{"title": "Use less memory", "successCriteria": ["under 100 MB"]}', times: 1 }, { when: NEXT, says: '{"title": ""}' }, { when: JUDGES, says: '{"met": true, "reason": "90 MB."}' }], work: [{ says: 'Done.' }] },
  { about: 'one step a day', steps: [{ create: { kind: 'permanent', objective: 'Learn Rust', milestones: ['read', 'write'], policy: { maxCyclesPerDay: 1 } } }, status, { later: 11 * HOUR }, { later: 2 * HOUR }, status], work: [{ says: 'Done.' }] },
  { about: 'a long way that does not work', steps: [create('Keep the garden green', { kind: 'permanent', milestones: 'water it' }), { later: DAY }, { later: DAY }, { later: DAY }, status], work: [{ fails: 'it broke' }] },
  { about: 'a long way without steps, and without a model', steps: [create('Keep the garden green', { kind: 'permanent' }), { later: 2 * DAY }, status], work: [] },
  { about: 'no more than was allowed', steps: [{ create: { kind: 'temporary', objective: 'Read two books', budget: { maxTasks: 1 }, tasks: [{ title: 'one', specialist: 'research_agent' }, { title: 'two', specialist: 'research_agent', dependsOn: ['one'] }] } }, control('resume')], work: [{ says: 'Read.' }] },
  { about: 'no more than was allowed for a day', steps: [{ create: { kind: 'temporary', objective: 'Read two books', budget: { tokens: 100, toolCalls: 50, llmCalls: 9, period: 'day' }, tasks: [{ title: 'one', specialist: 'research_agent' }, { title: 'two', specialist: 'research_agent', dependsOn: ['one'] }] } }, status, { later: DAY + 1 }], work: [{ says: 'Read.' }] },
  { about: 'the agents had no more to spend', steps: [create('Read about tea')], work: [{ fails: 'The toolCalls budget is used up', code: 'TOOL_BUDGET_EXHAUSTED' }] },
  { about: 'JARVIS was cut off', steps: [{ create: { kind: 'temporary', objective: 'Read one', tasks: [{ title: 'one', specialist: 'research_agent' }] } }, { create: { kind: 'temporary', objective: 'Click two', tasks: [{ title: 'two', specialist: 'pc_agent', sideEffects: 'possible' }] } }, { create: { kind: 'temporary', objective: 'Read three', tasks: [{ title: 'three', specialist: 'research_agent' }] } }, { archived: { task: 'three', status: 'COMPLETED', says: 'Three is read.' } }, { archived: { task: 'one', status: 'RUNNING', found: ['half of it'] } }, { restart: 'cut off' }, status, control('resume', { goal: 'click' })], most: 3, work: [{ hangs: true, times: 3 }, { says: 'Done now.' }] },
  { about: 'JARVIS ends while it works', steps: [create('Read one'), { restart: 'stopped' }, status], work: [{ hangs: true, times: 1 }, { says: 'Done now.' }] },
  { about: 'what is over is put away', steps: [create('Read about tea'), create('Read about rice', { schedule: 'every day at 9' }), { later: 6 * DAY }, { tidy: true }, { later: 2 * DAY }, { tidy: true }, status], work: [{ says: 'Tea.' }] },
  { about: 'nothing', steps: [status, control('pause'), { tool: ['goal_status', { goal: 'tea' }] }, create('  '), create('x', { kind: 'recurring', schedule: 'in 5 minutes' }), create('Read my key AIzaSyA1234567890abcdefghijklmnopqrstuv0'.replace(/AIza\w+/, 'gsk_' + 'x'.repeat(30)), { schedule: 'in 5 minutes' })], work: [] },
];

export const pursued = (work: string): Recording => ({
  name: 'pursued',
  about: 'What becomes of a goal: plan, tasks, failures, criteria, schedules, restarts and what is told (the agents and the model follow a script)',
  async cases() {
    const { goalManager: gm } = await import('../../core/goalManager.js') as any;
    const { GoalRuntime } = await import('../../core/goalRuntime.js');
    const { ModelGoalPlanner } = await import('../../core/goalPlanner.js');
    const { modelJudge } = await import('../../core/goalVerifier.js');
    const { goalLearning } = await import('../../core/goalLearning.js') as any;
    const { goalTools, goalControlHooks } = await import('../../core/goalTools.js');
    const real = { clock: gm.now, now: Date.now, warn: console.warn, error: console.error, root: process.env['JARVIS_DATA_ROOT'], memory: goalLearning.memory, hooks: { ...goalControlHooks } };
    const cases: Case[] = [];
    let clock = 0;
    Date.now = () => clock; gm.now = () => clock;
    console.warn = console.error = () => {};
    const nap = () => new Promise((r) => setImmediate(r));
    try {
      for (const [n, story] of STORIES.entries()) {
        clock = Date.UTC(2026, 11, 28, 12);
        process.env['JARVIS_DATA_ROOT'] = path.join(work, `goals-${n}`);
        // The one list of goals of this program, as after a start.
        const start = async () => { Object.assign(gm, { initPromise: null, initialized: false }); gm.removeAllListeners(); goalLearning.announced.clear(); await gm.init(); };
        await start();
        const facts: unknown[] = []; const asked: unknown[] = []; const given: unknown[] = []; let events: string[] = [];
        goalLearning.memory = { rememberFact: async (...a: unknown[]) => { facts.push(a); } };
        const used = new Map<unknown, number>();
        const pick = <T extends { when?: string[]; times?: number }>(rules: T[] | undefined, text: string): T | undefined => {
          const rule = (rules ?? []).find((r) => (r.when ?? []).every((w) => text.includes(w)) && (used.get(r) ?? 0) < (r.times ?? Infinity));
          if (rule) used.set(rule, (used.get(rule) ?? 0) + 1);
          return rule;
        };
        const chat = async (req: any) => {
          const text = req.messages.map((m: any) => m.content).join('\n');
          asked.push({ heat: req.temperature, most: req.max_tokens, text });
          const rule = pick(story.model, text);
          if (!rule || rule.fails) throw new Error(rule?.fails ?? 'No key is set');
          return { content: rule.says ?? '' };
        };
        let hanging = 0;
        const archive = new Map<string, unknown>();
        const executor = {
          async run(req: any): Promise<any> {
            given.push({ goal: req.goal.description, task: req.task.title, who: req.task.specialist, budget: req.budget, context: req.context });
            req.onStarted(`root-${req.task.title}`);
            const w = pick(story.work, `${req.task.title} ${req.task.description}`) ?? { fails: 'not in this script' };
            const usage = { llmCalls: 1, toolCalls: w.tools ?? 0, tokens: 100 };
            if (w.hangs) {
              hanging++;
              await new Promise<void>((r) => { if (req.signal.aborted) r(); else req.signal.addEventListener('abort', () => r(), { once: true }); });
              hanging--;
              return { ok: false, failure: { class: 'interrupted', code: 'CANCELLED', message: 'cancelled' }, usage: { llmCalls: 0, toolCalls: 0, tokens: 0 } };
            }
            const result = { status: 'COMPLETED', summary: w.says ?? '', confidence: w.sure ?? 0.8, findings: w.found ?? [], sources: (w.from ?? []).map((url) => ({ title: url.slice(8), url })), agent: req.task.specialist, finishedAt: clock, ...(w.checked ? { verification: { verdict: w.checked, note: '' } } : {}) };
            if (w.fails) return { ok: false, usage, ...(w.found ? { result } : {}), failure: { message: w.fails, ...(w.code ? { code: w.code } : {}), ...(w.class ? { class: w.class } : {}), ...(w.approval ? { approval: w.approval } : {}), ...(w.tool ? { tool: w.tool } : {}), ...(w.causes ? { causes: w.causes } : {}) } };
            return result.summary ? { ok: true, result, usage } : { ok: false, result, usage, failure: { class: 'evidence', message: 'the agent finished without a result' } };
          },
          inspectPrevious: (root: string) => archive.get(root) as any,
        };
        let rt: any;
        const begin = async () => {
          rt = new GoalRuntime({ manager: gm, executor, planner: new ModelGoalPlanner(chat as never), judge: modelJudge(chat as never), learning: goalLearning.hooks(), maxConcurrent: story.most ?? 2, stopWaitMs: 2_000, ownerId: 'here:1:x' });
          goalControlHooks.confirm = (id) => rt.confirmGoal(id);
          goalControlHooks.feedback = (goal, text) => goalLearning.feedback(goal, text);
          rt.on('event', (e: any) => events.push(`${e.type}: ${e.text}`));
          return rt.start();
        };
        const settle = async () => {
          for (let quiet = 0; quiet < 5;) {
            await rt.tick(); await nap();
            quiet = rt.jobs.size > hanging || rt.ticking || rt.wakePending ? 0 : quiet + 1;
          }
        };
        const names = new Map<string, string>();
        const tidy = (v: unknown): any => {
          for (const g of gm.listGoals({}).concat(gm.archivedGoals(99))) {
            if (!names.has(g.id)) names.set(g.id, `<goal ${names.size + 1}>`);
          }
          let text = JSON.stringify(v ?? null);
          for (const [id, name] of names) text = text.split(id).join(name);
          return JSON.parse(text.replace(/\b(?:task|ms|crit|lesson|att|tgoal|pgoal|rgoal)_[0-9a-z]+_[0-9a-z]+\b/g, '<id>'));
        };
        const after = (t: unknown) => (typeof t === 'number' ? (t - clock) / 1000 : undefined);
        const goals = () => gm.listGoals({}).map((g: any) => ({
          title: g.description, objective: g.objective, kind: g.kind, status: g.status, waits: g.waitingFor, blocked: g.blockedReason, outcome: g.outcome, priority: g.priority, retries: g.retries, cycles: g.cycles, bad: g.consecutiveFailures, next: after(g.nextRunAt), last: after(g.lastRunAt),
          usage: g.usage && [g.usage.tasks, g.usage.llmCalls, g.usage.toolCalls, g.usage.tokens], plan: g.planSummary, progress: g.progress && [g.progress.percent, g.progress.note], lessons: g.lessonsUsed?.length, parent: g.parentGoalId, key: g.instanceKey, budget: g.budget, policy: g.policy && { ...g.policy, deadline: after(g.policy.deadline) }, schedule: g.schedule,
          criteria: g.successCriteria?.map((c: any) => [c.kind, c.description, c.met ?? null, c.evidence ?? null]), milestones: g.milestones?.map((m: any) => [m.title, m.status, m.evidence ?? null, m.proposed ?? false, m.successCriteria.map((c: any) => [c.description, c.met ?? null, c.evidence ?? null])]),
          tasks: g.tasks?.map((t: any) => ({ title: t.title, about: t.description, who: t.specialist, status: t.status, acts: t.sideEffects, tries: [t.attempts, t.maxAttempts], waits: t.waitingFor, next: after(t.nextAttemptAt), held: !!t.lease, partial: t.checkpoint?.partial, result: t.result && [t.result.summary, t.result.origin], failures: t.failures.map((f: any) => [f.class, f.message, f.action, f.advice ?? null, f.signature ?? null, !!f.issueId]) })),
          history: (g.history ?? []).map((h: any) => `${h.event}: ${h.reason}${h.to ? ` [${h.from} > ${h.to}]` : ''}`),
        }));
        const steps: unknown[] = []; let before = '';
        await begin();
        for (const step of story.steps) {
          let said: unknown;
          if ('tool' in step) said = await goalTools.find((t) => t.name === step.tool[0])!.execute(step.tool[1] as never, {} as never);
          else if ('create' in step) await gm.createManagedGoal(step.create);
          else if ('later' in step) clock += step.later;
          else if ('change' in step) Object.assign(gm.listGoals({ kinds: ['recurring', 'permanent', 'temporary'] })[0], step.change);
          else if ('archived' in step) archive.set(`root-${step.archived['task']}`, { status: step.archived['status'], findings: step.archived['found'] ?? [], ...(step.archived['says'] ? { result: { status: 'COMPLETED', summary: step.archived['says'], confidence: 0.8, findings: [], sources: [], agent: 'archived', finishedAt: clock } } : {}) });
          else if ('tidy' in step) { said = (await gm.archiveFinished()).length; }
          else if ('restart' in step) {
            if (step.restart === 'stopped') await rt.stop();
            else { await gm.flush(); rt.started = false; clearInterval(rt.maintTimer); clearTimeout(rt.timer); hanging = 0; }
            await start(); said = await begin();
          }
          const text = typeof said === 'string' && said.startsWith('{') ? JSON.parse(said) : said;
          await settle();
          const all = J(tidy(goals()));
          steps.push(tidy({ ...(said === undefined ? {} : { said: text }), told: events, ...(all === before ? { goals: 'as before' } : { goals: goals() }), given: given.splice(0), asked: asked.splice(0), kept: facts.splice(0), wakes: Math.min(300, ((rt.nextWakeAt ?? clock) - clock) / 1000) }));
          before = all; events = [];
        }
        await rt.stop();
        const file = JSON.parse(fs.readFileSync(path.join(process.env['JARVIS_DATA_ROOT']!, 'data', 'runtime', 'goals.json'), 'utf8'));
        cases.push({ in: story, out: plain({ steps, lessons: tidy(file.lessons.map((l: any) => [l.source, l.text, l.evidence ?? null, l.failureClass ?? null, l.specialist ?? null, l.applied, l.successesAfter, l.failuresAfter])), kept: Object.keys(file).sort(), secret: /gsk_x/.test(J(file)) }, work) });
      }
    } finally {
      Date.now = real.now; gm.now = real.clock; console.warn = real.warn; console.error = real.error; goalLearning.memory = real.memory; Object.assign(goalControlHooks, real.hooks);
      if (real.root === undefined) delete process.env['JARVIS_DATA_ROOT']; else process.env['JARVIS_DATA_ROOT'] = real.root;
      Object.assign(gm, { initPromise: null, initialized: false }); gm.removeAllListeners(); await gm.init();
    }
    return cases;
  },
});
