/**
 * tests/cliInputTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Typed input with no words (owner's PC, 2026-12-07 18:27): a stray "\" was
 * sent to Gemini, which answered with a guess from an earlier conversation
 * ("remember that I am not a moving person").
 *
 * Owner-approved rule (2026-12-07):
 *   1. Typed input with no letter or digit in any language is ignored
 *      (core/cliInput.ts).
 *   2. Text in any language, numbers and the console commands still pass.
 *   3. jarvis.ts checks it before the input goes to the orchestrator, after
 *      the approval answer (the CLI loop only runs inside the app, so its
 *      source is checked).
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== Typed input with no words is not sent to the model ===\n');

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
let hasNoWords: ((text: string) => boolean) | undefined;
try {
  hasNoWords = (await import('../core/cliInput.js')).hasNoWords;
} catch (err) {
  ok('(setup) core/cliInput.ts exists', false, (err as Error).message.slice(0, 80));
}

if (hasNoWords) {
  const noWords = ['\\', '...', '?!', '/', '  ;; ', '\\\\'];
  const kept = ['hi', '2+2', 'what is 5 * 3', 'کیا حال ہے', 'exit', 'status', 'APPROVE', 'open notepad', '7'];
  const missed = noWords.filter((t) => !hasNoWords!(t));
  ok('1. input with no letter or digit is ignored', missed.length === 0, JSON.stringify(missed));
  const blocked = kept.filter((t) => hasNoWords!(t));
  ok('2. text in any language, numbers and console commands pass', blocked.length === 0, JSON.stringify(blocked));
}

const main = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
const loop = main.slice(main.indexOf("rl.on('line'"));
const check = loop.indexOf('hasNoWords(');
const approval = loop.indexOf('approvalGate.offerConsoleAnswer(');
const send = loop.search(/orchestrator\.(?:process|handle)\w*\(/);
ok('3. jarvis.ts checks typed input for words', check > 0, `at ${check}`);
ok('3. …after the approval answer and before the input reaches the orchestrator', check > approval && approval >= 0 && (send < 0 || check < send), `approval ${approval}, check ${check}, orchestrator ${send}`);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
