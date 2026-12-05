/**
 * scripts/ttsProbe.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The listening test for Gemini TTS through OpenRouter (Step A, before JARVIS
 * uses it). Makes the same sentence in English, Urdu and Pashto with
 * Gemini 3.8 Flash-Lite TTS and Gemini 3.8 Flash TTS, saves each as a WAV file
 * to listen to, and prints for each: time taken, audio length, file size,
 * failure reason, and the cost when OpenRouter reports it.
 *
 * It costs a little: six short sentences. Run it only after the owner agrees.
 * Uses the voice, style and ZDR settings from .env (config/ttsConfig.ts) and
 * the key from JARVIS_TTS_API_KEY, OPENROUTER_API_KEY or JARVIS_JEV_API_KEY. The key is never
 * printed. JARVIS does not need to run, and nothing in JARVIS changes.
 *
 *   npx tsx scripts/ttsProbe.ts                 files in %USERPROFILE%\jarvis-tts-samples
 *   npx tsx scripts/ttsProbe.ts D:\some\folder  files there
 */

import 'dotenv/config';
import * as dotenv from 'dotenv';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { ttsConfig, type GeminiTtsTier } from '../config/ttsConfig.js';
import { synthesizeGemini } from '../core/tts/openRouterTts.js';

// The same meaning in each language. Check the Urdu and Pashto wording before
// judging the voice: a mistake here is not the model's.
const SAMPLES: { lang: string; name: string; text: string }[] = [
  { lang: 'en', name: 'English', text: 'Good evening, sir. Your meeting starts in ten minutes, and the weather is clear today.' },
  { lang: 'ur', name: 'Urdu', text: 'شام بخیر جناب۔ آپ کی میٹنگ دس منٹ میں شروع ہوگی، اور آج موسم صاف ہے۔' },
  { lang: 'ps', name: 'Pashto', text: 'ماښام مو پخير، صاحب. ستاسو ناسته به په لسو دقيقو کې پيل شي، او نن هوا صافه ده.' },
];
const TIERS: GeminiTtsTier[] = ['flash-lite', 'flash'];

const env = { ...process.env, JARVIS_TTS_GEMINI: 'on' };
const cfg = ttsConfig(env);
if (!cfg.apiKey) {
  console.error('No OpenRouter key: put it in .env as JARVIS_TTS_API_KEY=... and run this again.');
  process.exit(1);
}
if (cfg.voiceProblem) console.warn(`Note: ${cfg.voiceProblem}.`);
const outDir = process.argv[2] || path.join(os.homedir(), 'jarvis-tts-samples');
fs.mkdirSync(outDir, { recursive: true });
// dotenv never overrides a variable Windows already has, so say where the key came from.
let inDotEnv = false;
try { inDotEnv = cfg.keySource in dotenv.parse(fs.readFileSync('.env')); } catch { /* no .env */ }
console.log(`Gemini TTS listening test: voice ${cfg.voice}, ZDR ${cfg.zdr ? 'on' : 'off'}, time limit ${cfg.timeoutMs} ms, key from ${cfg.keySource}${inDotEnv ? ' in .env' : ' (set outside .env, e.g. in Windows)'}.`);
console.log(`Style: ${cfg.style}`);
console.log(`Files: ${outDir}\n`);

interface Row { tier: GeminiTtsTier; lang: string; ok: boolean; ms: number; seconds?: number; kb?: number; file?: string; reason?: string; id?: string; cost?: number }
const rows: Row[] = [];
let accountProblem = false;
probe: for (const tier of TIERS) {
  for (const s of SAMPLES) {
    const r = await synthesizeGemini(s.text, tier, { ...cfg, timeoutMs: Math.max(cfg.timeoutMs, 20_000) }, { env });
    if (r.ok) {
      const file = path.join(outDir, `${tier}-${s.lang}.wav`);
      fs.writeFileSync(file, r.wav);
      rows.push({ tier, lang: s.name, ok: true, ms: r.latencyMs, seconds: r.seconds, kb: Math.round(r.wav.length / 1024), file, ...(r.generationId ? { id: r.generationId } : {}) });
      console.log(`${tier.padEnd(10)} ${s.name.padEnd(7)} OK   ${String(r.latencyMs).padStart(5)} ms, ${r.seconds.toFixed(1)} s of audio, ${Math.round(r.wav.length / 1024)} KB → ${file}`);
    } else {
      rows.push({ tier, lang: s.name, ok: false, ms: r.latencyMs, reason: `${r.reason}: ${r.detail}` });
      console.log(`${tier.padEnd(10)} ${s.name.padEnd(7)} FAILED after ${r.latencyMs} ms: ${r.reason} (${r.detail})`);
      // The same key serves both models: stop everything, not just this model.
      if (r.scope === 'account') { accountProblem = true; console.log('\nAn account problem (key or credit): stopping here.'); break probe; }
    }
  }
}

// The cost, from OpenRouter's generation record, when it is ready.
const withId = rows.filter((r) => r.id);
if (withId.length) {
  await new Promise((r) => setTimeout(r, 3_000));
  for (const row of withId) {
    try {
      const res = await fetch(`${cfg.baseURL}/v1/generation?id=${encodeURIComponent(row.id!)}`, { headers: { Authorization: `Bearer ${cfg.apiKey}` }, signal: AbortSignal.timeout(8_000) });
      const j = (await res.json()) as { data?: { total_cost?: unknown } };
      if (typeof j?.data?.total_cost === 'number') row.cost = j.data.total_cost;
    } catch { /* not available */ }
  }
}

console.log('\nSummary:');
for (const tier of TIERS) {
  const mine = rows.filter((r) => r.tier === tier);
  const good = mine.filter((r) => r.ok);
  const cost = good.reduce((s, r) => s + (r.cost ?? 0), 0);
  const costKnown = good.length > 0 && good.every((r) => r.cost !== undefined);
  const avg = good.length ? Math.round(good.reduce((s, r) => s + r.ms, 0) / good.length) : 0;
  console.log(`  ${tier === 'flash' ? 'Gemini Flash     ' : 'Gemini Flash-Lite'}: ${good.length}/${mine.length} made, average ${avg} ms`
    + `, cost ${costKnown ? `$${cost.toFixed(6)} for ${good.length} sentences` : 'not reported yet'}.`);
}
if (rows.some((r) => r.ok)) console.log('\nNow listen to the WAV files (double-click them). For each language and model, note: pronunciation, how natural it sounds, speed, pauses, clarity.');
else if (accountProblem) console.log(`\nNo audio made. The key in ${cfg.keySource} belongs to an OpenRouter account without credit or is wrong. Add credit to that account (openrouter.ai, Settings, Credits), or put a key of an account with credit in .env as JARVIS_TTS_API_KEY=..., then run this again.`);
process.exit(rows.some((r) => r.ok) ? 0 : 1);
