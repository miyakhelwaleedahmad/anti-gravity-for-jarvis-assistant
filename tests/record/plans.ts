/** Plans and what becomes of them: graphs, failures, the reply (core/): tests/record/recorder.ts. */

import { answer, plain, type Case, type Recording } from './recorder.js';

const J = (o: unknown) => JSON.stringify(o);
type Call = [string, Record<string, unknown> | string];

interface Plan { about: string; goal: string; calls: Call[]; /** What each run of a tool gives: text, or a failure after "!". */ gives?: Record<string, string[]> }
const PLANS: Plan[] = [
  { about: 'one step', goal: 'search for cats', calls: [['web_search', { query: 'cats' }]], gives: { web_search: ['found'] } },
  { about: 'three at once, a fourth waits its turn', goal: 'look at four things', calls: [['get_weather', { location: 'a' }], ['web_search', { query: 'b' }], ['read_file', { filePath: 'c' }], ['search_memory', { query: 'd' }]] },
  { about: 'one after another', goal: 'find and write', calls: [['web_search', { query: 'a' }], ['write_file', { filePath: 'a.txt', content: 'x', _depends_on: [0] }], ['read_file', { filePath: 'a.txt', _depends_on: [1] }]] },
  { about: 'the first fails, what waits for it never runs', goal: 'find and write', calls: [['web_search', { query: 'a' }], ['write_file', { filePath: 'a.txt', content: 'x', _depends_on: [0] }], ['get_weather', { location: 'a' }]], gives: { web_search: ['!WEB_KEY is not set'] } },
  { about: 'fails twice, then works', goal: 'search', calls: [['web_search', { query: 'a' }]], gives: { web_search: ['!socket hang up', '!socket hang up', 'found'] } },
  { about: 'fails for good', goal: 'search', calls: [['web_search', { query: 'a' }]], gives: { web_search: ['!socket hang up', '!socket hang up', '!socket hang up', '!socket hang up'] } },
  { about: 'a circle', goal: 'x', calls: [['web_search', { query: 'a', _depends_on: [1] }], ['read_file', { filePath: 'a', _depends_on: [0] }]] },
  { about: 'waits for itself and for a step that is not there', goal: 'x', calls: [['web_search', { query: 'a', _depends_on: [0, 7, -1] }]] },
  { about: 'arguments that are no JSON', goal: 'x', calls: [['web_search', '{query: cats']] },
  { about: 'an unknown tool and an empty call', goal: 'x', calls: [['make_coffee', {}], ['get_system_info', {}]] },
  { about: 'only an unknown tool', goal: 'x', calls: [['make_coffee', { sugar: 1 }]] },
  { about: 'play means play', goal: 'open youtube and play a song of Sanam', calls: [['youtube_search', { query: 'Sanam' }]] },
  { about: 'a required argument is missing', goal: 'weather', calls: [['get_weather', {}]] },
  { about: 'it may have happened: not tried again', goal: 'search', calls: [['web_search', { query: 'a' }]], gives: { web_search: ['!TIMEOUT (outcome unknown): JARVIS stopped waiting for it after 5 seconds', 'found'] } },
  { about: 'no right to it, and then it works', goal: 'read', calls: [['read_file', { filePath: 'a' }]], gives: { read_file: ['!EPERM: operation needs a permission', 'found'] } },
  { about: 'the first one is wanted', goal: 'play the first song of Sanam', calls: [['youtube_search', { query: 'Sanam', open: 'first' }]] },
  { about: 'write and delete the same file', goal: 'x', calls: [['write_file', { filePath: 'a.txt', content: 'x' }], ['control_file', { action: 'delete', path: 'a.txt' }]] },
];

/** Failures as tools and Windows say them. */
const FAILURES: Array<[string, Record<string, unknown>, string]> = [
  ...['TIMEOUT after 30000ms', 'connect ECONNREFUSED 127.0.0.1:3000', 'getaddrinfo ENOTFOUND example.com', 'rate limit reached', 'fetch failed', 'ABORTED', 'Unknown tool', 'Tool "x" is not registered', 'Missing required argument: "query"', 'Argument "query" expects type "string" but got "number"', 'Unexpected token in JSON',
    'PERMISSION_DENIED: control_app close needs full control mode (risk level 2).', 'APPROVAL_DENIED: Action cancelled by user: files delete was not approved.', 'RISK_REFUSED: Refused by safety policy: JARVIS never force-pushes.', 'RATE_LIMITED: Too many calls this minute', 'VERIFICATION_FAILED: no window appeared',
    'No open application matches "word"', "ENOENT: no such file or directory, open 'C:\\\\a.txt'", 'EACCES: permission denied', 'File not found: a.txt', 'Error: it broke', 'the tool failed: no idea', 'something nobody has seen before', '', 'SERPER_API_KEY is not set', 'JARVIS\'s Chrome is not running'].map((e) => ['web_search', { query: 'a' }, e] as [string, Record<string, unknown>, string]),
  ['browser_navigate', { url: 'http://localhost:3000' }, 'net::ERR_CONNECTION_REFUSED at http://localhost:3000/'], ['dev', { action: 'start_server', project: 'p' }, 'Port 3000 is already in use'], ['browser_tab', { action: 'switch', tab: 'mail' }, 'No open tab matches "mail"'],
  ['read_file', { filePath: 'notes.txt' }, 'notes.txt does not exist.'], ['control_app', { action: 'close', target: 'word' }, 'No open application matches "word"'], ['open_app', { target: 'word' }, 'Target is not in the open_app allowlist.'], ['control_process', { action: 'kill', target: 'x' }, 'Access denied'],
];

export const plans = (work: string): Recording => ({
  name: 'plans',
  about: 'Plans: which steps wait for which, how they run, how a failure is read and what is done about it',
  async cases() {
    const { TaskGraphBuilder, taskGraphEngine } = await import('../../core/taskGraphEngine.js');
    const { reflectionEngine } = await import('../../core/reflectionEngine.js');
    const { plannerIntelligence } = await import('../../core/plannerIntelligence.js');
    const { diagnose, sectionsFor } = await import('../../core/stepRecovery.js');
    const { limitRetriesToReadOnlyTools } = await import('../../core/orchestrator.js');
    const { agentMemory } = await import('../../memory/agentMemory.js');
    const { modelRouter } = await import('../../bridge/modelRouter.js') as any;
    const { chat } = modelRouter;
    // A failure nobody knows is shown to a model: what it is asked, and what is made of its answer.
    let advice: string | undefined;
    const askedModel: unknown[] = [];
    modelRouter.chat = async (request: any) => {
      askedModel.push(request.messages);
      if (advice === undefined) throw new Error('no model');
      return { content: advice };
    };
    const engine = taskGraphEngine as any;
    [engine.BASE_RETRY_DELAY_MS, engine.MIN_TOOL_GAP_MS] = [4, 0]; // the waits are part of the plan's timing, not of its answer
    const calls = (list: Call[]) => list.map(([name, args]) => ({ function: { name, arguments: typeof args === 'string' ? args : J(args) } }));
    const short = (n: any) => ({ id: n.id, tool: n.tool, args: n.args, waitsFor: n.dependencies, status: n.status, tries: n.retryCount, mayTry: n.maxRetries, ...(n.result ? { result: n.result } : {}), ...(n.error ? { error: n.error, kind: n.errorType } : {}), ...(n.blockedBy ? { blockedBy: n.blockedBy } : {}) });
    const judged = (r: any) => ({ ...r, failedNodes: r.failedNodes.map((n: any) => n.id), succeededNodes: r.succeededNodes.map((n: any) => n.id), failureSignatures: undefined });

    const cases: Case[] = [];
    for (const plan of PLANS) {
      cases.push({ in: plan, out: plain(await answer(async () => {
        engine._graphRetryCount.clear();
        const graph = TaskGraphBuilder.fromToolCalls(plan.goal, calls(plan.calls));
        limitRetriesToReadOnlyTools(graph);
        const built = [...graph.nodes.values()].map(short);
        const before = await reflectionEngine.preExecutionCheck(graph);
        const valid = plannerIntelligence.validatePlan(graph);
        const gives = Object.fromEntries(Object.entries(plan.gives ?? {}).map(([k, v]) => [k, [...v]]));
        const ran: string[] = [];
        if (before.verdict !== 'rejected') {
          await taskGraphEngine.execute(graph, async (tool, args) => {
            ran.push(`${tool} ${J(args)}`);
            const given = gives[tool]?.shift() ?? 'done';
            if (given.startsWith('!')) throw new Error(given.slice(1));
            return given;
          });
        }
        const { graphId: _g, durationMs: _d, ...summary } = taskGraphEngine.getExecutionSummary(graph);
        return { built, before, valid, ran, after: [...graph.nodes.values()].map(short), summary, said: taskGraphEngine.getGraphSummary(graph).replace(graph.id, '<graph>'), judged: judged(await reflectionEngine.reflect(graph, agentMemory)) };
      }), work) });
    }
    for (const [tool, args, error] of FAILURES) {
      cases.push({ in: { failed: tool, args, error }, out: plain(await answer(async () => {
        const graph = TaskGraphBuilder.fromToolCalls('do it', calls([[tool, args]]));
        const node = [...graph.nodes.values()][0]!;
        Object.assign(node, { status: 'failed', error, retryCount: 1 });
        graph.status = 'failed';
        return {
          judged: judged(await reflectionEngine.reflect(graph, agentMemory)), repair: diagnose(node), looksAgainAt: sectionsFor(tool),
          instead: plannerIntelligence.generateAlternatives(node),
        };
      }), work) });
    }
    for (const said of [undefined, '{"class":"network_error","strategy":"retry_with_delay","context":"the line is slow"}', '```json\n{"class":"plan_error","strategy":"replan","context":"use another tool"}\n```', '{"class":"nonsense","strategy":"format_disk"}', 'I do not know',
      '<think>{"failureClass":"tool_error"}</think>Here: {"failureClass":"network_error","repairStrategy":"retry_with_delay","context":"the line is slow"}', '{"failureClass":"plan_error","repairStrategy":"replan","context":"use another tool"}', '{"failureClass":"unknown","repairStrategy":"abort"}', '{"failureClass":"outcome_unknown","repairStrategy":"retry_same"}']) {
      advice = said; askedModel.length = 0;
      cases.push({ in: { failed: 'web_search', error: 'something nobody has seen before', modelSays: said ?? null }, out: plain(await answer(async () => {
        const graph = TaskGraphBuilder.fromToolCalls('do it', calls([['web_search', { query: 'a' }]]));
        Object.assign([...graph.nodes.values()][0]!, { status: 'failed', error: 'something nobody has seen before', retryCount: 1 });
        const result = judged(await reflectionEngine.reflect(graph, agentMemory));
        return { asked: [...askedModel], judged: result };
      }), work) });
    }
    modelRouter.chat = chat;
    // New plans for the same words: at most so many.
    engine._graphRetryCount.clear();
    cases.push({ in: { newPlansForTheSameWords: 4 }, out: [1, 2, 3, 4].map(() => taskGraphEngine.canReplan('again')) });
    engine._graphRetryCount.clear();
    return cases;
  },
});

const step = (tool: string, status: string, acted: boolean, more: Record<string, unknown> = {}) => ({ tool, status, acted, ...more });
const checked = { verification: { status: 'verified', evidence: 'the file is there.' } };
const unsure = { verification: { status: 'unverifiable', evidence: 'no page access' } };
const STEPS: Record<string, any[]> = {
  nothing: [], 'only read': [step('web_search', 'done', false)], 'done and checked': [step('write_file', 'done', true, checked)], 'done, not checked': [step('control_app', 'done', true, unsure)],
  'command, exit 0': [step('run_command', 'done', true, { result: 'Exit code: 0\nOutput: ok' })], 'command, exit 1': [step('run_command', 'done', true, { result: 'Exit code: 1' })],
  'one checked, one never ran': [step('write_file', 'done', true, checked), step('git', 'skipped', true)], 'one failed': [step('files', 'failed', true, { error: 'x' })], 'checked and not checked': [step('write_file', 'done', true, checked), step('control_app', 'done', true)],
};
const CLAIMS = ['Done, sir.', 'I have deleted the file, sir.', 'I sent the email.', 'The file is 3 lines long, sir.', 'I could not do that, sir.', 'All tests passed.', "I'll do it now.", 'The email was sent.', 'What should I call it?', 'Opened. Closed. Finished.'];
const ASKED = ['delete old.txt', 'send an email to Ali', 'what is in the file', 'npm test', 'close it'];

const STREAMS = ['One. Two. Three. Four. Five.', 'A short one.', '<think>hmm. so.</think>The answer is 4, sir. That is all.', '**Bold** and `code`, sir.\n- first\n- second\n\nEnd.', 'No full stop at the end', 'Dr. Smith said 3.5 is enough. Yes! Really? Of course.', '[tool: web_search] I looked it up, sir. It is true.', '{"name":"web_search","arguments":{}}', ''];
const SPOKEN = ['See https://www.youtube.com/watch?v=1&x=2 for it.', 'Open www.example.com/a_b, sir.', 'It runs at 127.0.0.1:34759/about now.', 'github.com and notes.txt stay.', 'the search_memory tool', '# Title\n\n1. one\n2. two', '[a link](https://a.b/c)', 'a - b - c', 'C:\\Users\\me\\a.txt', 'mail me@example.com:25/x', 'One. Two. Three. Four.', '   ', '```js\ncode\n```', 'Tabs: Cats - YouTube.', 'GitHub.com, sir. LOCALHOST:3000/a.'];

/** Answers of search_memory (core/tools/memoryTool.ts). */
const MEMORY = [
  '1. [importance: 5, id: a1, from you] User LIKES tea\n2. [importance: 5, id: a2, from you] User LIVES_IN Lahore (Update: User LIVES_IN Karachi)\n3. [importance: 1, id: a3, from research] Research (2026-12-01) "tea": Tea is old.\nReally.',
  '1. [importance: 5, id: b1, before: from you until 2026-10-01] User WORKS_AT Acme\n2. [importance: 5, id: b2, from a talk] User HAS_CAT Mimi\n3. [importance: 5, id: b3, from a talk] something said\n4. [importance: 5, id: b4, from you] User LIKES tea\n5. [importance: 5, id: b5, from you] User OWNS a car\n6. [importance: 5, id: b6, from you] User PLAYS chess',
  '1. [importance: 2, id: c1, from research] Research (2026-12-01) "tea": Tea is old and good. Is it?\n2. [importance: 2, id: c2, from research] Another note.', '1. [importance: 2, id: d1, from you] ' + 'a long note '.repeat(30),
  '1. [importance: 5, id: e1, from you] a list\n7. [importance: 5, id: e7, from you] inside it\n2. [importance: 5, id: e2, from research] Tea IS_A drink',
  'Error: the memory is closed',
];

export const replies = (work: string): Recording => ({
  name: 'replies',
  about: 'What JARVIS may say: a claim held against the steps, a reply spoken in pieces, results in words',
  async cases() {
    const honesty = await import('../../core/actionHonesty.js');
    const text = await import('../../core/spokenText.js');
    const { verificationFailedReply, withCheck } = await import('../../core/verifiers.js');
    const said = await import('../../core/voiceSummaries.js');
    const reply = await import('../../core/replyText.js');
    const { orchestrator } = await import('../../core/orchestrator.js') as any;
    const { plainReason } = await import('../../core/selfJudgement.js');
    const cases: Case[] = [];
    for (const [name, steps] of Object.entries(STEPS)) {
      const evidence = honesty.gatherEvidence(steps);
      cases.push({ in: { steps }, out: { about: name, sorted: Object.fromEntries(Object.entries(evidence).map(([k, v]) => [k, (v as any[]).map((s) => s.tool)])), asItComes: honesty.streamable(evidence), toTheModel: honesty.evidenceNote(evidence), inOwnWords: honesty.honestSummary(evidence) } });
      for (const claim of CLAIMS) for (const asked of ASKED) {
        const out = honesty.checkReply(claim, evidence, asked);
        if (out.changed) cases.push({ in: { steps: name, asked, reply: claim }, out: out.reply });
      }
    }
    for (const reply of CLAIMS) cases.push({ in: { claims: reply }, out: { done: honesty.claimsCompletion(reply), ...Object.fromEntries(['delete', 'send', 'open', 'close'].map((v) => [v, honesty.claimsAction(reply, v)])) } });
    for (const full of STREAMS) for (const size of [3, 1000]) {
      const pieces: string[] = [];
      const stream = new text.SpokenStream((t) => pieces.push(t));
      for (let i = 0; i < full.length; i += size) stream.push(full.slice(i, i + size));
      stream.end();
      cases.push({ in: { stream: full, lettersAtOnce: size }, out: pieces });
    }
    for (const t of [...STREAMS, ...SPOKEN]) cases.push({ in: { say: t }, out: { spoken: orchestrator.spokenForm(t), withoutMarkup: text.stripInternalMarkup(t), withoutMarkdown: text.stripMarkdown(t) } });
    for (const t of ['VERIFICATION_FAILED: no window appeared', 'write_file did not do it: the file is not there. Details: x', '']) cases.push({ in: { checkFailed: t }, out: verificationFailedReply(t) });
    for (const v of [undefined, { status: 'verified', evidence: 'it is there' }, { status: 'unverifiable', evidence: 'no access' }, { status: 'failed', evidence: 'not there' }] as any[]) cases.push({ in: { reply: 'Done, sir.', check: v ?? null }, out: withCheck('Done, sir.', v) });
    const each = (name: string, fn: (x: any) => unknown, list: unknown[]) => { for (const x of list) { let out: unknown; try { out = fn(x) ?? null; } catch (e) { out = { threw: (e as Error).message }; } cases.push({ in: { [name]: x }, out }); } };
    each('tabs', said.tabsSummary, [[], [{ title: 'Cats - YouTube', url: 'https://youtube.com', active: true }], [{ title: 'A' }, { title: 'B', visible: true }, { title: 'C' }, { title: 'D' }, { title: 'E' }, { url: 'https://x.y/z' }]]);
    each('systemState', said.systemStateSummary, [null, {}, { cpu: { load: 12 }, memory: { usedPercent: 60 } }, { success: true, apps: [{ name: 'chrome' }], activeWindow: { title: 'Cats' } }]);
    each('running', (x) => said.runningSummary(x, 'No server is running.'), [[], [{ name: 'chrome' }], Array.from({ length: 9 }, (_, i) => ({ name: `app${i}` }))]);
    each('sayable', said.sayable, ['a'.repeat(200), 'C:\\Users\\me\\Desktop\\a.txt is there', 'line one\nline two', 7, null, 'https://example.com/a/b?c=d', 'the password: correct-horse-battery is wrong.']);
    each('stopped', (x) => said.unfinishedReason(x[0], x[1]), [['failed', 'TIMEOUT'], ['failed', undefined], ['cancelled', 'x'], ['in_progress', undefined], ['blocked', 'policy']]);
    each('sentences', said.sentenceCount, ['One. Two.', '', 'Dr. No is here!']);
    each('weather', reply.describeWeatherResult, ['Weather in Lahore: 12°C, fog', 'Lahore: 12 degrees, fog.', '', J({ location: 'Lahore', temperature: 12 }),
      'Weather for Lahore, Pakistan:\nCondition: Light Rain\nTemperature: 12.5 °C (feels like 10 °C)', 'Weather for Oslo:\nCondition: Unknown\nTemperature: -3 °C (feels like -3 °C)', 'Weather for Rome:\nTemperature: 70 °F']);
    each('memory', reply.describeMemoryResult, ['[]', '', 'No relevant facts found.', J([{ fact: 'User LIKES tea', importance: 5 }]), J([{ fact: 'User LIVES_IN Lahore' }, { fact: 'User HAS_BLOOD_GROUP B+' }]), ...MEMORY]);
    cases.push({ in: { memories: MEMORY.slice(0, 2) }, out: reply.describeMemoryResult(...MEMORY.slice(0, 2)) });
    each('relation', reply.sayRelation, ['User LIKES tea', 'User LIVES_IN Lahore', 'User FAVOURITE_COLOUR green', 'Ali IS_BROTHER_OF User', 'User DISLIKES noise', 'nothing special',
      'User IS_A engineer', 'User IS_A the boss', 'User IS_AN teacher', 'User NEVER_EATS fish', 'User NO_LONGER_LIKES tea', 'User NOT_LIKES tea', 'User NOT fat', 'User IS_NOT_A child', 'User ALLERGIC_TO nuts', 'User STUDIES maths', 'User TEACHES art', 'User WAS_BORN_IN Lahore', 'The owner HAS_CAT Mimi', 'The PDF failed', 'Ali OWNS a car', 'User DOESNT_LIKE rain', 'User']);
    each('goOn', (x) => (x.offer ? said.continueOffer(x.offer, 'it was interrupted') : said.continueQuestion(x.last, x.onScreen)), [{ offer: 'write a "long" text; now!' }, {}, { last: { description: 'open chrome.', done: true }, onScreen: 'Cats [1] - YouTube' }, { onScreen: 'x'.repeat(80) }]);
    each('repairFailed', (r) => reply.repairFailure(r), [{ error: 'APPROVAL_DENIED' }, { error: 'RATE_LIMITED' }, { error: 'PERMISSION_DENIED: x' }, { error: 'RISK_REFUSED', output: 'Refused by safety policy: no' }, { error: 'x', output: 'it broke' }, { output: 'said', verification: { evidence: 'nothing is there' } }]);
    each('command', reply.describeCommandResult, ['Exit code: 0\nOutput: main', 'Exit code: 1\nOutput: error: no', 'Exit code: null\nOutput: killed']);
    each('whyItFailed', plainReason, FAILURES.map((f) => f[2]));
    return cases.map((c) => ({ in: c.in, out: plain(c.out, work) }));
  },
});

export const tools = (work: string): Recording => ({
  name: 'tools',
  about: 'Every tool as a model sees it, what JARVIS knows about it, and which arguments are refused before it runs',
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const cases: Case[] = [];
    for (const tool of toolRegistryV2.getAll()) {
      const { name, description: _d, inputSchema, execute: _e, verify, timeNeededMs, retryPolicy, meta, riskLevel, requiredLevel, asksOwner, cacheable, fallbacks } = tool;
      const good = Object.fromEntries(Object.entries(inputSchema as Record<string, any>).map(([k, s]) => [k, s.enum?.[0] ?? { string: 'x', number: 1, boolean: true, array: [], object: {} }[s.type as string]]));
      const wrong = (args: Record<string, unknown>) => toolRegistryV2.validateArgs(tool, args);
      cases.push({
        in: name,
        out: {
          offered: toolRegistryV2.getLLMDefinitions([name])[0], riskLevel, requiredLevel, asksOwner, cacheable, fallbacks, retryPolicy, meta,
          checksItself: typeof verify === 'function', ownTime: typeof timeNeededMs === 'function' ? timeNeededMs(good) ?? null : null,
          refuses: { nothing: wrong({}), good: wrong(good), ...Object.fromEntries(Object.keys(inputSchema).map((k) => [k, wrong({ ...good, [k]: inputSchema[k].type === 'string' ? 5 : 'x' })])), ...Object.fromEntries(Object.entries(inputSchema as Record<string, any>).filter(([, s]) => s.enum).map(([k, s]) => [`${k}, other`, `${wrong({ ...good, [k]: 'nonsense' })} / ${wrong({ ...good, [k]: String(s.enum[0]).toUpperCase() })}`])) },
        },
      });
    }
    return cases.map((c) => ({ in: c.in, out: plain(c.out, work) }));
  },
});
