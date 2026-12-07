/**
 * tests/researchCodeQuestionTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Which research questions get a GitHub search (core/agents/behaviors/research.ts,
 * isCodeQuestion). It matched letters anywhere in a word: "tool", "project",
 * "package" and "repo" (in "report") sent everyday questions to GitHub, and a
 * GitHub search that found nothing could answer "I could not find GitHub
 * projects for …".
 *
 * Owner-approved rule (2026-12-07):
 *   1. Whole words only ("report" is not "repo").
 *   2. On their own: GitHub, repo/repository, open source, SDK, npm, PyPI, API,
 *      source code, library, framework.
 *   3. tool, toolkit, package, project, plugin: only with a code word in the
 *      same question (code, programming, software, Python, C#, face
 *      recognition, JARVIS …).
 *   4. The plan follows the rule (the model's plan too); the JARVIS-fit judge
 *      still needs a code question that asks about JARVIS.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-research-code-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;

const { isCodeQuestion, asksJarvisFit, allowedParts, RESEARCH_ROLES } = await import('../core/agents/behaviors/research.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== Which research questions get a GitHub search ===\n');

const everyday = [
  'best tools for taking notes',
  'what is the weather report for Peshawar',
  'best project management apps',
  'cheapest holiday package to Dubai',
  'best tools to learn Urdu',
  'reporting tools for my shop',
  'find the three best free note-taking apps for Windows and recommend one',
  'a school project about volcanoes',
  'best garden tools under 50 dollars',
];
const wrong1 = everyday.filter((q) => isCodeQuestion(q));
ok('1, 3. everyday questions with tool/project/package/report: no GitHub', wrong1.length === 0, JSON.stringify(wrong1));

const code = [
  'compare Python web frameworks',
  'best open source TTS library',
  'good repositories for face recognition',
  'find the best GitHub library for adding a Chrome DevTools Protocol client to JARVIS',
  'best library for PDF files',
  'best framework for building desktop apps',
  'best Python tools for face recognition',
  'a TypeScript package for parsing dates',
  'best C# tools for Windows automation',
  'C++ projects for computer vision',
  'best SDK for speech recognition',
  'an npm package for websockets',
  'useful plugins for JARVIS',
  'best API for weather data',
  'open-source repo for speech to text',
];
const wrong2 = code.filter((q) => !isCodeQuestion(q));
ok('2, 3. code questions still get GitHub', wrong2.length === 0, JSON.stringify(wrong2));

ok('2. "library" counts on its own (owner\'s choice, 2026-12-07)', isCodeQuestion('what are the benefits of a library card'));
ok('1. "report" is not "repo", "projector" is not "project"', !isCodeQuestion('weather report') && !isCodeQuestion('best projector for a classroom'));

// 4. The plan, including the model's own.
const all = [
  { role: RESEARCH_ROLES.github, task: 'a' }, { role: RESEARCH_ROLES.web, task: 'b' }, { role: RESEARCH_ROLES.architecture, task: 'c' },
];
const roles = (q: string) => allowedParts(q, all).map((p) => p.role).join(',');
ok('4. "best tools for taking notes": the model\'s GitHub and fit parts are dropped, web only', roles('best tools for taking notes') === RESEARCH_ROLES.web, roles('best tools for taking notes'));
ok('4. "best Python tools for face recognition": GitHub and web, no fit judge', roles('best Python tools for face recognition') === `${RESEARCH_ROLES.github},${RESEARCH_ROLES.web}`, roles('best Python tools for face recognition'));
ok('4. the fit judge still needs a code question about JARVIS', asksJarvisFit('which tools could I add to JARVIS') && !asksJarvisFit('best tools to add to my garden'));

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
