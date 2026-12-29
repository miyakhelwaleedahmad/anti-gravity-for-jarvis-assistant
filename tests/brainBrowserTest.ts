/**
 * tests/brainBrowserTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 6 of the Rust brain (docs/implementation/JARVIS_RUST_BRAIN.md): what
 * today's browser tools do in a real Chrome with fixed pages
 * (tests/recordings/browsing.jsonl). The tools in Rust do the same steps in
 * interface/hands/tests/browsing.rs.
 *
 *   npx tsx tests/brainBrowserTest.ts --record   only for an intended change
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { compare, FOLDER, ownWorkspace } from './record/recorder.js';

const say = console.log;
const work = ownWorkspace();
process.chdir(work);
const { registerAllTools } = await import('../core/tools/index.js');
registerAllTools();
const { SkillLoader } = await import('../core/skillLoader.js');
await new SkillLoader(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills')).loadSkills();

// ── The scripts in a page ────────────────────────────────────────────────────
// Rust has its own files of them (interface/hands/src/browser/page/): the same words.
const here = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const plain = (text: string): string => text.replace(/\r\n/g, '\n').trim();
const file = (name: string): string => plain(fs.readFileSync(path.join(here, 'interface/hands/src/browser/page', `${name}.js`), 'utf8'));
const scripts = Object.entries(await import('../perception/cdpScripts.js')).filter(([, text]) => typeof text === 'string');
const other = scripts.map(([name]) => name).filter((name) => {
  const rust = file(name.toLowerCase().replace(/_(script|fn)$/, '')).replace('// HELPERS', () => file('helpers'));
  const lines = (text: string): string => plain(text).split('\n').map((line) => line.trim()).filter(Boolean).join('\n');
  return lines(rust) !== lines(String((scripts.find(([known]) => known === name) ?? [])[1]));
});
say(other.length || scripts.length < 19 ? `  ❌ page scripts that are not the same in Rust: ${other.join(', ')} (${scripts.length} seen)` : `  ✅ the ${scripts.length} page scripts are the same in Rust`);

const { browsing } = await import('./record/browsing.js');
const { watching } = await import('./record/watching.js');
const code = await compare('The browser tools in a real Chrome, as recorded', [browsing(work), watching()], say);
process.chdir(path.dirname(FOLDER));
try { fs.rmSync(work, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
process.exit(other.length || scripts.length < 19 ? 1 : code);
