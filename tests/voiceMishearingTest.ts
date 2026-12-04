/**
 * tests/voiceMishearingTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-03 20:24: Whisper heard "I can't sleep, tell me a story"
 * as "I can't sleep 10 mi story". Without "tell", the request was not taken as
 * a story: no length, no mood, no saved preferences, and the reply was cut to
 * three spoken sentences.
 *
 * "tell me (a)" misheard as "10 / ten mi / me" just before a story, joke,
 * poem … is now read as "tell me a".
 *
 *   1. The cleaned-up text: the owner's sentence and close variants.
 *   2. The story request is recognised again: length, mood, no tools.
 *   3. Nothing else changes: distances, counts, times, a real "tell me".
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-mishearing-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
process.chdir(workspace);

const { normalizeVoiceInput } = await import('../core/voiceInput.js');
const { creativeLength } = await import('../core/creativeRequest.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== Whisper mishearing: "10 mi story" is "tell me a story" ===\n');

// 1. The cleaned-up text.
const fixed: [string, string][] = [
  ["i can't sleep 10 mi story", 'i cant sleep tell me a story'],   // the owner's log
  ["I can't sleep. 10 mi story.", 'i cant sleep tell me a story'],
  ['10 me a story', 'tell me a story'],
  ['Jarvis, 10 mi a joke', 'tell me a joke'],
  ['ten me a poem about the sea', 'tell me a poem about the sea'],
  ['10 mi short story', 'tell me a short story'],
  ['10 mi funny stories', 'tell me funny stories'],
];
for (const [raw, want] of fixed) {
  const got = normalizeVoiceInput(raw);
  ok(`1. "${raw}" → "${want}"`, got === want, got);
}

// 2. The story request is recognised again.
const story = creativeLength("i can't sleep 10 mi story");
ok('2. a story request: medium length', story?.what === 'story' && story?.kind === 'medium', JSON.stringify(story && { what: story.what, kind: story.kind }));
ok('2. the mood is read ("can\'t sleep")', /soothing/.test(story?.instruction ?? ''), (story?.instruction ?? '').slice(0, 120));
ok('2. spoken in full (up to 10 sentences)', story?.maxSpoken === 10, String(story?.maxSpoken));
const tools = selectPlanningToolNames(normalizeVoiceInput("i can't sleep 10 mi story"));
ok('2. no tools are offered for it (like any story)', Array.isArray(tools) && tools.length === 0, JSON.stringify(tools));

// 3. Nothing else changes.
const unchanged: [string, string][] = [
  ['the shop is 10 mi away', 'the shop is 10 mi away'],
  ['set a timer for 10 minutes', 'set a timer for 10 minutes'],
  ['show me 10 stories', 'show me 10 stories'],
  ['tell me a story', 'tell me a story'],
  ['tell me my story preferences', 'tell me my story preferences'],
  ['i ran 10 mi today', 'i ran 10 mi today'],
  ['10 me', '10 me'],
  ['open the story 10 mi file', 'open the story 10 mi file'],
];
for (const [raw, want] of unchanged) {
  const got = normalizeVoiceInput(raw);
  ok(`3. "${raw}" stays "${want}"`, got === want, got);
}
ok('3. a distance is still not a story', creativeLength('the shop is 10 mi away') === null);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
