/**
 * tests/storyMoodTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A story, poem or joke fits the owner's mood and situation (step 3 of the
 * owner's story plan, 2026-12-01): from the request itself, or from what the
 * owner said in the last few minutes. A mood is never saved.
 *
 *   1. moodOf: cues in the request (sad, stressed, can't sleep, bored, happy,
 *      frustrated, for my kids, driving); a negated cue or none → nothing.
 *   2. Recent turns: the owner's words of the last 20 minutes count; older
 *      ones and JARVIS's own replies do not.
 *   3. The story instruction carries the fit; a request that is not a story
 *      gets no instruction; the length still follows the request.
 *   4. Nothing is saved: no long-term fact, no new short-term message.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-story-mood-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
process.chdir(workspace);

const { memoryManager } = await import('../memory/memoryManager.js');
const cr: any = await import('../core/creativeRequest.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

await memoryManager.init();
console.log('\n=== A story fits the owner\'s mood and situation ===\n');

const moodOf = (s: string, recent: { role: string; content: string; timestamp: number }[] = [], now = Date.now()) =>
  (typeof cr.moodOf === 'function' ? cr.moodOf(s, recent, now) : undefined);

// 1. Cues in the request.
const cases: [string, string, RegExp][] = [
  ["I'm sad, tell me a story", 'low', /hopeful/i],
  ['I had a bad day, tell me a story', 'low', /hopeful/i],
  ['cheer me up with a story', 'low', /hopeful/i],
  ["I'm really stressed, tell me a story", 'stressed', /calm/i],
  ["I can't sleep, tell me a story", 'sleep', /soothing/i],
  ['tell me a bedtime story', 'sleep', /soothing/i],
  ["I'm bored, tell me a story", 'bored', /lively|twist/i],
  ["I'm so happy today, tell me a joke", 'happy', /upbeat/i],
  ["I'm frustrated, tell me a joke", 'frustrated', /light|funny/i],
  ['tell me a story for my kids', 'children', /child/i],
  ["tell me a story while I'm driving", 'driving', /by ear|follow/i],
  ["I'm in the car, tell me a joke", 'driving', /by ear|follow/i],
];
for (const [s, kind, guide] of cases) {
  const m = moodOf(s);
  ok(`1. "${s}" → ${kind}`, !!m && m.kinds?.includes(kind) && guide.test(m.guidance ?? ''), JSON.stringify(m));
}
for (const s of ["I'm not sad, tell me a story", 'tell me a story about the moon', 'tell me a sad story', 'tell me a scary story for adults',
  'tell me a story about driving lessons', 'tell me a story about a dog in the car', 'tell me a story with a happy ending', 'tell me a story about children']) {
  const m = moodOf(s);
  ok(`1. "${s}" → no mood`, m === null, JSON.stringify(m));
}
const two = moodOf("I'm sad and I can't sleep, tell me a story");
ok('1. two cues: both fit', !!two && two.kinds.includes('low') && two.kinds.includes('sleep'), JSON.stringify(two));

// 2. Recent turns.
const now = Date.now();
const m1 = moodOf('tell me a story', [{ role: 'user', content: 'I had a really bad day', timestamp: now - 5 * 60_000 }], now);
ok('2. the owner said it 5 minutes ago → it counts', !!m1 && m1.kinds.includes('low'), JSON.stringify(m1));
const m2 = moodOf('tell me a story', [{ role: 'user', content: 'I had a really bad day', timestamp: now - 40 * 60_000 }], now);
ok('2. 40 minutes ago → it does not', m2 === null, JSON.stringify(m2));
const m3 = moodOf('tell me a story', [{ role: 'assistant', content: 'That sounds like a sad day, sir.', timestamp: now - 60_000 }], now);
ok("2. JARVIS's own words do not count", m3 === null, JSON.stringify(m3));
const m4 = moodOf("I'm happy now, tell me a story", [{ role: 'user', content: 'I feel sad', timestamp: now - 10 * 60_000 }], now);
ok('2. the request itself wins over an earlier mood', !!m4 && m4.kinds.includes('happy') && !m4.kinds.includes('low'), JSON.stringify(m4));

// 3. The story instruction.
await memoryManager.addMessage('user', 'I had a really bad day');
const ins = cr.creativeLength('tell me a story')?.instruction ?? '';
ok('3. an earlier "bad day" reaches the story instruction', /hopeful/i.test(ins) && /mood|situation/i.test(ins), ins);
const ins2 = cr.creativeLength("I can't sleep, tell me a short story");
ok('3. the request\'s own cue reaches it, and the length still follows the request', /soothing/i.test(ins2?.instruction ?? '') && ins2?.kind === 'short', JSON.stringify(ins2));
ok('3. not a story: no instruction', cr.creativeLength("I'm sad") === null);

// 4. Nothing is saved.
const facts = memoryManager.getLongTermFacts(100_000).length;
const turns = memoryManager.getShortTerm().length;
cr.creativeLength("I'm sad, tell me a story");
ok('4. a mood is not saved: no fact, no message', memoryManager.getLongTermFacts(100_000).length === facts && memoryManager.getShortTerm().length === turns);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
