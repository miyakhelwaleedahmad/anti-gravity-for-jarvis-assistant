/**
 * tests/codeRepairPhase3Test.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Tracker G0-10 and G0-11, Phase 3 (owner approval 2026-11-29 for
 * core/codeRepair.ts and core/worktreeExecutor.ts). Code repair, against a
 * fixture repository with a planted bug, real git and real worktrees; only the
 * patch author and the reviewer are scripted.
 *
 *   A  G0-11: the regression test must fail on the old code by reporting a
 *      failed check ("=== Results: N passed, M failed ===", M ≥ 1). A test that
 *      crashes before its checks (a missing import, a syntax error) proves
 *      nothing and is rejected.
 *   B  G0-10: an existing file can be changed with small edits (exact old text
 *      → new text) instead of its whole content. An edit whose text is not
 *      found, or is found more than once, is refused before anything is
 *      written. A large existing file may only be changed with edits: its whole
 *      content is too long for the model's answer and could be cut off.
 *   C  the author's reply is read in both forms; an entry with neither is
 *      refused.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { execFileSync } from 'child_process';
import { fileURLToPath } from 'url';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-code-repair-p3-')));
for (const d of ['memory', 'data', path.join('data', 'logs'), 'logs']) fs.mkdirSync(path.join(root, d), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
const jarvisRepo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const { IssueStore } = await import('../core/issueStore.js');
const codeRepair = await import('../core/codeRepair.js');
const { proposeCodeRepair } = codeRepair;

let passed = 0;
let failed = 0;
function ok(name: string, cond: boolean, detail = ''): void {
  if (cond) { passed++; console.log(`  PASS: ${name}`); }
  else { failed++; console.log(`  FAIL: ${name}${detail ? `\n       ${detail}` : ''}`); }
}

// ── The fixture repository ───────────────────────────────────────────────────
const repo = path.join(root, 'fixture');
fs.mkdirSync(path.join(repo, 'src'), { recursive: true });
fs.mkdirSync(path.join(repo, 'tests'), { recursive: true });
const BUGGY = 'export function add(a: number, b: number): number {\n  return a - b;\n}\n\nexport function twice(n: number): number {\n  return n * 2;\n}\n';
/** A large file: many unrelated lines, one planted bug at the end. */
const BIG = `${Array.from({ length: 900 }, (_, i) => `export const filler${i} = ${i}; // padding line ${i}`).join('\n')}\nexport function sub(a: number, b: number): number {\n  return a + b;\n}\n`;
const REGRESSION_TEST = [
  "import { add } from '../src/add.js';",
  'const good = add(2, 3) === 5;',
  "console.log('=== Results: ' + (good ? 1 : 0) + ' passed, ' + (good ? 0 : 1) + ' failed ===');",
  'process.exit(good ? 0 : 1);',
  '',
].join('\n');
const SUB_TEST = [
  "import { sub } from '../src/big.js';",
  'const good = sub(5, 3) === 2;',
  "console.log('=== Results: ' + (good ? 1 : 0) + ' passed, ' + (good ? 0 : 1) + ' failed ===');",
  'process.exit(good ? 0 : 1);',
  '',
].join('\n');
/** Imports a function only the patch adds: on the old code it crashes before any check runs. */
const CRASHING_TEST = [
  "import { addChecked } from '../src/add.js';",
  'const good = addChecked(2, 3) === 5;',
  "console.log('=== Results: ' + (good ? 1 : 0) + ' passed, ' + (good ? 0 : 1) + ' failed ===');",
  'process.exit(good ? 0 : 1);',
  '',
].join('\n');
fs.writeFileSync(path.join(repo, 'src', 'add.ts'), BUGGY);
fs.writeFileSync(path.join(repo, 'src', 'big.ts'), BIG);
/** Windows line endings, as a checkout on the owner's PC can have them. */
const CRLF = 'export function mul(a: number, b: number): number {\r\n  const r = a + b;\r\n  return r;\r\n}\r\n';
fs.writeFileSync(path.join(repo, 'src', 'crlf.ts'), CRLF);
fs.writeFileSync(path.join(repo, 'package.json'), '{ "name": "fixture", "type": "module" }\n');
fs.writeFileSync(path.join(repo, '.gitignore'), 'node_modules\n');
fs.writeFileSync(path.join(repo, '.gitattributes'), '* -text\n');
fs.symlinkSync(path.join(jarvisRepo, 'node_modules'), path.join(repo, 'node_modules'), process.platform === 'win32' ? 'junction' : 'dir');
const git = (args: string[], cwd = repo) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], { cwd, encoding: 'utf8' }).trim();
git(['init', '-q', '-b', 'main']);
git(['add', '-A']);
git(['commit', '-q', '-m', 'fixture with planted bugs']);
const baseHead = git(['rev-parse', 'HEAD']);

const npx = process.platform === 'win32' ? 'npx.cmd' : 'npx';
const checks = (_changed: string[], testName: string | undefined) => (testName ? [{ file: npx, args: ['tsx', `tests/${testName}.ts`], label: testName }] : []);
let caseN = 0;
function defect(file: string, line: number) {
  const store = new IssueStore(path.join(root, `store-${++caseN}`));
  const issue = store.recordOccurrence({ component: 'tool:calculator', tool: 'calculator', message: `TypeError: wrong result in ${file}`, error: new TypeError('wrong result') }).issue;
  issue.sourceLocation = { status: 'KNOWN', file, line, column: 3, frames: [], commit: baseHead.slice(0, 12) };
  return { store, issue };
}
type Proposal = { files: unknown[]; testName?: string; explanation: string; tokens: number | null };
const run = (file: string, line: number, proposal: () => Proposal) => {
  const { store, issue } = defect(file, line);
  return proposeCodeRepair(issue.issueId, {
    store, repoRoot: repo, worktreeParent: path.join(root, 'repairs'), checks,
    author: (async () => proposal()) as never,
    review: async () => ({ approved: true, notes: 'fixes it; adds a regression test' }),
  });
};
const results = (r: Awaited<ReturnType<typeof proposeCodeRepair>>) => r.attempts.map((a) => `${a.result} ${a.lint.join(' ')}`).join(' | ');
const fixEdit = { old: '  return a - b;', new: '  return a + b;' };

console.log('\n=== Code repair, Phase 3: edits and an honest "fails before" (G0-10, G0-11) ===\n');

// ── A. G0-11 ─────────────────────────────────────────────────────────────────
console.log('--- A. The regression test must fail on the old code by reporting a failed check ---');
{
  const fixed = BUGGY.replace('  return a - b;', '  return a + b;') + '\nexport function addChecked(a: number, b: number): number {\n  return add(a, b);\n}\n';
  const report = await run('src/add.ts', 2, () => ({ files: [{ path: 'src/add.ts', content: fixed }, { path: 'tests/addCheckedTest.ts', content: CRASHING_TEST }], testName: 'addCheckedTest', explanation: 'a test that crashes on the old code', tokens: null }));
  ok('A  a test that crashes before its checks on the old code: rejected, nothing proposed', report.status === 'FAILED' && /did not report a failed check/.test(results(report)), `${report.status}: ${results(report)}`);
  ok('A  …and no repair branch is left', !git(['branch', '--list', `jarvis/repair/${report.repairId}`]));
}

// ── B. G0-10 ─────────────────────────────────────────────────────────────────
console.log('\n--- B. Small edits instead of whole files ---');
{
  const report = await run('src/add.ts', 2, () => ({ files: [{ path: 'src/add.ts', edits: [fixEdit] }, { path: 'tests/addRegressionTest.ts', content: REGRESSION_TEST }], testName: 'addRegressionTest', explanation: 'add subtracted', tokens: null }));
  ok('B1 an edit of an existing file (and a whole new test file): PROPOSED', report.status === 'PROPOSED', `${report.status}: ${report.reason} ${results(report)}`);
  const onBranch = report.branch ? git(['show', `${report.branch}:src/add.ts`]) : '';
  ok('B1 …the branch has the fix and the rest of the file unchanged', onBranch === BUGGY.replace('  return a - b;', '  return a + b;').replace(/\n$/, ''), JSON.stringify(onBranch));
  ok('B1 …and the regression test (a real failed check on the old code, so G0-11 accepts it)', report.status === 'PROPOSED' && !!report.branch && git(['show', `${report.branch}:tests/addRegressionTest.ts`]).includes('add(2, 3)'));
}
{
  const report = await run('src/add.ts', 2, () => ({ files: [{ path: 'src/add.ts', edits: [{ old: '  return a * b;', new: '  return a + b;' }] }, { path: 'tests/addRegressionTest.ts', content: REGRESSION_TEST }], testName: 'addRegressionTest', explanation: 'wrong old text', tokens: null }));
  ok('B2 an edit whose old text is not in the file: rejected before writing', report.status === 'FAILED' && /rejected before writing/.test(results(report)) && /not found/.test(results(report)), `${report.status}: ${results(report)}`);
}
{
  const report = await run('src/add.ts', 2, () => ({ files: [{ path: 'src/add.ts', edits: [{ old: 'number {', new: 'number {' }] }, { path: 'tests/addRegressionTest.ts', content: REGRESSION_TEST }], testName: 'addRegressionTest', explanation: 'ambiguous old text', tokens: null }));
  ok('B3 an edit whose old text is found more than once: rejected before writing', report.status === 'FAILED' && /rejected before writing/.test(results(report)) && /more than once/.test(results(report)), `${report.status}: ${results(report)}`);
}
{
  const report = await run('src/add.ts', 2, () => ({ files: [{ path: 'src/add.ts', edits: [fixEdit] }, { path: 'src/new.ts', edits: [{ old: 'x', new: 'y' }] }, { path: 'tests/addRegressionTest.ts', content: REGRESSION_TEST }], testName: 'addRegressionTest', explanation: 'edits a file that does not exist', tokens: null }));
  ok('B4 edits to a file that does not exist: rejected before writing (nothing written at all)', report.status === 'FAILED' && /rejected before writing/.test(results(report)) && /does not exist/.test(results(report)), `${report.status}: ${results(report)}`);
}
{
  const fixedBig = BIG.replace('  return a + b;', '  return a - b;');
  const whole = await run('src/big.ts', 902, () => ({ files: [{ path: 'src/big.ts', content: fixedBig }, { path: 'tests/subRegressionTest.ts', content: SUB_TEST }], testName: 'subRegressionTest', explanation: 'whole file', tokens: null }));
  ok('B5 the whole content of a large existing file: rejected (use edits)', whole.status === 'FAILED' && /with edits/.test(results(whole)), `${whole.status}: ${results(whole)}`);
  const edited = await run('src/big.ts', 902, () => ({ files: [{ path: 'src/big.ts', edits: [{ old: '  return a + b;', new: '  return a - b;' }] }, { path: 'tests/subRegressionTest.ts', content: SUB_TEST }], testName: 'subRegressionTest', explanation: 'one edit', tokens: null }));
  ok('B5 …the same fix as one edit: PROPOSED', edited.status === 'PROPOSED', `${edited.status}: ${edited.reason} ${results(edited)}`);
  const onBranch = edited.branch ? git(['show', `${edited.branch}:src/big.ts`]) : '';
  ok('B5 …all 900 other lines kept', onBranch === fixedBig.replace(/\n$/, ''), `${onBranch.length} vs ${fixedBig.length - 1} characters`);
}

{
  const MUL_TEST = [
    "import { mul } from '../src/crlf.js';",
    'const good = mul(2, 3) === 6;',
    "console.log('=== Results: ' + (good ? 1 : 0) + ' passed, ' + (good ? 0 : 1) + ' failed ===');",
    'process.exit(good ? 0 : 1);',
    '',
  ].join('\n');
  const report = await run('src/crlf.ts', 2, () => ({ files: [{ path: 'src/crlf.ts', edits: [{ old: '  const r = a + b;\n  return r;', new: '  const r = a * b;\n  return r;' }] }, { path: 'tests/mulRegressionTest.ts', content: MUL_TEST }], testName: 'mulRegressionTest', explanation: 'plus instead of times', tokens: null }));
  ok('B6 a file with Windows line endings, edited with "\\n" text: PROPOSED', report.status === 'PROPOSED', `${report.status}: ${report.reason} ${results(report)}`);
  const onBranch = report.branch ? execFileSync('git', ['show', `${report.branch}:src/crlf.ts`], { cwd: repo, encoding: 'utf8' }) : '';
  ok('B6 …the fix is there and every line still ends in \\r\\n', onBranch === CRLF.replace('a + b', 'a * b'), JSON.stringify(onBranch));
}

// ── C. Reading the author's reply ───────────────────────────────────────────
console.log('\n--- C. The author\'s reply ---');
{
  const parse = (codeRepair as Record<string, unknown>)['parseAuthorReply'] as ((text: string, tokens?: number | null) => { files: Array<{ path: string; content?: string; edits?: { old: string; new: string }[] }>; testName?: string }) | undefined;
  ok('C  parseAuthorReply is exported', typeof parse === 'function');
  if (parse) {
    const p = parse('```json\n{"files":[{"path":"src/add.ts","edits":[{"old":"a - b","new":"a + b"}]},{"path":"tests/xTest.ts","content":"x"}],"testName":"tests/xTest.ts","explanation":"e"}\n```');
    ok('C  edits and whole content are both read', p.files[0]?.edits?.[0]?.new === 'a + b' && p.files[1]?.content === 'x' && p.testName === 'xTest', JSON.stringify(p));
    let threw = '';
    try { parse('{"files":[{"path":"src/add.ts"}],"testName":"x","explanation":"e"}'); } catch (err) { threw = (err as Error).message; }
    ok('C  an entry with neither edits nor content is refused', /neither/.test(threw), threw || 'accepted');
    threw = '';
    try { parse('{"files":[{"path":"src/add.ts","edits":[{"old":"","new":"x"}]}],"testName":"x","explanation":"e"}'); } catch (err) { threw = (err as Error).message; }
    ok('C  an edit with empty old text is refused', /empty/.test(threw), threw || 'accepted');
  }
}

ok('the fixture checkout is unchanged: main at the base commit, the bugs still there', git(['rev-parse', 'main']) === baseHead && fs.readFileSync(path.join(repo, 'src', 'add.ts'), 'utf8') === BUGGY && fs.readFileSync(path.join(repo, 'src', 'crlf.ts'), 'utf8') === CRLF && git(['status', '--porcelain']) === '');

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
