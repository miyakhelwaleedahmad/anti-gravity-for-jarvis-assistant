/**
 * tests/researchCommandWordTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-07: "Jarvis, research the best tool for taking notes"
 * searched the web for "research tool taking notes" and answered with note
 * apps for researchers. The command word went into the question.
 *
 * Owner-approved rule (2026-12-07), core/agents/behaviors/research.ts:
 *   1. A research command at the START of the request is removed from the
 *      question ("research …", "please research …", "do (some) research
 *      on/about/into …").
 *   2. "research" that is part of the question stays ("best research tools",
 *      "researchers"); a request that is only the command stays as it is.
 *   3. The web search and the final answer use the cleaned question.
 *
 * The model and the network are stand-ins.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-research-command-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_AGENT_LOG'] = '0';
process.env['SERPER_API_KEY'] = 'test-serper-key';
process.chdir(workspace);

const searches: string[] = [];
globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
  const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
  if (url === 'https://google.serper.dev/search') {
    searches.push(JSON.parse(String(init?.body ?? '{}')).q as string);
    return new Response(JSON.stringify({ organic: [
      { title: 'Best note-taking apps', link: 'https://reviews.example.com/notes', snippet: 'OneNote, Joplin and Obsidian are popular note-taking apps.' },
    ] }), { status: 200, headers: { 'Content-Type': 'application/json' } });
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
const finalUsers: string[] = [];
modelRouter.chat = (async (req: { messages: { role: string; content: unknown }[] }) => {
  const system = String(req.messages.find((m) => m.role === 'system')?.content ?? '');
  const user = String(req.messages.find((m) => m.role === 'user')?.content ?? '');
  if (/Split the research request/.test(system)) {
    return { content: JSON.stringify({ parts: [{ role: 'web_research_agent', task: 'Search the web' }] }) };
  }
  if (/final answer/i.test(system)) {
    finalUsers.push(user);
    return { content: JSON.stringify({ answer: 'OneNote, Joplin and Obsidian.', nextActions: [] }) };
  }
  return { content: '{}' };
}) as typeof modelRouter.chat;

console.log('\n=== A research command at the start is not part of the question ===\n');

// 1 and 2: the rule.
const clean = research['researchQuestion'] as undefined | ((q: string) => string);
ok('(setup) researchQuestion is exported', typeof clean === 'function');
if (typeof clean === 'function') {
  const cases: [string, string][] = [
    ['research the best tool for taking notes', 'the best tool for taking notes'],
    ['Research the best tool for taking notes', 'the best tool for taking notes'],
    ['do some research on solar panels for my home', 'solar panels for my home'],
    ['do research into electric cars', 'electric cars'],
    ['do some research about the history of Peshawar', 'the history of Peshawar'],
    ['please research best note apps', 'best note apps'],
    ['research on solar panels', 'solar panels'],
    ['research how researchers take notes', 'how researchers take notes'],
  ];
  const wrong1 = cases.filter(([q, want]) => clean(q) !== want).map(([q]) => `${q} → ${clean(q)}`);
  ok('1. a research command at the start is removed', wrong1.length === 0, JSON.stringify(wrong1));
  const kept = ['best research tools for PhD students', 'researchers say coffee helps memory', 'how do I research my family history', 'research', 'do some research', 'research about '];
  const wrong2 = kept.filter((q) => clean(q) !== q).map((q) => `${q} → ${clean(q)}`);
  ok('2. "research" in the question, and a bare command, stay as they are', wrong2.length === 0, JSON.stringify(wrong2));
}

// 3: end to end, the owner's request.
{
  const m = new AgentManager();
  registerAgentRoles(m);
  // As core/agents/a2a.ts starts it: the request and the task are the owner's words.
  const said = 'research the best tool for taking notes';
  const h = await m.startRootTask({ request: said, specialistRole: 'research_agent', task: { description: said } });
  const r = await h.result;
  ok('3. (the research finished)', r.status === 'COMPLETED', `${r.status} ${String(r.answer ?? '').slice(0, 60)}`);
  ok('3. the web searches do not contain the command word', searches.length > 0 && searches.every((q) => !/\bresearch\b/i.test(q)), JSON.stringify(searches));
  ok('3. the final answer is asked for the cleaned question', finalUsers.length > 0 && finalUsers.every((u) => u.includes('the best tool for taking notes') && !/research the best tool/i.test(u)), finalUsers.map((u) => u.slice(0, 80)).join(' | '));
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
