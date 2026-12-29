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
import { patterns, watchBuiltRules } from './record/patterns.js';
import { compare, FOLDER, ownWorkspace, type Recording } from './record/recorder.js';

const builtRules = watchBuiltRules();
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
const { settings } = await import('./record/settings.js');
const { words } = await import('./record/words.js');
const { moments } = await import('./record/moments.js');
const guard = await import('./record/guard.js');
const asks = await import('./record/approvals.js');
const { plans, replies, tools } = await import('./record/plans.js');
const { models } = await import('./record/models.js');
const { facts, memory, notes } = await import('./record/memory.js');
const { vault } = await import('./record/vault.js');
const { thinking } = await import('./record/thinking.js');
const { looking } = await import('./record/looking.js');
const { searching } = await import('./record/searching.js');
const { steering } = await import('./record/steering.js');
const { eyes } = await import('./record/eyes.js');
const { rest } = await import('./record/rest.js');
const { delegated } = await import('./record/delegated.js');
const { agents, goals } = await import('./record/work.js');
const { pursued } = await import('./record/pursued.js');
const { health } = await import('./record/health.js');
const { related } = await import('./record/related.js');
const { voice } = await import('./record/voice.js');
const { repair } = await import('./record/repair.js');
const { now } = await import('./record/now.js');
const { door } = await import('./record/door.js');
const { doing, git, notesOfAgents } = await import('./record/doing.js');
const { registry } = await import('./record/registry.js');
const { requests } = await import('./record/requests.js');
const recordings: Recording[] = [
  patterns(builtRules), settings(),
  words(work), moments(work),
  guard.commands(work), guard.addresses(work), guard.labels(), guard.paths(work), guard.risk(work),
  asks.questions(), asks.answers(), asks.covered(), asks.secrets(), asks.remote(),
  models(work), tools(work), registry(work), plans(work), replies(work),
  // Before the requests: those put a script in the place of every tool.
  doing(work), git(work), notesOfAgents(work), thinking(work), looking(work), searching(work), steering(work), eyes(work), rest(work), delegated(work), pursued(work), health(work), related(), now(work), door(), voice(), repair(),
  requests(work),
  facts(), memory(work), notes(work), vault(work), agents(work), goals(),
];

const code = await compare('What the brain decides, as recorded', recordings, say);
process.chdir(path.dirname(FOLDER));
try { fs.rmSync(work, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
process.exit(code);
