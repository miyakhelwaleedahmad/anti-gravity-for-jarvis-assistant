/**
 * tests/hostSettingsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 *  1. .env.example, copied as it is, gives the defaults it documents. A line
 *     left empty is an empty value, not "not set": JARVIS_TOOL_STOP_GRACE_MS=
 *     meant 0 ms instead of 5000, and an empty JARVIS_FALLBACK_BASE_URL= made
 *     JARVIS count a backup provider with no address as configured (2026-12-22).
 *  2. The runner keeps tests off this host's Redis (on the owner's PC, JARVIS's
 *     live cache), except the few that need it: this test is one of the others.
 *
 * Reads and prints only the names and values of .env.example, never of .env.
 */

import dotenv from 'dotenv';
import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n--- 1. A copy of .env.example ---');
const example = dotenv.parse(fs.readFileSync(path.join(repo, '.env.example')));
const NAMES = ['JARVIS_TOOL_STOP_GRACE_MS', 'JARVIS_FALLBACK_BASE_URL', 'JARVIS_FALLBACK_API_KEY', 'JARVIS_FALLBACK_MODEL'];
for (const name of NAMES) {
  if (example[name] === undefined) delete process.env[name]; else process.env[name] = example[name];
}
const { stopGraceMs } = await import('../tools/devTools.js');
const { OpenAICompatibleProvider } = await import('../bridge/openaiProvider.js');
ok('a stopped tool gets the documented 5000 ms', stopGraceMs() === 5_000, String(stopGraceMs()));
const backup = new OpenAICompatibleProvider();
ok('no backup provider is set up', !backup.isConfigured());
ok('…and its address and model are the defaults', (backup as any).baseURL === 'https://api.openai.com/v1' && (backup as any).model === 'gpt-4o-mini', `${(backup as any).baseURL}, ${(backup as any).model}`);

console.log('\n--- 2. This host\'s Redis ---');
ok('the runner points this test at no Redis', process.env['REDIS_HOST'] === '127.0.0.1' && process.env['REDIS_PORT'] === '1', `${process.env['REDIS_HOST']}:${process.env['REDIS_PORT']}`);

console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
