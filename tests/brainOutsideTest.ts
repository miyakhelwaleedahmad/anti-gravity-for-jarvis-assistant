/**
 * tests/brainOutsideTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 1 of the Rust brain (docs/implementation/JARVIS_RUST_BRAIN.md): the
 * whole program from outside. It starts a copy of JARVIS in an empty folder and
 * plays every situation of hearing and speaking to it (tests/record/scenes.ts),
 * with stand-ins for the microphone, the voice and the model. What it says,
 * and what it tells the voice programs and the window, was recorded in
 * tests/recordings/outside.jsonl. Before this, the voice handling in jarvis.ts
 * had no test of its own.
 *
 *   npx tsx tests/brainOutsideTest.ts --record   only for an intended change
 */

import * as fs from 'fs';
import * as path from 'path';
import { compare, FOLDER, ownWorkspace } from './record/recorder.js';

const work = ownWorkspace();
const { outside } = await import('./record/scenes.js');
let code = 1;
try { code = await compare('JARVIS from outside, as recorded', [outside(work)], console.log); } catch (e) { console.error(`  FAIL: ${(e as Error).message}\n\n=== Results: 0 passed, 1 failed ===`); }
process.chdir(path.dirname(FOLDER));
for (let i = 0; i < 10; i++) {
  try { fs.rmSync(work, { recursive: true, force: true }); break; } catch { await new Promise((r) => setTimeout(r, 300)); } // Windows: still in use
}
process.exit(code);
