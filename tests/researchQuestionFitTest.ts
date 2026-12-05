/**
 * tests/researchQuestionFitTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-05. Goal: "find the three best free note-taking apps
 * for Windows and recommend one". The Research agent started a GitHub Research
 * Agent ("GitHub projects are the core of the request") and an Architecture
 * Research Agent ("each candidate must fit JARVIS"), and answered: "the top
 * projects are genspark-ai/genoffice, nimbalyst/nimbalyst, and
 * marswaveai/ColaMD … It fits JARVIS because it uses … Node/TypeScript". A
 * second, correct run still said "As JARVIS, an AI assistant, Microsoft
 * OneNote and Joplin would fit well".
 *
 * core/agents/behaviors/research.ts (protected, owner-approved 2026-12-05):
 *   1. GitHub research only for code questions (projects, repositories,
 *      libraries, frameworks, packages, SDKs, tools); the JARVIS-fit judge
 *      only when JARVIS or integration is asked about. Applied to the model's
 *      plan too.
 *   2. The web search uses the question's words, without "open source", for
 *      a question that is not about code.
 *   3. The final answer answers the request; "projects" and "fit JARVIS" only
 *      when the request is about them.
 *   4. Without the model, a general question is answered from the web results,
 *      not "I could not find GitHub projects".
 *   5. Controls: a GitHub question for JARVIS still uses GitHub and the fit
 *      judge, and its answer prompt still covers fit.
 *
 * The model is scripted (it proposes GitHub and fit for every request, as on
 * the PC); the network is a stand-in.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-research-fit-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_AGENT_LOG'] = '0';
process.env['SERPER_API_KEY'] = 'test-serper-key';
process.chdir(workspace);

const calls: string[] = [];
const searches: string[] = [];
globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
  const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
  calls.push(url);
  const json = (b: unknown) => new Response(JSON.stringify(b), { status: 200, headers: { 'Content-Type': 'application/json' } });
  if (url === 'https://google.serper.dev/search') {
    const q = JSON.parse(String(init?.body ?? '{}')).q as string;
    searches.push(q);
    return json({ organic: [
      { title: 'Best free note-taking apps for Windows', link: 'https://reviews.example.com/notes', snippet: 'Microsoft OneNote, Joplin and Notesnook are the best free note-taking apps for Windows; OneNote is the top pick.' },
      { title: 'Joplin review', link: 'https://apps.example.org/joplin', snippet: 'Joplin is a free, open-source note app for Windows.' },
    ] });
  }
  if (url.startsWith('https://api.github.com/search/repositories')) {
    return json({ total_count: 1, items: [{ full_name: 'cdp-org/cdp-kit', html_url: 'https://github.com/cdp-org/cdp-kit', description: 'TypeScript Chrome DevTools Protocol kit', stargazers_count: 800, language: 'TypeScript', license: { spdx_id: 'MIT' }, topics: ['cdp', 'typescript'], pushed_at: new Date().toISOString(), archived: false }] });
  }
  if (url.startsWith('https://api.github.com/repos/cdp-org/cdp-kit')) {
    if (url.endsWith('/readme')) return new Response('# cdp-kit\nA TypeScript client for the Chrome DevTools Protocol.', { status: 200 });
    if (url.endsWith('/contents/')) return json([{ name: 'package.json', type: 'file' }]);
    return json({ full_name: 'cdp-org/cdp-kit', html_url: 'https://github.com/cdp-org/cdp-kit', description: 'TypeScript Chrome DevTools Protocol kit', stargazers_count: 800, language: 'TypeScript', license: { spdx_id: 'MIT' }, topics: ['cdp'], pushed_at: new Date().toISOString(), archived: false });
  }
  throw new Error(`network is off in this test (${url})`);
}) as typeof fetch;

const { registerAllTools } = await import('../core/tools/index.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { AgentManager } = await import('../core/agents/agentManager.js');
const { registerAgentRoles } = await import('../core/agents/specialists.js');
const research = await import('../core/agents/behaviors/research.js') as Record<string, any>;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();

// The model proposes GitHub, web and the fit judge for every request, as it did on the owner's PC.
let modelUp = true;
const systems: string[] = [];
modelRouter.chat = (async (req: { messages: { role: string; content: unknown }[] }) => {
  if (!modelUp) throw new Error('503 (test)');
  const system = String(req.messages.find((m) => m.role === 'system')?.content ?? '');
  systems.push(system);
  if (/Split the research request/.test(system)) {
    return { content: JSON.stringify({ parts: [
      { role: 'github_research_agent', task: 'Find GitHub projects' },
      { role: 'web_research_agent', task: 'Search the web' },
      { role: 'architecture_research_agent', task: 'Judge fit with JARVIS' },
    ] }) };
  }
  if (/final answer/i.test(system)) return { content: JSON.stringify({ answer: 'Microsoft OneNote, Joplin and Notesnook; OneNote is recommended.', nextActions: [] }) };
  return { content: '{}' };
}) as typeof modelRouter.chat;

async function ask(question: string) {
  calls.length = 0;
  searches.length = 0;
  systems.length = 0;
  const m = new AgentManager();
  registerAgentRoles(m);
  const h = await m.startRootTask({ request: 'research', specialistRole: 'research_agent', task: { description: question } });
  const r = await h.result;
  const github = calls.filter((c) => c.startsWith('https://api.github.com'));
  const finalSystem = systems.filter((s) => /final answer/i.test(s)).at(-1) ?? '';
  return { r, github, finalSystem, searches: [...searches] };
}

const NOTES = 'find the three best free note-taking apps for Windows and recommend one';
const JARVIS_CODE = 'find the best GitHub library for adding a Chrome DevTools Protocol client to JARVIS';

console.log('\n=== The Research agent answers the question that was asked ===\n');

console.log('--- 1. Which helpers a question gets ---');
{
  const allowedParts = research['allowedParts'] as undefined | ((q: string, parts: { role: string; task: string }[]) => { role: string; task: string }[]);
  ok('1. allowedParts is exported', typeof allowedParts === 'function');
  if (typeof allowedParts === 'function') {
    const all = [
      { role: 'github_research_agent', task: 'a' }, { role: 'web_research_agent', task: 'b' }, { role: 'architecture_research_agent', task: 'c' },
    ];
    const roles = (q: string) => allowedParts(q, all).map((p) => p.role).join(',');
    ok('1. note-taking apps: web only', roles(NOTES) === 'web_research_agent', roles(NOTES));
    ok('1. a GitHub library for JARVIS: GitHub, web and fit', roles(JARVIS_CODE) === 'github_research_agent,web_research_agent,architecture_research_agent', roles(JARVIS_CODE));
    ok('1. a framework without JARVIS: GitHub and web, no fit judge', roles('compare React and Svelte frameworks') === 'github_research_agent,web_research_agent', roles('compare React and Svelte frameworks'));
    ok('1. "benefits" is not a fit question', roles('what are the benefits of a library card') === 'github_research_agent,web_research_agent', roles('what are the benefits of a library card'));
    ok('1. a plan with only GitHub for a general question: web instead', allowedParts(NOTES, [{ role: 'github_research_agent', task: 'a' }]).map((p) => p.role).join() === 'web_research_agent');
  }
}

console.log('\n--- 2 and 3. The owner\'s question, end to end (the model proposes GitHub and fit) ---');
{
  const { r, github, finalSystem, searches: qs } = await ask(NOTES);
  ok('2. finished', r.status === 'COMPLETED', `${r.status} ${r.answer?.slice(0, 80)}`);
  ok('2. no GitHub search', github.length === 0, github.slice(0, 2).join(' | '));
  ok('2. the web search has no "open source" added', qs.length > 0 && qs.every((q) => !/open source/i.test(q)), JSON.stringify(qs));
  ok('3. the answer prompt asks for an answer to the request', /answer/i.test(finalSystem) && /request/i.test(finalSystem), finalSystem.slice(0, 160));
  ok('3. …and not for projects or fit with JARVIS', !!finalSystem && !/top projects|fit JARVIS|how it would fit/i.test(finalSystem), finalSystem.slice(0, 200));
  ok('3. the answer is the model\'s answer to the question', /OneNote/.test(r.answer ?? ''), r.answer);
}

console.log('\n--- 4. The same question without the model ---');
{
  modelUp = false;
  const { r, github } = await ask(NOTES);
  modelUp = true;
  ok('4. no GitHub search (rules)', github.length === 0, github.slice(0, 2).join(' | '));
  ok('4. answered from the web results', /OneNote/.test(r.answer ?? '') && !/could not find GitHub projects/i.test(r.answer ?? ''), (r.answer ?? '').slice(0, 160));
}

console.log('\n--- 5. Control: a GitHub question for JARVIS ---');
{
  const { r, github, finalSystem } = await ask(JARVIS_CODE);
  ok('5. finished', r.status === 'COMPLETED', `${r.status}`);
  ok('5. GitHub was searched', github.length > 0);
  ok('5. the answer prompt still covers projects and fit with JARVIS', /projects/i.test(finalSystem) && /fit JARVIS/i.test(finalSystem), finalSystem.slice(0, 200));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
