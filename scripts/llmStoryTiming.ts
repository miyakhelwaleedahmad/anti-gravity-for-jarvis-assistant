/**
 * scripts/llmStoryTiming.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Where the time goes when JARVIS asks the model for a story. On the owner's
 * PC (2026-12-03 and 2026-12-04) Gemini did not answer "I can't sleep, tell me
 * a story" within the 10 s failover limit, 3 times out of 3, while a one-word
 * health check took 0.5 s.
 *
 * Sends the same kind of request JARVIS sends (its system prompt, the story
 * instruction, the owner's sentence, the same max_tokens, temperature and
 * reasoning_effort) to the configured provider, once to the brain model and
 * once to the fast model, and prints for each:
 *   - when the first part of the answer arrived,
 *   - the total time,
 *   - the answer's length and token counts, including thinking tokens when the
 *     provider reports them.
 *
 * Read-only: nothing is saved and JARVIS does not need to run. The API key is
 * read from .env and never printed.
 *
 *   npx tsx scripts/llmStoryTiming.ts            1 run per model
 *   npx tsx scripts/llmStoryTiming.ts 3          3 runs per model
 */

import { llmConfig } from '../config/llmconfig.js';
import { creativeLength } from '../core/creativeRequest.js';

const ASK = "I can't sleep, tell me a story";
const MAX_TOKENS = Math.min(llmConfig.maxTokens ?? 4096, 1024); // as bridge/groqProvider.ts plans
const LIMIT_MS = Number(process.env['JARVIS_TIMING_LIMIT_MS'] ?? 45_000);
const runs = Math.max(1, Math.min(10, Number(process.argv[2]) || 1));

interface Timing {
  model: string; ok: boolean; firstMs?: number; totalMs: number; chars: number;
  prompt?: number; output?: number; thinking?: number; finish?: string; error?: string;
}

function messages(): { role: string; content: string }[] {
  const out = [{ role: 'system', content: llmConfig.systemPrompt }];
  let instruction = '';
  try { instruction = creativeLength(ASK)?.instruction ?? ''; } catch { /* the notes are optional here */ }
  if (instruction) out.push({ role: 'system', content: instruction });
  out.push({ role: 'user', content: ASK });
  return out;
}

async function timeOne(model: string): Promise<Timing> {
  const body: Record<string, unknown> = {
    model, messages: messages(), temperature: llmConfig.temperature, max_tokens: MAX_TOKENS,
    stream: true, stream_options: { include_usage: true },
  };
  if (llmConfig.reasoningEffort) body['reasoning_effort'] = llmConfig.reasoningEffort;
  const started = performance.now();
  const ms = () => Math.round(performance.now() - started);
  const t: Timing = { model, ok: false, totalMs: 0, chars: 0 };
  try {
    const res = await fetch(`${llmConfig.baseURL}/chat/completions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${llmConfig.apiKey}` },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(LIMIT_MS),
    });
    if (!res.ok || !res.body) {
      t.error = `HTTP ${res.status}: ${(await res.text().catch(() => '')).replace(/\s+/g, ' ').slice(0, 200)}`;
      t.totalMs = ms();
      return t;
    }
    const decoder = new TextDecoder();
    let buffer = '';
    for await (const chunk of res.body as unknown as AsyncIterable<Uint8Array>) {
      buffer += decoder.decode(chunk, { stream: true });
      const lines = buffer.split('\n');
      buffer = lines.pop() ?? '';
      for (const line of lines) {
        const data = line.replace(/^data:\s*/, '').trim();
        if (!line.startsWith('data:') || !data || data === '[DONE]') continue;
        let event: any;
        try { event = JSON.parse(data); } catch { continue; }
        const choice = event.choices?.[0];
        const text = choice?.delta?.content ?? '';
        if (text) { if (t.firstMs === undefined) t.firstMs = ms(); t.chars += text.length; }
        if (choice?.finish_reason) t.finish = choice.finish_reason;
        if (event.usage) {
          t.prompt = event.usage.prompt_tokens;
          t.output = event.usage.completion_tokens;
          t.thinking = event.usage.completion_tokens_details?.reasoning_tokens ?? event.usage.reasoning_tokens;
        }
      }
    }
    t.ok = t.chars > 0;
    if (!t.ok) t.error = 'no text in the answer';
  } catch (err) {
    const e = err as Error;
    t.error = e.name === 'TimeoutError' || e.name === 'AbortError' ? `no answer within ${LIMIT_MS / 1000}s` : e.message.slice(0, 200);
  }
  t.totalMs = ms();
  return t;
}

const sec = (ms?: number) => (ms === undefined ? '-' : `${(ms / 1000).toFixed(1)}s`);
console.log('\n=== How long the model takes for a story ===\n');
console.log(`Provider: ${llmConfig.provider} (${new URL(llmConfig.baseURL).host})`);
console.log(`Models: brain ${llmConfig.model}, fast ${llmConfig.fastModel}; reasoning_effort=${llmConfig.reasoningEffort ?? 'not sent'}; max_tokens=${MAX_TOKENS}`);
console.log(`Request: "${ASK}" with JARVIS's system prompt and the story instruction (${JSON.stringify(messages()).length} characters)`);
if (!llmConfig.apiKey) {
  console.log('\nNo API key for this provider in .env; nothing was sent.');
  process.exit(1);
}
console.log(`JARVIS gives up on the first model after 10s when a backup follows (JARVIS_LLM_FAILOVER_TIMEOUT_MS).\n`);

const results: Timing[] = [];
for (const model of [...new Set([llmConfig.model, llmConfig.fastModel])]) {
  for (let i = 1; i <= runs; i++) {
    const t = await timeOne(model);
    results.push(t);
    const tokens = t.output === undefined ? 'not reported'
      : `${t.prompt ?? '?'} in, ${t.output} out${t.thinking ? `, of which ${t.thinking} thinking` : ''}`;
    console.log(t.ok
      ? `${model} run ${i}: first words after ${sec(t.firstMs)}, done after ${sec(t.totalMs)}; ${t.chars} characters; tokens: ${tokens}; finish: ${t.finish ?? '-'}`
      : `${model} run ${i}: FAILED after ${sec(t.totalMs)}: ${t.error}`);
  }
}
console.log(`\n=== Done: ${results.filter((r) => r.ok).length} of ${results.length} answered ===`);
process.exit(0);
