/**
 * tests/ownerNotesTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * On the owner's PC (2026-12-27) JARVIS said "you're working on x.py". That
 * file exists only in tests/selfHealingRestartPolicyTest.ts: the tests had
 * their own data folder, but still wrote into the owner's real Obsidian vault,
 * whose path is in .env.
 *
 * Every test now starts with the vault switched off. Empty, not removed:
 * config/llmconfig.ts reads .env again and would put a removed value back.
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

const here = path.dirname(fileURLToPath(import.meta.url));
const NAME = 'JARVIS_OBSIDIAN_VAULT';

console.log('\n=== The tests leave the owner\'s notes alone ===\n');
const runner = fs.readFileSync(path.join(here, 'runAll.ts'), 'utf8');
ok('the runner starts every test without the vault', new RegExp(`\\b${NAME}: '',`).test(runner));

const removes = new RegExp(`delete process\\.env(?:\\['|\\["|\\.)${NAME}`);
const files = fs.readdirSync(here).filter((f) => /\.m?ts$/.test(f));
const bad = files.filter((f) => removes.test(fs.readFileSync(path.join(here, f), 'utf8')));
ok('no test removes the setting, which .env would then put back', bad.length === 0, bad.join(', ') || `${files.length} files read`);

// JARVIS_DATA_ROOT: only the runner sets it before a test starts.
if (process.env['JARVIS_DATA_ROOT']) {
  await import('../config/llmconfig.js');
  const { secondBrain } = await import('../memory/secondBrain.js');
  const { vaultDir } = await import('../core/obsidianMirror.js');
  const st = secondBrain.vault.state();
  ok('after .env was read, the second brain has no vault', !st.ok && st.reason === 'not_configured', st.ok ? 'it has one' : st.reason);
  ok('…nor have the error notes', vaultDir() === undefined);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
