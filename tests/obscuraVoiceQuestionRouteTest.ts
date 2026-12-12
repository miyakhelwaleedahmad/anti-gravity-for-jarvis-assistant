/**
 * tests/obscuraVoiceQuestionRouteTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-12, the first spoken Obscura requests:
 *
 *   "search something in obscure of Browser"  → a web search about Obscura
 *   "obscure of Browser"                      → opened the everyday Chrome
 *   "open of secure Browser"                  → opened the everyday Chrome
 *   "why you are open Chrome"                 → opened Chrome again
 *
 * Google speech never wrote "Obscura", so the Obscura tools were never offered;
 * and a question about opening Chrome was taken as the order to open it.
 *
 *   1. The cleaner reads the heard forms, only before "browser", as "obscura".
 *   2. Nothing else changes: "obscure" as an ordinary word stays.
 *   3. The planner offers the Obscura tools for the owner's three sentences.
 *   4. A question or a "don't" before "open / launch / start" is not an order.
 *   5. Orders still open apps the quick way.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-obscura-voice-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(work, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;
delete process.env['JARVIS_OBSCURA_PATH'];
delete process.env['JARVIS_OBSIDIAN_VAULT'];
process.chdir(work);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const { normalizeVoiceInput } = await import('../core/voiceInput.js');
const { matchDeterministicCommand } = await import('../core/deterministicRoutes.js');
const { registerAllTools } = await import('../core/tools/index.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');

try {
  registerAllTools();

  // ── 1. Heard forms of "Obscura" ─────────────────────────────────────────────
  console.log('\n--- 1. "obscure of / of secure … browser" is Obscura ---');
  const HEARD: Array<[string, string]> = [
    ['search something in obscure of Browser', 'search something in obscura browser'],
    ['obscure of Browser', 'obscura browser'],
    ['open of secure Browser', 'open obscura browser'],
    ['open obscurer browser', 'open obscura browser'],
    ['use obscure a browser to read example.com', 'use obscura browser to read example.com'],
    ['Obscura browser', 'obscura browser'],
  ];
  for (const [raw, want] of HEARD) {
    const got = normalizeVoiceInput(raw);
    ok(`"${raw}" → "${want}"`, got === want, got);
  }

  // ── 2. Ordinary words stay ──────────────────────────────────────────────────
  console.log('\n--- 2. Nothing else changes ---');
  const SAME: Array<[string, string]> = [
    ['play an obscure song', 'play an obscure song'],
    ['find an obscure browser for linux', 'find an obscure browser for linux'],
    ['the origin is obscure of course', 'the origin is obscure of course'],
    ['tell me about of secure software', 'tell me about of secure software'],
    ['open browser', 'open browser'],
  ];
  for (const [raw, want] of SAME) {
    const got = normalizeVoiceInput(raw);
    ok(`"${raw}" stays "${want}"`, got === want, got);
  }

  // ── 3. Planner ──────────────────────────────────────────────────────────────
  console.log('\n--- 3. The planner offers Obscura ---');
  for (const words of ['search something in obscure of Browser', 'obscure of Browser', 'open of secure Browser']) {
    const offered = selectPlanningToolNames(words);
    ok(`"${words}": Obscura offered`, offered.includes('obscura_browse') && offered.includes('obscura_read') && offered.length <= 8, offered.join(', '));
  }
  for (const words of ['play an obscure song', 'open browser']) {
    const offered = selectPlanningToolNames(words);
    ok(`"${words}": Obscura not offered`, !offered.some((t) => t.startsWith('obscura_')), offered.join(', '));
  }
  for (const words of ['obscure of Browser', 'open of secure Browser']) {
    const route = matchDeterministicCommand(words);
    ok(`"${words}": not the quick "open Chrome"`, route?.type !== 'open_app', JSON.stringify(route));
  }

  // ── 4. Questions and "don't" ────────────────────────────────────────────────
  console.log('\n--- 4. A question is not an order ---');
  for (const words of [
    'why you are open Chrome',
    'why did you open chrome',
    'did you open youtube',
    'how do I open notepad',
    'when did you launch spotify',
    'is it you who opened chrome',
    'what did you start',
    "don't open chrome",
    'do not open youtube',
    'never open chrome',
  ]) {
    const route = matchDeterministicCommand(words);
    ok(`"${words}": nothing opened`, route?.type !== 'open_app', JSON.stringify(route));
  }

  // ── 5. Orders still work ────────────────────────────────────────────────────
  console.log('\n--- 5. Orders still open apps ---');
  const ORDERS: Array<[string, string]> = [
    ['open chrome', 'chrome'],
    ['open YouTube', 'youtube'],
    ['Jarvis open YouTube', 'youtube'],
    ['can you open chrome', 'chrome'],
    ['could you please open notepad', 'notepad'],
    ['please launch spotify', 'spotify'],
    ['start calculator', 'calculator'],
    ['ok open youtube', 'youtube'],
    ['now open chrome', 'chrome'],
    ['open browser', 'chrome'],
    ['open the browser for me', 'chrome'],
  ];
  for (const [words, target] of ORDERS) {
    const route = matchDeterministicCommand(words);
    ok(`"${words}": opens ${target}`, route?.type === 'open_app' && route.target === target, JSON.stringify(route));
  }
} catch (err) {
  ok('test ran without an exception', false, err instanceof Error ? err.stack ?? err.message : String(err));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(work, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
