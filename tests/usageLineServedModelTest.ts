/**
 * tests/usageLineServedModelTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The "[LLM usage]" console line names the model that answered.
 *
 * On the owner's PC (2026-12-01) the fallback provider answered with
 * qwen/qwen3.8-27b, but the line said "openai gemini-3.5-flash": it printed
 * the model JARVIS asked for. The usage record already keeps the answering
 * model (servedModel); only the line was wrong. Providers are stand-ins here.
 *
 *   1. the fallback answers with another model: the line shows both,
 *      "gemini-3.5-flash → qwen/qwen3.8-27b"
 *   2. the model that answered is the one asked for: the line is unchanged
 */

import { ModelRouter } from '../bridge/modelRouter.js';
import type { ILLMProvider, ILLMRequest, ILLMResponse } from '../bridge/llmTypes.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

function provider(behaviour: 'throw' | string): ILLMProvider & { isConfigured(): boolean } {
  return {
    isConfigured: () => true,
    async chat(_req: ILLMRequest): Promise<ILLMResponse> {
      if (behaviour === 'throw') throw new Error('busy');
      return { content: 'ok', model: behaviour };
    },
  };
}

const lines: string[] = [];
const realLog = console.log;
console.log = (...args: unknown[]) => { const s = args.map(String).join(' '); if (s.startsWith('[LLM usage]')) lines.push(s); else realLog(...args); };
const req = (n: number): ILLMRequest => ({ model: 'gemini-3.5-flash', messages: [{ role: 'user', content: `question ${n}` }], category: 'planning' });

realLog('\n=== The usage line names the model that answered ===\n');

{
  const router = new ModelRouter('groq');
  router.registerProvider('groq', provider('throw'));
  router.registerProvider('openai', provider('qwen/qwen3.8-27b'));
  lines.length = 0;
  await router.chat(req(1));
  const line = lines.find((l) => l.includes('openai')) ?? '';
  ok('1. the fallback line shows the answering model', line.includes('gemini-3.5-flash → qwen/qwen3.8-27b'), line);
}

{
  const router = new ModelRouter('groq');
  router.registerProvider('groq', provider('gemini-3.5-flash'));
  router.registerProvider('openai', provider('qwen/qwen3.8-27b'));
  lines.length = 0;
  await router.chat(req(2));
  const line = lines[0] ?? '';
  ok('2. same model: the line is unchanged', line.includes(' gemini-3.5-flash planning:') && !line.includes('→'), line);
}

console.log = realLog;
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
