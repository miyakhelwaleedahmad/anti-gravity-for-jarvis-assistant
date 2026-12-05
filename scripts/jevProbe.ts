/**
 * scripts/jevProbe.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 2 step 1: a live check of Jev 1.13 through OpenRouter's Decisions API,
 * with the same client JARVIS would use (core/decisions/jevClient.ts).
 *
 * Asks N small decisions about made-up sentences (no personal data) and prints
 * for each: the latency, the provider and model that answered, the answers,
 * the token counts and the cost. Then the min, median and max latency and the
 * total cost. These numbers decide whether step 2 (Jev inside JARVIS) is
 * worth it.
 *
 * Needs JARVIS_JEV_API_KEY in .env (an OpenRouter key). JARVIS_JEV_ENABLED is
 * not needed here: the probe turns Jev on for itself. The key is never
 * printed. JARVIS does not need to run, and nothing in JARVIS changes.
 *
 *   npx tsx scripts/jevProbe.ts          5 decisions
 *   npx tsx scripts/jevProbe.ts 10       10 decisions (at most 20)
 */

import 'dotenv/config';
import { JevClient, type JevQuestion } from '../core/decisions/jevClient.js';

const runs = Math.max(1, Math.min(20, Number(process.argv[2]) || 5));

const SENTENCES = [
  'Open the notes app and make a new list for the weekend.',
  'What is the capital of Australia?',
  'Stop the web server on port 3000.',
  'Write a short poem about rain.',
  'Remind me to drink water in twenty minutes.',
];

const QUESTIONS: Record<string, JevQuestion> = {
  needs_computer: {
    type: 'noul',
    instructions: 'Does the request need an action on the computer, rather than only an answer in words?',
    criteria: { true: 'An app, file, process or setting must be used or changed.', false: 'Only a spoken or written answer is needed.' },
  },
  kind: {
    type: 'choice',
    instructions: 'What kind of request is it?',
    criteria: {
      question: 'A factual question.',
      creative: 'A story, poem, joke or other creative text.',
      action: 'Doing something on the computer.',
      reminder: 'A reminder or timer.',
    },
  },
  urgency: {
    type: 'score',
    instructions: 'How soon must this be done?',
    criteria: ['Any time.', 'Within the hour.', 'Right now.'],
  },
};

const env = { ...process.env, JARVIS_JEV_ENABLED: 'true' };
const client = new JevClient({ env });
const status = client.status();
if (!status.keySet) {
  console.error('JARVIS_JEV_API_KEY is empty. Put your OpenRouter key in .env as JARVIS_JEV_API_KEY=... and run this again.');
  process.exit(1);
}
console.log(`Jev probe: ${runs} decision(s), model ${status.model}, ZDR only: ${status.zdr ? 'yes' : 'no'}, time limit ${client.config().timeoutMs} ms.\n`);

const latencies: number[] = [];
let cost = 0;
let costKnown = true;
let failures = 0;
for (let i = 0; i < runs; i++) {
  const sentence = SENTENCES[i % SENTENCES.length]!;
  const r = await client.decide({ state: `The user said: "${sentence}"`, questions: QUESTIONS });
  console.log(`${i + 1}. "${sentence}"`);
  if (!r.ok) {
    failures++;
    console.log(`   FAILED after ${r.latencyMs ?? 0} ms: ${r.reason} (${r.detail})\n`);
    if (r.reason === 'paused' || r.reason === 'auth' || r.reason === 'payment' || r.reason === 'not_found') break;
    continue;
  }
  latencies.push(r.latencyMs);
  if (r.usage.cost === undefined) costKnown = false; else cost += r.usage.cost;
  const show = Object.entries(r.answers).map(([k, a]) => {
    if (a.type === 'noul') return `${k}=${a.noul.toFixed(2)}`;
    if (a.type === 'choice') return `${k}=${a.choice}`;
    if (a.type === 'score') return `${k}=${a.score}`;
    return `${k}=refused`;
  }).join(', ');
  console.log(`   ${r.latencyMs} ms, provider ${r.provider ?? '(not given)'}, model ${r.model}`);
  console.log(`   answers: ${show}`);
  console.log(`   tokens: ${r.usage.inputTokens} in, ${r.usage.outputTokens} out; cost: ${r.usage.cost ?? '(not given)'}\n`);
}

if (latencies.length) {
  const sorted = [...latencies].sort((a, b) => a - b);
  const median = sorted[Math.floor((sorted.length - 1) / 2)]!;
  console.log(`Answered ${latencies.length} of ${runs}. Latency: min ${sorted[0]} ms, median ${median} ms, max ${sorted.at(-1)} ms.`);
  console.log(`Total cost: ${costKnown ? cost.toFixed(8) : `${cost.toFixed(8)} (some answers gave no cost)`} credits.`);
}
if (failures) console.log(`${failures} decision(s) failed; the reasons are above.`);
process.exit(latencies.length ? 0 : 1);
