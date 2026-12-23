/**
 * tests/backupReplyRoomTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC: Gemini timed out, the backup model answered, and the reply ended
 * at "…no files were executed," (2026-12-21) or was empty (2026-12-23: JARVIS
 * said nothing). Both replies used exactly 200 tokens, the limit of a spoken
 * reply. A model that thinks first spends that limit on thinking.
 *
 *  1. The backup provider (bridge/openaiProvider.ts) asks for the caller's
 *     limit plus room to think (JARVIS_FALLBACK_THINKING_TOKENS).
 *  2. An answer with no text and no tool call is an error, as it is for the
 *     main provider, so the next one, or JARVIS's own words, can answer.
 *  3. A spoken reply that is still cut off ends at its last whole sentence.
 *     Other text (a plan in JSON) is passed on as it came.
 *  4. Through the orchestrator and the real router: the main model is down,
 *     and what JARVIS says is whole, never empty.
 *
 * The model is a local stand-in that thinks for a set number of tokens.
 */

import * as fs from 'fs';
import * as http from 'http';
import type { AddressInfo } from 'net';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-backup-reply-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });

/** What the stand-in model does with the next requests. */
const model = { thinks: 0, answer: '', answerTokens: 60, tools: undefined as undefined | Array<{ name: string; args: unknown }>, raw: undefined as undefined | { content: string | null; finish_reason?: string } };
const asked: any[] = [];
const server = http.createServer((req, res) => {
  let text = '';
  req.on('data', (d) => { text += d; });
  req.on('end', () => {
    const body = JSON.parse(text);
    asked.push(body);
    res.setHeader('content-type', 'application/json');
    const reply = (message: unknown, finish_reason: string | undefined, used: number) => res.end(JSON.stringify({ model: 'stand-in', choices: [{ message, finish_reason }], usage: { prompt_tokens: 10, completion_tokens: used, total_tokens: used + 10 } }));
    if (body.tools?.length && model.tools) {
      reply({ content: null, tool_calls: model.tools.map((t, i) => ({ id: `c${i}`, type: 'function', function: { name: t.name, arguments: JSON.stringify(t.args) } })) }, 'tool_calls', 20);
      return;
    }
    if (model.raw) { reply({ content: model.raw.content }, model.raw.finish_reason, 5); return; }
    const left = body.max_tokens - model.thinks;
    const whole = left >= model.answerTokens;
    reply({ content: left <= 0 ? '' : whole ? model.answer : model.answer.slice(0, Math.floor((model.answer.length * left) / model.answerTokens)) }, whole ? 'stop' : 'length', Math.min(body.max_tokens, model.thinks + model.answerTokens));
  });
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/v1`;

process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_FALLBACK_BASE_URL'] = url;
process.env['JARVIS_FALLBACK_MODEL'] = 'stand-in';
process.env['JARVIS_FALLBACK_API_KEY'] = '';
process.env['NO_PROXY'] = '127.0.0.1';
process.env['no_proxy'] = '127.0.0.1';
delete process.env['JARVIS_FALLBACK_THINKING_TOKENS'];
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const { OpenAICompatibleProvider } = await import('../bridge/openaiProvider.js');
const { classifyLLMError } = await import('../bridge/llmStatus.js');
const backup = new OpenAICompatibleProvider(url, '', 'stand-in');
const say = { messages: [{ role: 'user' as const, content: 'x' }], max_tokens: 200, category: 'conversation' as const };
const outcome = async (request: any): Promise<{ content?: string; error?: string }> => {
  try { return { content: (await backup.chat(request)).content }; } catch (e) { return { error: (e as Error).message }; }
};
const set = (m: Partial<typeof model>) => Object.assign(model, { thinks: 0, answer: '', answerTokens: 60, tools: undefined, raw: undefined }, m);
const WHOLE = 'Sir, the only thing that ran was a read-only check, so nothing was started. Shall I start the server now?';

console.log('\n--- 1. Room to think ---');
set({ thinks: 180, answer: WHOLE });
let r = await outcome(say);
ok('180 tokens of thinking (2026-12-21): the reply is whole', r.content === WHOLE, JSON.stringify(r));
set({ thinks: 260, answer: WHOLE });
r = await outcome(say);
ok('260 tokens of thinking (2026-12-23): the reply is whole, not empty', r.content === WHOLE, JSON.stringify(r));
ok('…it asked for the caller\'s 200 and 1000 more', asked.at(-1).max_tokens === 1200, String(asked.at(-1).max_tokens));
for (const [value, want] of [['0', 200], ['300', 500], ['', 1200], ['lots', 1200], ['-5', 1200]] as const) {
  process.env['JARVIS_FALLBACK_THINKING_TOKENS'] = value;
  await outcome(say);
  ok(`JARVIS_FALLBACK_THINKING_TOKENS="${value}": ${want}`, asked.at(-1).max_tokens === want, String(asked.at(-1).max_tokens));
}
delete process.env['JARVIS_FALLBACK_THINKING_TOKENS'];
await outcome({ messages: say.messages });
ok('a call without a limit keeps the old one (1500)', asked.at(-1).max_tokens === 1500, String(asked.at(-1).max_tokens));

console.log('\n--- 2. No text is not an answer ---');
set({ thinks: 5_000, answer: WHOLE });
r = await outcome(say);
ok('all of it spent on thinking: an error naming the limit', r.content === undefined && /max_tokens budget \(1200\)/.test(r.error ?? ''), JSON.stringify(r));
ok('…which the status line counts as a bad reply', classifyLLMError(new Error(r.error ?? '')).kind === 'bad_response', classifyLLMError(new Error(r.error ?? '')).kind);
for (const [what, raw] of [['an empty text', { content: '', finish_reason: 'stop' }], ['no text at all', { content: null, finish_reason: 'stop' }], ['only spaces', { content: ' \n', finish_reason: 'stop' }],
  ['only thinking', { content: '<think>The owner wants…</think>', finish_reason: 'stop' }], ['thinking cut off', { content: '<think>The owner wants a server, so', finish_reason: 'length' }]] as const) {
  set({ raw });
  r = await outcome(say);
  ok(`${what}: an error, not an answer`, r.content === undefined && /empty content|max_tokens budget/.test(r.error ?? ''), JSON.stringify(r));
}
set({ tools: [{ name: 'dev', args: { action: 'servers' } }] });
const called = await backup.chat({ ...say, tools: [{ type: 'function' }] } as any).catch((e) => ({ content: undefined, tool_calls: undefined, error: String(e) }));
ok('a tool call without text is an answer', called.tool_calls?.[0]?.function.name === 'dev');

console.log('\n--- 3. Still cut off ---');
for (const [what, content, want] of [
  ['ends inside its second sentence', 'Sir, nothing was started. I only checked the list of', 'Sir, nothing was started.'],
  ['…also after a question', 'Shall I start it? It would use port 3456 and', 'Shall I start it?'],
  ['a number is not the end of a sentence', 'Sir, it took 3.5 seconds. The next one took 2.', 'Sir, it took 3.5 seconds.'],
  ['a closing quote belongs to the sentence', 'It says "hello." Then it', 'It says "hello."'],
  ['a list number is not a sentence', 'Two things are left.\n1. The first is\n2. ', 'Two things are left.'],
] as const) {
  set({ raw: { content, finish_reason: 'length' } });
  r = await outcome(say);
  ok(what, r.content === want, JSON.stringify(r));
}
set({ raw: { content: 'Sir, the only thing that ran was a read-only check listing', finish_reason: 'length' } });
r = await outcome(say);
ok('not one whole sentence: an error, not half a sentence', r.content === undefined && /max_tokens budget/.test(r.error ?? ''), JSON.stringify(r));
set({ raw: { content: 'Nothing was started, sir', finish_reason: 'stop' } });
ok('a finished reply without a full stop is kept', (await outcome(say)).content === 'Nothing was started, sir');
set({ raw: { content: '{"steps": ["Open it. Then', finish_reason: 'length' } });
ok('a cut-off plan is passed on as it came', (await outcome({ ...say, category: 'planning' })).content === '{"steps": ["Open it. Then');

console.log('\n--- 4. What JARVIS says ---');
{
  const { registerAllTools } = await import('../core/tools/index.js');
  const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
  const { orchestrator } = await import('../core/orchestrator.js');
  const { modelRouter } = await import('../bridge/modelRouter.js');
  const { nodeBridge } = await import('../bridge/nodeBridge.js');
  await (await import('../memory/memoryManager.js')).memoryManager.init();
  await (await import('../core/goalManager.js')).goalManager.init();
  registerAllTools();
  await (orchestrator as any).skillsReady;
  // The main model is down for the whole section; the backup is the real provider, talking to the stand-in.
  const down = async () => { throw new Error('LLM_TIMEOUT after 10000ms'); };
  (modelRouter as any).registerProvider((modelRouter as any).primary, { isConfigured: () => true, chat: down, streamChat: async function* () { await down(); yield ''; } });
  const spoken: string[] = [];
  installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
  const tool = toolRegistryV2.get('list_capabilities')! as any;
  tool.execute = async () => JSON.stringify({ success: true, groups: ['apps', 'browser'] });
  const tab = toolRegistryV2.get('control_browser')! as any;
  tab.execute = async () => JSON.stringify({ success: true, action: 'refreshTab', target: 'youtube', message: 'Refreshed "YouTube" (checked: the page loaded again)', error: null });
  tab.requiredLevel = 0;
  const ask = async (m: Partial<typeof model>, input = 'start the dev server on port 3456', step: { name: string; args: unknown } = { name: 'list_capabilities', args: {} }) => {
    spoken.length = 0;
    set({ ...m, tools: [step] });
    await orchestrator.process(input, 'cli');
    await new Promise((res) => setTimeout(res, 100));
    return spoken.join(' | ');
  };
  const HONEST = 'Sir, I only looked at what I can do. No server was started.';
  let heard = await ask({ thinks: 260, answer: HONEST });
  ok('the owner\'s request of 2026-12-23: the whole reply is said', heard.includes(HONEST), heard);
  heard = await ask({ thinks: 5_000, answer: HONEST });
  ok('the backup only thinks: JARVIS still says something, from what the steps show', /didn't|nothing/i.test(heard) && !/undefined|think/i.test(heard), heard || '(silence)');
  // An action that was checked: its reply is streamed when the model can stream, another path in the orchestrator.
  const refresh = ['refresh the youtube tab', { name: 'control_browser', args: { action: 'refresh', target: 'youtube' } }] as const;
  heard = await ask({ thinks: 260, answer: 'I refreshed the YouTube tab, sir. The page loaded again.' }, ...refresh);
  ok('a checked action: the whole reply is said', heard.includes('I refreshed the YouTube tab, sir.') && heard.includes('The page loaded again.'), heard);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
server.close();
process.chdir(os.tmpdir());
try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* a temp folder */ }
process.exit(failed > 0 ? 1 : 0);
