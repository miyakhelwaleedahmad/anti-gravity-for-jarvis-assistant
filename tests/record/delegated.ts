/** What JARVIS's specialists do with a task, from the first plan to the report (core/agents/), with tools and a model that follow a script: tests/record/recorder.ts. */

import { plain, type Case, type Recording } from './recorder.js';

/** The first one whose words are all in the question answers; one with `times` only so often. */
interface Answers { when?: string[]; says?: string; calls?: Array<[string, Record<string, unknown>]>; fails?: string; named?: string; cause?: string; served?: string; times?: number }
interface Gives { when?: string[]; gives?: string; fails?: string; times?: number }
interface Step { say: string; who?: string; env?: Record<string, string>; budget?: Record<string, number>; model?: Answers[]; tools?: Record<string, Gives[]> }

const J = (o: unknown) => JSON.stringify(o);
const repo = (fullName: string, more = {}) => ({ fullName, url: `https://github.com/${fullName}`, description: 'Browser control through the Chrome DevTools Protocol', stars: 900, language: 'TypeScript', license: 'MIT', topics: ['cdp'], pushedAt: '2026-11-01T00:00:00Z', archived: false, ...more });
const REPOS = J({ success: true, items: [repo('acme/cdp-kit'), repo('big/pilot', { stars: 60_000, language: 'Python', license: 'Apache-2.0', description: 'Browser agents' }), repo('old/thing', { archived: true }), repo('small/ext', { stars: 12, language: null, license: null, description: 'a chrome extension for tabs', pushedAt: null })] });
const README = J({ success: true, url: 'https://github.com/acme/cdp-kit', license: 'MIT', language: 'TypeScript', description: 'CDP kit', readme: 'Talks to Chrome DevTools (CDP). Works with puppeteer. Gives the tab and the DOM.', files: ['package.json', 'manifest.json', 'src'], stars: 900 });
const WEB = 'Web results:\n\n1. Best note apps\nhttps://www.example.com/notes\nObsidian and Joplin are free.\n\n2. CDP kit\nhttps://github.com/acme/cdp-kit\nA kit for browsers.\n\n3. No address here';
const NEWS = 'News for "rust" this week\n\n1. Rust 2.0 announced\nhttps://news.example.com/a\nTimes, 2 hours ago\nThe language team speaks.\n\n2. Rust adoption grows\nhttps://www.other.org/b\nPost, 1 day ago\n\n3. Why Rust announced this\nhttps://third.net/c\nBlog, 3 days ago\nLong text.';
const TABS = J({ success: true, tabs: [{ title: 'My shop' }] });
const FACTS = '1. [importance: 5] My sister lives in Lahore\n2. [importance: 3] The owner likes tea';
const hub = { github_search: [{ gives: REPOS }], github_repo: [{ gives: README }], web_search: [{ gives: WEB }] };
const down: Answers[] = [{ fails: '503 (test)' }];
const no = { fails: 'No key is set' };
const strict = { JARVIS_MODEL_AGENT_CODING_AGENT: 'anthropic:claude-opus-5-5' };
const lost: Answers = { fails: 'The model did not answer', named: 'StrictRouteError' };

export const STEPS: Step[] = [
  // Numbers.
  { say: 'What is 15% of 240?', tools: { data_tools: [{ gives: J({ success: true, result: 36 }) }] } },
  { say: 'average of 12, 15, 19 and 30', tools: { data_tools: [{ gives: J({ success: true, count: 4, sum: 76, mean: 19, median: 17, min: 12, max: 30, stdDev: 7.874 }) }] } },
  { say: 'calculate 1/0', tools: { data_tools: [{ gives: J({ success: false, error: 'division by zero' }) }] } },
  { say: 'calculate 1/0', tools: { data_tools: [no] } },
  { say: 'what is 2 + 2; analyse the errors in the log; what is 3 * 3', tools: { data_tools: [{ gives: J({ success: true, result: 4 }) }] }, model: [{ when: ['analyse the errors'], says: 'Two errors, both timeouts.' }] },
  { say: 'analyse the first log; analyse the second log; analyse the third log', who: 'data_agent', model: [{ when: ['second'], fails: '503 (test)' }, { says: 'It is fine.' }] },
  { say: 'analyse the first log; analyse the second log', who: 'data_agent', model: down },
  { say: 'analyse the growth in my numbers', who: 'data_agent', model: down },
  // Memory.
  { say: 'remember that my brother lives in Quetta', who: 'memory_agent', tools: { search_memory: [{ gives: FACTS }], save_relation: [{ gives: 'Saved.' }] }, model: [{ when: ['remember that'], calls: [['save_relation', { fact: 'brother in Quetta' }]], times: 1 }, { says: 'I will remember it.' }] },
  { say: 'remember that my sister lives in Lahore', who: 'memory_agent', tools: { search_memory: [{ gives: FACTS }] }, model: [{ says: 'must not be asked' }] },
  { say: 'please remember my sister lives in Karachi now.', who: 'memory_agent', tools: { search_memory: [{ gives: FACTS }] }, model: [{ says: 'I keep it.' }] },
  { say: 'remember that tea is good', who: 'memory_agent', tools: { search_memory: [no] }, model: [{ says: 'I keep it.' }] },
  { say: 'what do my notes say about tea', who: 'memory_agent', tools: { search_memory: [{ gives: FACTS }], search_documents: [{ gives: 'Found 1 relevant passage(s):\n\n[1] tea.md' }] }, model: down },
  { say: 'what do you know about cricket', who: 'memory_agent', tools: { search_memory: [{ gives: 'No relevant facts found.' }] }, model: [{ calls: [['search_memory', { query: 'cricket' }]], times: 1 }, { says: 'Nothing, sir.' }] },
  { say: 'look up my sister; then look up my brother', who: 'memory_agent', tools: { search_memory: [{ gives: FACTS }] }, model: [{ when: ['sister'], says: 'Lahore.' }, { says: 'Not known.' }] },
  // The loop with tools.
  { say: 'which tabs are open', who: 'browser_agent', tools: { browser_state: [{ gives: TABS }] }, model: [{ calls: [['browser_state', {}]], times: 1 }, { says: 'One tab: My shop.' }] },
  { say: 'close all windows', who: 'browser_agent', model: [{ calls: [['control_system', { action: 'shutdown' }], ['control_browser', { action: 'close' }]], times: 1 }, { says: 'I may not do that.' }] },
  { say: 'which tabs are open', who: 'browser_agent', tools: { browser_state: [no] }, model: [{ calls: [['browser_state', {}]] }] },
  { say: 'which tabs are open', who: 'browser_agent', tools: { browser_state: [{ gives: TABS }] }, model: [{ calls: [['browser_state', {}]], times: 1 }, { fails: '503 (test)' }] },
  { say: 'what does the page say about tea', who: 'browser_agent', tools: { browser_state: [{ gives: TABS }], browser_read_page: [no] }, model: down },
  { say: 'sing a song', who: 'browser_agent', model: down },
  { say: 'sing a song', who: 'browser_agent', model: [{ says: '  ' }] },
  { say: 'read the first tab; read the second tab', who: 'browser_agent', model: [{ when: ['first'], says: 'About tea.' }, { fails: '503 (test)' }], tools: { browser_state: [{ gives: TABS }], browser_read_page: [{ gives: 'words' }] } },
  { say: '1. look at the windows 2. look at the memory 3. look at the disk 4. look at the network 5. look at the fan 6. look at the sound', who: 'pc_agent', model: [{ says: 'It is fine.' }] },
  { say: 'why is my server not working', who: 'pc_agent', tools: { diagnose_app: [{ gives: 'Nothing answers on port 3000.' }] }, model: down },
  { say: 'show the open windows and the memory', who: 'pc_agent', tools: { windows_overview: [{ gives: 'Notepad' }], system_overview: [{ gives: '6 GB free' }] }, model: down },
  // Code, and the model the owner chose for it.
  { say: 'what changed in git in the project', who: 'coding_agent', tools: { git_overview: [{ gives: 'main, clean' }], dev_status: [{ gives: 'no server' }] }, model: down },
  { say: 'explain the project', who: 'coding_agent', env: strict, model: [{ says: 'It is a voice assistant.', served: 'claude-opus-5-5' }] },
  { say: 'explain the project', who: 'coding_agent', env: strict, model: [lost] },
  { say: 'explain the project', who: 'coding_agent', env: strict, model: [{ ...lost, cause: 'ModelIdentityError' }] },
  { say: 'explain the project', who: 'coding_agent', env: strict, model: [{ says: '' }] },
  { say: 'explain the server; then explain the window', who: 'coding_agent', env: strict, model: [{ when: ['window'], ...lost }, { says: 'It answers.' }] },
  { say: 'explain the server; then explain the window', who: 'coding_agent', env: strict, model: [{ when: ['window'], ...lost, cause: 'ModelIdentityError' }, { fails: 'it broke' }] },
  { say: 'explain the project', who: 'coding_agent', env: strict, budget: { llmCalls: 0 } },
  { say: 'explain the project', who: 'coding_agent', env: strict, budget: { toolCalls: 1 }, tools: { read_file: [{ gives: 'text' }] }, model: [{ calls: [['read_file', { path: 'a' }], ['read_file', { path: 'b' }]] }] },
  { say: 'find the best github projects for browser awareness', who: 'coding_agent', tools: hub, model: down },
  { say: 'find the best github projects for browser awareness', who: 'coding_agent', env: strict, tools: hub, model: [{ when: ['search queries'], says: '{"queries":["cdp"]}' }, lost] },
  // Checking.
  { say: 'run the type check', who: 'qa_agent', tools: { dev: [{ gives: 'No errors.' }] }, model: [{ calls: [['dev', { action: 'run', project: 'p', script: 'typecheck' }]], times: 1 }, { says: 'The type check passes.', served: 'gemini-x' }] },
  { say: 'run the type check', who: 'qa_agent', model: down },
  { say: 'run the type check', who: 'qa_agent', model: [{ says: '' }] },
  { say: 'run the type check; also run the lint', who: 'qa_agent', model: [{ when: ['lint'], fails: '503 (test)' }, { says: 'It passes.' }], tools: { dev_status: [{ gives: 'fine' }] } },
  { say: 'run the type check; also run the lint', who: 'qa_agent', model: [{ says: 'It passes.' }] },
  // Research.
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', tools: hub, model: down },
  { say: 'research the best GitHub projects for giving JARVIS browser awareness', tools: hub, model: [
    { when: ['Split the research request'], says: '```json\n{"parts":[{"role":"github_research_agent","task":"Find CDP projects"},{"role":"web_research_agent","task":"Read comparisons"},{"role":"architecture_research_agent","task":"Judge the fit"},{"role":"cook","task":"x"}]}\n```' },
    { when: ['search queries'], says: '{"queries":["cdp typescript","browser agent"]}' }, { when: ['judge whether'], says: '{"summary":"A CDP client. It fits.","integration":"library","risks":["young"]}' },
    { when: ['final answer'], says: '{"answer":"Take acme/cdp-kit, MIT.","nextActions":["Read it"]}' }] },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', tools: { ...hub, github_repo: [{ gives: README.replace('"MIT"', '"GPL-3.0"') }] }, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', tools: { ...hub, github_repo: [{ gives: README, times: 1 }, { gives: README.replace('"MIT"', '"GPL-3.0"') }] }, model: down },
  { say: 'compare github libraries for charts', tools: { github_search: [no], web_search: [no] }, model: down },
  { say: 'compare github libraries for charts', tools: { ...hub, github_repo: [no] }, model: down },
  { say: 'find the three best free note-taking apps for windows', tools: hub, model: [{ when: ['Split the research request'], says: '{"parts":[{"role":"github_research_agent","task":"find apps"},{"role":"architecture_research_agent","task":"judge"}]}' }, { when: ['final answer'], says: '{"answer":"Obsidian, Joplin and Notion."}' }] },
  { say: 'find the three best free note-taking apps for windows', tools: { web_search: [{ gives: 'No results found.' }] }, model: down },
  { say: 'what is the latest news about rust', tools: { news_search: [{ gives: NEWS }] }, model: [{ says: 'Rust 2.0 was announced [1].' }] },
  { say: 'what is the latest news about rust', tools: { news_search: [{ gives: NEWS }] }, model: down },
  { say: "what's trending on youtube", tools: { youtube_trending: [{ gives: NEWS }] }, model: down },
  { say: "what's trending on youtube", tools: { youtube_trending: [no], news_search: [{ gives: 'No news results.' }], web_search: [{ gives: WEB }] }, model: down },
  { say: 'latest headlines', tools: { news_search: [no], web_search: [no] }, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', env: { JARVIS_AGENT_MAX_DEPTH: '2' }, tools: { ...hub, github_repo: [{ gives: README, times: 1 }, { gives: README.replace('"MIT"', '"GPL-3.0"') }] }, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', tools: { ...hub, github_repo: [{ gives: README.replace('"stars":900', '"readmeTruncated":true,"stars":900') }] }, model: down },
  { say: 'what is the latest news about github libraries', who: 'research_agent', tools: { ...hub, news_search: [{ gives: NEWS }] }, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', tools: { ...hub, github_repo: [{ gives: README, times: 1 }, { gives: README.replace('"MIT"', '"GPL-3.0"'), times: 1 }, no] }, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', tools: { ...hub, github_repo: [{ gives: README, times: 1 }, { gives: README.replace('"MIT"', 'null') }] }, model: [{ when: ['final answer'], says: '{"answer":"Take acme/cdp-kit, MIT, or big/pilot, Apache-2.0."}' }] },
  { say: 'analyse the first log; analyse the second log', who: 'data_agent', budget: { toolCalls: 1 }, tools: { data_tools: [{ gives: J({ success: true, result: 1 }) }] }, model: [{ when: ['first log'], says: 'It is fine.' }, { calls: [['data_tools', { operation: 'a' }], ['data_tools', { operation: 'b' }]] }] },
  // Limits.
  { say: 'what is 2 + 2; what is 3 * 3; what is 4 * 4', budget: { toolCalls: 2 }, tools: { data_tools: [{ gives: J({ success: true, result: 4 }) }] }, model: down },
  { say: 'explain the server; then explain the window', who: 'coding_agent', env: strict, budget: { toolCalls: 1 }, tools: { read_file: [{ gives: 'text' }] }, model: [{ calls: [['read_file', { path: 'a' }], ['read_file', { path: 'b' }]] }] },
  { say: 'look at the windows; look at the disk', who: 'pc_agent', budget: { toolCalls: 1 }, tools: { windows_overview: [{ gives: 'Notepad' }] }, model: [{ calls: [['windows_overview', {}], ['windows_overview', {}]] }] },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', env: { JARVIS_AGENT_MAX_DEPTH: '1' }, tools: hub, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', env: { JARVIS_AGENT_MAX_DEPTH: '2' }, tools: hub, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', env: { JARVIS_AGENT_MAX_CHILDREN: '1' }, tools: hub, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', budget: { toolCalls: 2, llmCalls: 3 }, tools: hub, model: down },
  { say: 'find the best GitHub projects for giving JARVIS browser awareness', env: { JARVIS_AGENT_DEEP_ANALYSES: '0' }, tools: hub, model: down },
  { say: 'which tabs are open', who: 'browser_agent', budget: { llmCalls: 1 }, tools: { browser_state: [{ gives: TABS }] }, model: [{ calls: [['browser_state', {}]] }] },
];

const round = (value: unknown): unknown => JSON.parse(JSON.stringify(value ?? null, (_, v) => (typeof v === 'number' ? Math.round(v * 1e6) / 1e6 : v)));
const sorted = (all: unknown[]) => all.map((x) => JSON.stringify(x)).sort().map((x) => JSON.parse(x));

export const delegated = (work: string): Recording => ({
  name: 'delegated',
  about: "What the specialists do with a task: plan, helpers, tools, answer, check and report (the tools and the model follow a script)",
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { modelRouter } = await import('../../bridge/modelRouter.js') as any;
    const { llmConfig } = await import('../../config/llmconfig.js') as any;
    const { AgentManager, agentManager } = await import('../../core/agents/agentManager.js') as any;
    const { AgentEventHub } = await import('../../core/agents/events.js');
    const { loadAgentLimits } = await import('../../core/agents/config.js');
    const { registerAgentRoles } = await import('../../core/agents/specialists.js');
    const a = await import('../../core/agents/jarvisAgents.js') as any;
    const real = { chat: modelRouter.chat, env: { ...process.env }, primary: llmConfig.primary, fast: llmConfig.fastModel, brain: llmConfig.brainModel, now: Date.now, warn: console.warn };
    const cases: Case[] = [];
    let told = new Set<string>();
    llmConfig.primary = 'groq'; llmConfig.fastModel = 'fast-model';
    // The day of the recording: how long ago a project was changed counts.
    const from = Date.UTC(2026, 11, 28, 12); const begun = real.now();
    Date.now = () => from + (real.now() - begun);
    console.warn = () => {};
    try {
      for (const step of STEPS) {
        for (const n of Object.keys(process.env)) if (/^JARVIS_(AGENT|MODEL|QA)/.test(n)) delete process.env[n];
        Object.assign(process.env, { JARVIS_AGENT_ARCHIVE: '0', JARVIS_AGENT_MODEL: 'agent-model' }, step.env);
        const uses = new Map<unknown, number>();
        const pick = <T extends { when?: string[]; times?: number }>(rules: T[] | undefined, text: string): T | undefined => {
          const rule = (rules ?? []).find((r) => (r.when ?? []).every((w) => text.includes(w)) && (uses.get(r) ?? 0) < (r.times ?? Infinity));
          if (rule) uses.set(rule, (uses.get(rule) ?? 0) + 1);
          return rule;
        };
        const calls: unknown[] = []; const asks: unknown[] = [];
        modelRouter.chat = async (req: any) => {
          const system = String(req.messages[0].content);
          const last = req.messages.at(-1);
          // The rules and the names of the tools are long: once is enough.
          const known = told.has(system); told.add(system);
          asks.push({ model: req.model, role: req.agentRole, ...(req.routeAs ? { routeAs: req.routeAs } : {}), category: req.category, most: req.max_tokens, tools: (req.tools ?? []).map((t: any) => t.function.name), system: known ? system.slice(0, 200) : system, turns: req.messages.length, last: { role: last.role, content: last.content } });
          const rule = pick(step.model, `${system}\n${String(req.messages[1].content)}`) ?? { fails: 'no script' };
          if (rule.fails) { const e = new Error(rule.fails, rule.cause ? { cause: Object.assign(new Error('another model'), { name: rule.cause }) } : undefined); if (rule.named) e.name = rule.named; throw e; }
          return { content: rule.says ?? '', ...(rule.served ? { model: rule.served } : {}), usage: { totalTokens: 100 }, ...(rule.calls ? { tool_calls: rule.calls.map(([name, args], i) => ({ id: `c${i}`, type: 'function', function: { name, arguments: J(args) } })) } : {}) };
        };
        const m = new AgentManager(new AgentEventHub(), loadAgentLimits(process.env));
        m.useToolExecutor({
          names: () => toolRegistryV2.names(), riskOf: (n: string, x: any) => toolRegistryV2.riskOf(n, x), getMeta: (n: string) => toolRegistryV2.getMeta(n),
          execute: async (name: string, args: any) => {
            calls.push({ [name]: args });
            const rule = pick(step.tools?.[name], J(args)) ?? { fails: 'not in this script' };
            return rule.fails ? { success: false, output: rule.fails, error: 'TOOL_FAILED', tool: name, durationMs: 0 } : { success: true, output: rule.gives, tool: name, durationMs: 0 };
          },
        });
        registerAgentRoles(m);
        const who = step.who ?? a.chooseSpecialist(step.say);
        const h = await m.startRootTask({ request: step.say, specialistRole: who, source: 'cli', ...(step.budget ? { budget: step.budget } : {}) });
        const r = await h.result;
        const events: Record<string, number> = {};
        for (const e of m.events.recentEvents(500)) if (e.type !== 'AGENT_MESSAGE' && e.type !== 'AGENT_STATE_CHANGED') events[e.type] = (events[e.type] ?? 0) + 1;
        const checked = a.shouldVerify(r) ? await a.verifyRootResult(r, step.say, m) : undefined;
        const titles = new Map(r.sources.map((s: any) => [s.id, s.title]));
        const { taskDescription: _t, ...data } = r.specialist.data ?? {};
        const text = (s: string) => s.split(h.rootTaskId).join('<root>').replace(/task-[0-9a-f-]{36}/g, '<task>').replace(/\(\d+ s,/g, '(0 s,').replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, '<when>').replace(/retrieved \d{4}-\d\d-\d\d \d\d:\d\d UTC/g, 'retrieved <when>');
        const tidy = (v: unknown): any => JSON.parse(text(JSON.stringify(v ?? null)).replace(/"src-[0-9a-f]{8}"/g, '"<source>"'));
        cases.push({ in: step, out: round({
          who, status: r.status, answer: text(r.answer), confidence: r.confidence, limitations: r.limitations.map(text), next: r.recommendedNextActions,
          error: tidy(r.specialist.error), usage: r.specialist.usage, truncated: !!r.specialist.truncated, data: tidy(data),
          findings: sorted(r.findings.map((f: any) => ({ text: f.text, sure: f.confidence, tags: f.tags ?? [], from: f.sourceIds.map((id: string) => titles.get(id) ?? null) }))),
          sources: sorted(r.sources.map((s: any) => ({ title: s.title, url: s.url ?? null, kind: s.kind, quality: s.quality }))),
          conflicts: r.conflicts.map((c: any) => ({ subject: c.subject, attribute: c.attribute, status: c.status, value: c.resolution?.value ?? null, reason: c.resolution?.reason ?? null })),
          tree: text(m.renderTaskTree(h.rootTaskId)), made: m.spawnedBy(h.rootTaskId, who).map(({ agentId: _a, ...k }: any) => ({ ...k, reason: text(k.reason) })), left: m.remainingWork(h.rootTaskId),
          calls: sorted(calls), asks: sorted(asks.map(tidy)), events,
          report: text([a.resultReport(r), ...a.verificationReport(checked, a.shouldVerify(r))].join('\n')), speech: text(a.completionSpeech(r, checked)),
          checked: checked ? { verdict: checked.verdict, checks: checked.checks } : null,
        }) as any });
      }
    } finally {
      modelRouter.chat = real.chat; llmConfig.primary = real.primary; llmConfig.fastModel = real.fast; Date.now = real.now; console.warn = real.warn;
      for (const n of Object.keys(process.env)) if (!(n in real.env)) delete process.env[n];
      Object.assign(process.env, real.env); void agentManager;
    }
    return cases.map((c) => ({ in: c.in, out: plain(c.out, work) }));
  },
});
