/** Which model is asked, in which order, and what exactly is sent (bridge/): tests/record/recorder.ts. */

import { answer, plain, type Case, type Recording } from './recorder.js';

type Env = Record<string, string>;
const CATEGORIES = ['intent', 'conversation', 'planning', 'repair_plan', 'coding', 'review'] as const;
const SETTINGS: Env[] = [
  {}, { JARVIS_MODEL_PLANNING: 'openai:gpt-x' }, { JARVIS_MODEL_PLANNING: 'anthropic:claude-x' }, { JARVIS_MODEL_PLANNING: 'just-a-model' }, { JARVIS_MODEL_PLANNING: 'nobody:model' }, { JARVIS_MODEL_PLANNING: ' ' },
  { JARVIS_MODEL_CODING: 'anthropic:claude-x', JARVIS_MODEL_REVIEW: 'openai:gpt-x' }, { JARVIS_MODEL_CONVERSATION: 'groq:fast' },
  { JARVIS_MODEL_AGENT_CODING_AGENT: 'anthropic:claude-x', JARVIS_MODEL_AGENT_QA_AGENT: 'openai:gpt-x' }, { JARVIS_MODEL_AGENT_RESEARCH_AGENT: 'openai:gpt-x' }, { JARVIS_MODEL_AGENT_CODING_AGENT: 'openai:gpt-x', JARVIS_MODEL_AGENT_QA_AGENT: 'openai:gpt-x' },
  { JARVIS_QA_REQUIRE_INDEPENDENT: 'true' }, { JARVIS_QA_REQUIRE_INDEPENDENT: 'off', JARVIS_MODEL_AGENT_QA_AGENT: 'openai:gpt-x' },
];

async function under<T>(env: Env, fn: () => Promise<T>): Promise<T> {
  Object.assign(process.env, env);
  try { return await fn(); } finally { for (const k of Object.keys(env)) delete process.env[k]; }
}

const says = (content: string, more = {}) => ({ status: 200, body: { model: 'served-model', choices: [{ finish_reason: 'stop', message: { content } }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 }, ...more } });
const busy = (status: number, message = 'high demand') => ({ status, body: { error: { message } } });
const TOOL = { type: 'function', function: { name: 'web_search', description: 'Searches.', parameters: { type: 'object', properties: { query: { type: 'string', description: 'What' } }, required: ['query'] } } };
const TALK = [
  { role: 'system', content: 'You are JARVIS.' }, { role: 'system', content: 'Be brief.' }, { role: 'user', content: 'find cats' },
  { role: 'assistant', content: '', tool_calls: [{ id: 'c1', type: 'function', function: { name: 'web_search', arguments: '{"query":"cats"}' }, extra_content: { google: { thought_signature: 'sig' } } }] },
  { role: 'tool', tool_call_id: 'c1', name: 'web_search', content: 'Cat - Wikipedia' }, { role: 'user', content: 'and dogs; password: correct-horse-battery' },
];
const called = { status: 200, body: { choices: [{ finish_reason: 'tool_calls', message: { content: 'I look', tool_calls: [{ id: 'c9', type: 'function', function: { name: 'web_search', arguments: '{"query":"dogs"}' }, extra_content: { google: { thought_signature: 's2' } } }, { type: 'function', function: { name: 'x' } }] } }] } };

interface Ask { about: string; request: Record<string, unknown>; server: Array<{ status: number; body: unknown }> }
const ASKS: Ask[] = [
  { about: 'a plain question', request: { messages: [{ role: 'user', content: 'q1' }] }, server: [says('hello')] },
  { about: 'the same again within a minute', request: { messages: [{ role: 'user', content: 'q1' }] }, server: [says('not asked')] },
  { about: 'a whole talk with tools', request: { messages: TALK, tools: [TOOL], tool_choice: 'auto', max_tokens: 200, temperature: 0.1 }, server: [called] },
  { about: 'busy twice, then the fast model', request: { messages: [{ role: 'user', content: 'q2' }] }, server: [busy(503), busy(503), says('fast')] },
  { about: 'exactly this model, busy', request: { model: 'm1', exactModel: true, messages: [{ role: 'user', content: 'q3' }] }, server: [busy(503), busy(503), busy(503)] },
  { about: 'a wrong key', request: { messages: [{ role: 'user', content: 'q4' }] }, server: [busy(401, 'invalid key')] },
  { about: 'no credit', request: { messages: [{ role: 'user', content: 'q5' }] }, server: [busy(402, 'payment required')] },
  { about: 'no answer in the answer', request: { messages: [{ role: 'user', content: 'q6' }] }, server: [{ status: 200, body: {} }, says('second')] },
  { about: 'everything spent on thinking', request: { max_tokens: 20, messages: [{ role: 'user', content: 'q7' }] }, server: [{ status: 200, body: { choices: [{ finish_reason: 'length', message: { content: '' } }] } }] },
  { about: 'too many at once', request: { messages: [{ role: 'user', content: 'q8' }] }, server: [busy(429, 'quota'), says('fast one')] },
];

export const models = (work: string): Recording => ({
  name: 'models',
  about: 'Which model is asked for what, who answers when one fails, and the exact text sent to each provider',
  async cases() {
    const categories = await import('../../bridge/modelCategories.js') as any;
    const { ModelRouter, modelFor } = await import('../../bridge/modelRouter.js') as any;
    const { GroqProvider } = await import('../../bridge/groqProvider.js') as any;
    const { OpenAICompatibleProvider } = await import('../../bridge/openaiProvider.js') as any;
    const { AnthropicProvider } = await import('../../bridge/anthropicProvider.js') as any;
    const { resolveProviderSettings } = await import('../../config/llmconfig.js') as any;
    const { classifyLLMError } = await import('../../bridge/llmStatus.js') as any;
    const cases: Case[] = [];

    for (const env of SETTINGS) cases.push({ in: { settings: env }, out: await under(env, async () => ({
      routes: Object.fromEntries(CATEGORIES.map((c) => [c, categories.routeFor(c)])),
      agents: Object.fromEntries(['coding_agent', 'qa_agent', 'research_agent'].map((r) => [r, categories.routeFor('planning', process.env, r)])),
      helperOfQa: categories.inheritedRoute('planning', 'qa_agent') ?? null, qa: categories.agentIndependence(), qaMustDiffer: categories.qaIndependenceRequired(),
    })) });
    for (const env of [{}, { GEMINI_API_KEY: 'k' }, { GROQ_API_KEY: 'k' }, { GROQ_API_KEY: 'k', GEMINI_API_KEY: 'k' }, { JARVIS_LLM_PROVIDER: 'gemini' }, { JARVIS_LLM_PROVIDER: 'anthropic', ANTHROPIC_API_KEY: 'k', GEMINI_API_KEY: 'k' }, { JARVIS_LLM_PROVIDER: 'anthropic' }, { JARVIS_LLM_PROVIDER: 'chatgpt', GEMINI_API_KEY: 'k' }, { GEMINI_API_KEY: 'k', GEMINI_API_URL: 'https://x.y/v1beta/', JARVIS_LLM_REASONING_EFFORT: 'high' }, { GEMINI_API_KEY: 'your_key_here', JARVIS_LLM_REASONING_EFFORT: 'lots' }, { GEMINI_API_KEY: 'k', JARVIS_LLM_REASONING_EFFORT: 'off', JARVIS_BRAIN_MODEL: 'b', JARVIS_FAST_MODEL: 'f' }] as Env[]) {
      cases.push({ in: { keysAndSettings: env }, out: resolveProviderSettings(env) });
    }

    // Who is asked, in which order, with stand-ins for every provider.
    const FAILS: Array<[string, Env, Record<string, string>, Record<string, unknown>?]> = [
      ['the first answers', {}, {}], ['the first is down', {}, { gemini: '503 high demand' }], ['both down', {}, { gemini: '503 high demand', openai: '402 no credit' }],
      ['a model of its own for planning', { JARVIS_MODEL_PLANNING: 'openai:gpt-x' }, {}, { category: 'planning' }], ['that one down', { JARVIS_MODEL_PLANNING: 'openai:gpt-x' }, { openai: '500 broken' }, { category: 'planning' }],
      ['coding wants exactly its model', { JARVIS_MODEL_CODING: 'openai:gpt-x' }, { openai: '500 broken' }, { category: 'coding' }], ['an agent with its own model', { JARVIS_MODEL_AGENT_RESEARCH_AGENT: 'openai:gpt-x' }, {}, { category: 'planning', agentRole: 'research_agent' }],
      ['a picture nobody can look at', {}, {}, { messages: [{ role: 'user', content: [{ type: 'image_url', image_url: { url: 'data:image/png;base64,AA' } }] }] }],
    ];
    for (const [about, env, fails, request = {}] of FAILS) for (const stream of [false, true]) {
      cases.push({ in: { about, settings: env, down: fails, request, stream }, out: await under(env, async () => {
        const router = new ModelRouter('gemini');
        const asked: unknown[] = [];
        for (const name of ['gemini', 'groq', 'openai']) {
          const step = (r: any) => {
            const { messages: _m, signal: _s, ...rest } = r;
            asked.push({ provider: name, ...rest });
            if (fails[name]) throw Object.assign(new Error(`Request failed with status code ${fails[name]}`), { status: Number(fails[name]!.slice(0, 3)) });
          };
          router.registerProvider(name, {
            capabilities: () => ({ streaming: true, toolCalling: true, structuredOutput: false, imageInput: false, audioInput: false, audioOutput: false, webSearch: false, reportsUsage: true, reportsStreamUsage: true, cancellation: true, ownBreaker: false }),
            isConfigured: () => name !== 'groq',
            chat: async (r: any) => { step(r); return { content: `${name} here`, model: r.model }; },
            streamChat: async function* (r: any) { step(r); yield name; yield ' here'; },
          });
        }
        const full = { messages: [{ role: 'user', content: about }], ...request };
        const got = await answer(async () => {
          if (!stream) return router.chat(full);
          let text = ''; for await (const piece of router.streamChat(full)) text += piece; return text;
        });
        return plain({ asked, got }, work);
      }) });
    }
    for (const [provider, model] of [['gemini', 'claude-x'], ['gemini', undefined], ['openai', 'brain-model'], ['anthropic', 'brain-model'], ['anthropic', 'fast-model']]) cases.push({ in: { modelFor: provider, asked: model ?? null }, out: modelFor(provider, model) ?? null });

    // The exact text sent. The server is a stand-in.
    const network = globalThis.fetch;
    for (const ask of ASKS) {
      const sent: unknown[] = [];
      const left = [...ask.server];
      globalThis.fetch = (async (url: unknown, init: any) => {
        sent.push({ to: String(url), method: init.method, headers: Object.keys(init.headers), body: JSON.parse(init.body) });
        const a = left.shift() ?? busy(500, 'the script is over');
        return new Response(JSON.stringify(a.body), { status: a.status, headers: { 'Content-Type': 'application/json' } });
      }) as typeof fetch;
      const got = await answer(() => new GroqProvider(ask.about.startsWith('too many') || ask.about.startsWith('exactly') ? { isolatedState: true } : {}).chat(ask.request));
      cases.push({ in: { ...ask, provider: 'gemini' }, out: { sent, got } });
    }
    globalThis.fetch = network;
    for (const ask of ASKS.filter((a) => /talk|plain|thinking|credit/.test(a.about))) {
      const sent: unknown[] = [];
      const provider = new OpenAICompatibleProvider('https://openrouter.ai/api/v1', 'k', 'backup-model');
      provider.client = { post: async (path: string, body: unknown) => {
        sent.push({ path, body });
        const a = ask.server[0]!;
        if (a.status >= 400) throw Object.assign(new Error(`Request failed with status code ${a.status}`), { response: { status: a.status, data: a.body } });
        return { data: a.body };
      } };
      cases.push({ in: { ...ask, provider: 'backup' }, out: { sent, got: await answer(() => provider.chat({ ...ask.request, category: 'conversation' })) } });
    }
    for (const extra of [{}, { exactModel: true }, { tool_choice: 'none' }, { tool_choice: 'required' }]) {
      const sent: unknown[] = [];
      const provider = new AnthropicProvider({}, () => ({
        models: { retrieve: async (id: string) => ({ id }) },
        beta: { messages: { create: async (params: unknown) => { sent.push(params); return { model: 'claude-x', stop_reason: 'tool_use', content: [{ type: 'text', text: 'I look.' }, { type: 'tool_use', id: 't1', name: 'web_search', input: { query: 'dogs' } }], usage: { input_tokens: 7, output_tokens: 3 } }; } } },
      }) as never);
      cases.push({ in: { provider: 'anthropic', request: { model: 'claude-x', messages: TALK, tools: [TOOL], ...extra } }, out: { sent, got: await answer(() => provider.chat({ model: 'claude-x', messages: TALK, tools: [TOOL], ...extra })) } });
    }
    for (const [status, message] of [[401, 'invalid key'], [402, 'credit'], [403, 'no'], [404, 'no such model'], [429, 'quota'], [500, 'x'], [503, 'high demand'], [0, 'fetch failed'], [0, 'The operation was aborted due to timeout'], [0, 'strange']] as Array<[number, string]>) {
      cases.push({ in: { error: message, status }, out: classifyLLMError(Object.assign(new Error(message), status ? { status } : {})) });
    }
    // A call without a number of its own gets one from the clock.
    return cases.map((c) => ({ in: c.in, out: JSON.parse(JSON.stringify(plain(c.out, work)).replace(/call_\d{13}_/g, 'call_<time>_')) }));
  },
});
