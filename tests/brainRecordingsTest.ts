/**
 * tests/brainRecordingsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 1 of the Rust brain (docs/implementation/JARVIS_RUST_BRAIN.md): today's
 * brain still decides what was recorded in tests/recordings/. The same files
 * are the measure for the brain in Rust. How they are made: tests/record/.
 *
 *   npx tsx tests/brainRecordingsTest.ts --record [name]   only for an intended change
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileOf, FOLDER, line, ownWorkspace, type Recording } from './record/recorder.js';

const work = ownWorkspace();
// As on the owner's PC, on every system: which tools exist does not depend on where this runs.
(await import('../core/capabilities.js')).capabilityHost.platform = () => 'win32';
const { registerAllTools } = await import('../core/tools/index.js');
const say = console.log;
console.log = console.warn = () => {};
registerAllTools();
const { SkillLoader } = await import('../core/skillLoader.js');
await new SkillLoader(path.join(FOLDER, '..', '..', 'skills')).loadSkills();

process.chdir(work); // a path without a folder is read from here
const { words } = await import('./record/words.js');
const guard = await import('./record/guard.js');
const asks = await import('./record/approvals.js');
const { plans, replies, tools } = await import('./record/plans.js');
const { models } = await import('./record/models.js');
const { requests } = await import('./record/requests.js');
const recordings: Recording[] = [
  words(work),
  guard.commands(work), guard.addresses(work), guard.labels(), guard.paths(work), guard.risk(work),
  asks.questions(), asks.answers(), asks.covered(), asks.secrets(), asks.remote(),
  models(work), tools(work), plans(work), replies(work), requests(work),
];

const record = process.argv.includes('--record');
const only = process.argv.slice(2).find((a) => !a.startsWith('--'));
let passed = 0;
let failed = 0;
say('\n=== What the brain decides, as recorded ===\n');
for (const r of recordings) {
  if (only && r.name !== only) continue;
  if (r.windowsOnly && process.platform !== 'win32') { say(`  ${r.name}: for Windows only, not compared here`); continue; }
  const now = (await r.cases()).map(line);
  if (record) {
    fs.writeFileSync(fileOf(r), `${now.join('\n')}\n`);
    say(`  recorded ${now.length} for ${r.name}`);
    continue;
  }
  const then = fs.existsSync(fileOf(r)) ? fs.readFileSync(fileOf(r), 'utf8').trimEnd().split(/\r?\n/) : [];
  const different = now.flatMap((l, i) => (l === then[i] ? [] : [[then[i] ?? '(not recorded)', l]]));
  passed += now.length - different.length;
  failed += different.length + Math.max(0, then.length - now.length);
  say(`  ${r.name}: ${now.length - different.length} of ${now.length} as recorded`);
  for (const [was, is] of different.slice(0, 5)) console.error(`  FAIL: ${r.name}\n    was ${was!.slice(0, 600)}\n    now ${is!.slice(0, 600)}`);
}
say(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(path.dirname(FOLDER));
try { fs.rmSync(work, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
