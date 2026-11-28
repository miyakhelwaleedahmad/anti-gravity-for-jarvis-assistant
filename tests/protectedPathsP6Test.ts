/**
 * tests/protectedPathsP6Test.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Tracker MM-1A-P6 and G0-09 (owner decision 2026-11-28: the protected-files
 * list covers the model gateway files, and code repair refuses every file on
 * that list).
 *
 *   A  ai_workflows/_config/RUNTIME_PROTECTED_FILES.md lists the model
 *      gateway files: bridge/modelCategories.ts, bridge/providerGuard.ts,
 *      bridge/usageLedger.ts, bridge/llmStatus.ts
 *   B  pathProblem() (core/worktreeExecutor.ts) refuses every path on that
 *      list, every file under core/agents/ (a new one too), and the list
 *      itself
 *   C  the same paths written another way are refused too: "./" in front,
 *      other letter case (one file on Windows); also the older rules
 *      (security/, .env, package.json), which "./" used to get past; and
 *      the other Windows names of one file (trailing dot or space, ":stream",
 *      a "~1" short name)
 *   D  ordinary files are still allowed
 *   E  lintPatch() reports a patch that changes a protected file
 *   F  a code defect in a protected file is refused before any worktree is
 *      made (codeRepairProblem); one in an ordinary file still qualifies
 *   G  the list and PROTECTED_RUNTIME_PATHS name the same paths
 *
 * Reads the list and calls these functions; no git, no model.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-protected-p6-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const { pathProblem, lintPatch, PROTECTED_RUNTIME_PATHS } = await import('../core/worktreeExecutor.js');
const { codeRepairProblem } = await import('../core/codeRepair.js');
const { IssueStore } = await import('../core/issueStore.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const LIST = 'ai_workflows/_config/RUNTIME_PROTECTED_FILES.md';
const text = fs.readFileSync(path.join(repo, LIST), 'utf8');
/** The first word of every line inside the list's code blocks: the protected paths. */
const listed: string[] = [];
let inBlock = false;
for (const line of text.split(/\r?\n/)) {
  if (line.startsWith('```')) { inBlock = !inBlock; continue; }
  const word = line.trim().split(/\s+/)[0];
  if (inBlock && word) listed.push(word);
}
const refused = (p: string) => { const r = pathProblem(p); return !!r && /no repair may change/.test(r); };

console.log('\n=== Protected files: listed, and refused by code repair (MM-1A-P6, G0-09) ===\n');

console.log('--- A. The list names the model gateway files ---');
for (const f of ['bridge/modelCategories.ts', 'bridge/providerGuard.ts', 'bridge/usageLedger.ts', 'bridge/llmStatus.ts']) {
  ok(`A  ${f} is on the list`, listed.includes(f));
  ok(`A  …and exists`, fs.existsSync(path.join(repo, f)));
}

console.log('\n--- B. Code repair refuses every listed path ---');
ok('B  the list was read (more than 40 paths)', listed.length > 40, `${listed.length} paths`);
const missed: string[] = [];
for (const p of listed) {
  if (p.endsWith('/*')) {
    const dir = p.slice(0, -2);
    const files = fs.readdirSync(path.join(repo, dir), { recursive: true }).map((f) => `${dir}/${String(f).replace(/\\/g, '/')}`);
    for (const f of [...files, `${dir}/newHelper.ts`]) if (!refused(f)) missed.push(f);
  } else if (!refused(p)) missed.push(p);
}
ok('B  every listed path (and every file under core/agents/, a new one too) is refused', missed.length === 0, missed.length ? `allowed: ${missed.join(', ')}` : '');
ok('B  the list itself is refused', refused(LIST), pathProblem(LIST) ?? 'allowed');

console.log('\n--- C. Written another way, still refused ---');
// The same file spelled differently: refused by the rule for that file, not by some other refusal.
for (const p of ['./bridge/modelRouter.ts', 'Bridge/ModelRouter.ts', 'CORE/AGENTS/agentManager.ts', 'core/./codeRepair.ts', 'JARVIS.TS', 'bridge\\modelRouter.ts', './security/riskEngine.ts', 'Security/riskEngine.ts', '.ENV', './package.json']) {
  ok(`C  ${p}: refused as a file no repair may change`, refused(p), pathProblem(p) ?? 'allowed');
}
// Other Windows names of one file: refused as not a plain path, before any rule is tried.
for (const p of ['bridge/modelRouter.ts.', 'bridge/modelRouter.ts ', 'bridge/modelRouter.ts::$DATA', 'core/codeRepair.ts:x', 'bridge/MODELR~1.TS', 'SECURI~1/riskEngine.ts']) {
  ok(`C  ${JSON.stringify(p)}: refused as not a plain path`, /not a plain repository path/.test(pathProblem(p) ?? ''), pathProblem(p) ?? 'allowed');
}

console.log('\n--- D. Ordinary files are still allowed ---');
for (const p of ['core/goalExecutor.ts', 'tools/fsTools.ts', 'tests/addRegressionTest.ts', 'bridge/openaiProvider.ts', 'core/agentsNotes.ts', 'docs/notes.md', 'docs/v1.2/notes.md', 'core/.hidden/x.ts', 'tests/a.b.cTest.ts']) {
  ok(`D  ${p}`, pathProblem(p) === undefined, pathProblem(p) ?? '');
}

console.log('\n--- E. A patch that changes a protected file is reported ---');
const findings = lintPatch([{ status: 'M', path: 'bridge/providerGuard.ts' }], 'diff --git a/bridge/providerGuard.ts b/bridge/providerGuard.ts\n+// changed\n');
ok('E  lintPatch reports it', findings.some((f) => /bridge\/providerGuard\.ts/.test(f) && /no repair may change/.test(f)), JSON.stringify(findings));

console.log('\n--- F. A defect in a protected file is refused before any work ---');
{
  const store = new IssueStore(path.join(workspace, 'issues'));
  const at = (file: string) => {
    const issue = store.recordOccurrence({ component: `tool:${file}`, message: `TypeError: boom in ${file}` }).issue;
    issue.sourceLocation = { status: 'KNOWN', file, line: 10, frames: [], commit: 'x' };
    return codeRepairProblem(issue);
  };
  ok('F  bridge/modelRouter.ts: refused', /does not change/.test(at('bridge/modelRouter.ts') ?? ''), at('bridge/modelRouter.ts') ?? 'qualifies');
  ok('F  core/worktreeExecutor.ts (the code that enforces these rules): refused', /does not change/.test(at('core/worktreeExecutor.ts') ?? ''), at('core/worktreeExecutor.ts') ?? 'qualifies');
  ok('F  core/agents/behaviors/toolLoop.ts: refused', /does not change/.test(at('core/agents/behaviors/toolLoop.ts') ?? ''), at('core/agents/behaviors/toolLoop.ts') ?? 'qualifies');
  ok('F  core/goalExecutor.ts: still qualifies', at('core/goalExecutor.ts') === undefined, at('core/goalExecutor.ts') ?? '');
}

console.log('\n--- G. The list and the code agree ---');
const fromList = new Set(listed.map((p) => (p.endsWith('/*') ? p.slice(0, -1) : p)).concat(LIST));
const fromCode = new Set(PROTECTED_RUNTIME_PATHS);
const onlyList = [...fromList].filter((p) => !fromCode.has(p));
const onlyCode = [...fromCode].filter((p) => !fromList.has(p) && !p.startsWith('security/'));
ok('G  every path on the list is in PROTECTED_RUNTIME_PATHS (security/ is covered by its own rule)', onlyList.every((p) => p.startsWith('security/')), onlyList.join(', '));
ok('G  every path in PROTECTED_RUNTIME_PATHS is on the list', onlyCode.length === 0, onlyCode.join(', '));

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
