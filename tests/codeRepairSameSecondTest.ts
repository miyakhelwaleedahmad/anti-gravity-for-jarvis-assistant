/**
 * tests/codeRepairSameSecondTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * GitHub build-and-test (Coverage step), PR #16, 2026-11-30:
 * codeRepairPhase3Test failed with "fatal: a branch named
 * 'jarvis/repair/ce77da41291f-20261130072354' already exists". The repair id
 * was the issue id plus the time to the second, so two proposals for the same
 * issue in the same second got the same branch, and git refused the second.
 * Run record: ai_workflows/runs/2026-11-30_repair-id-same-second/.
 *
 *   1. two proposals for the same issue at the same clock time: both are
 *      proposed, on two different branches
 *   2. the id still has the issue id and the time, and fits the worktree rule
 *
 * Same fixture as tests/codeRepairTest.ts (real git, real worktrees); the
 * patch author and the reviewer are scripted.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { execFileSync } from 'child_process';
import { fileURLToPath } from 'url';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-code-repair-same-second-')));
for (const d of ['memory', 'data', path.join('data', 'logs'), 'logs']) fs.mkdirSync(path.join(root, d), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
const here = path.dirname(fileURLToPath(import.meta.url));
const jarvisRepo = path.resolve(here, '..');

const { IssueStore } = await import('../core/issueStore.js');
const { proposeCodeRepair } = await import('../core/codeRepair.js');

let passed = 0;
let failed = 0;
function ok(name: string, cond: boolean, detail = ''): void {
  if (cond) { passed++; console.log(`  ✅ ${name}`); }
  else { failed++; console.log(`  ❌ ${name}${detail ? `\n       ${detail}` : ''}`); }
}

// ── The fixture repository ───────────────────────────────────────────────────
const repo = path.join(root, 'fixture');
fs.mkdirSync(path.join(repo, 'src'), { recursive: true });
fs.mkdirSync(path.join(repo, 'tests'), { recursive: true });
const BUGGY = 'export function add(a: number, b: number): number {\n  return a - b;\n}\n';
const FIXED = 'export function add(a: number, b: number): number {\n  return a + b;\n}\n';
const EXISTING_TEST = [
  "import { add } from '../src/add.js';",
  'let failed = 0;',
  "function ok(name: string, cond: boolean) { if (!cond) { failed++; console.log('FAIL ' + name); } }",
  "ok('adding zero', add(2, 0) === 2);",
  'const TIMEOUT_MS = 1000;',
  "console.log('=== Results: ' + (failed ? 0 : 1) + ' passed, ' + failed + ' failed ===');",
  'process.exit(failed ? 1 : 0);',
  '',
].join('\n');
const REGRESSION_TEST = [
  "import { add } from '../src/add.js';",
  'const good = add(2, 3) === 5;',
  "console.log('=== Results: ' + (good ? 1 : 0) + ' passed, ' + (good ? 0 : 1) + ' failed ===');",
  'process.exit(good ? 0 : 1);',
  '',
].join('\n');
fs.writeFileSync(path.join(repo, 'src', 'add.ts'), BUGGY);
fs.writeFileSync(path.join(repo, 'tests', 'existingTest.ts'), EXISTING_TEST);
fs.writeFileSync(path.join(repo, 'package.json'), '{ "name": "fixture", "type": "module" }\n');
fs.writeFileSync(path.join(repo, '.gitignore'), 'node_modules\n');
// The fixture uses JARVIS's installed tsx.
fs.symlinkSync(path.join(jarvisRepo, 'node_modules'), path.join(repo, 'node_modules'), process.platform === 'win32' ? 'junction' : 'dir');
const git = (args: string[], cwd = repo) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], { cwd, encoding: 'utf8' }).trim();
git(['init', '-q', '-b', 'main']);
git(['add', '-A']);
git(['commit', '-q', '-m', 'fixture with a planted bug']);
const baseHead = git(['rev-parse', 'HEAD']);
const snapshot = () => `${git(['rev-parse', '--abbrev-ref', 'HEAD'])} ${git(['rev-parse', 'HEAD'])}\n${git(['status', '--porcelain=v1', '-uall'])}\n${fs.readFileSync(path.join(repo, 'src', 'add.ts'), 'utf8')}`;
const before = snapshot();

const npx = process.platform === 'win32' ? 'npx.cmd' : 'npx';
const checks = (_changed: string[], testName: string | undefined) => [
  { file: npx, args: ['tsx', 'tests/existingTest.ts'], label: 'existing test' },
  ...(testName ? [{ file: npx, args: ['tsx', `tests/${testName}.ts`], label: testName }] : []),
];

let caseN = 0;
function defect() {
  const store = new IssueStore(path.join(root, `store-${++caseN}`));
  const err = new TypeError('add returned the wrong sum');
  const issue = store.recordOccurrence({ component: 'tool:calculator', tool: 'calculator', message: 'TypeError: add returned the wrong sum', error: err }).issue;
  // The planted bug's location in the fixture (not this test file).
  issue.sourceLocation = { status: 'KNOWN', file: 'src/add.ts', line: 2, column: 3, symbol: 'add', frames: [], commit: baseHead.slice(0, 12) };
  return { store, issue };
}
const approve = async () => ({ approved: true, notes: 'fixes the sign; adds a regression test' });
const run = (store: InstanceType<typeof IssueStore>, issueId: string, author: Parameters<typeof proposeCodeRepair>[1] extends infer D ? D extends { author?: infer A } ? A : never : never, extra: Record<string, unknown> = {}) =>
  proposeCodeRepair(issueId, { store, repoRoot: repo, worktreeParent: path.join(root, 'repairs'), author: author as never, review: approve, checks, ...extra });

// ── Two proposals in the same second ─────────────────────────────────────────
const FIXED_TIME = Date.UTC(2026, 10, 30, 7, 23, 54, 100);
const author = async () => ({ files: [{ path: 'src/add.ts', content: FIXED }, { path: 'tests/addRegressionTest.ts', content: REGRESSION_TEST }], testName: 'addRegressionTest', explanation: 'add subtracted instead of adding', tokens: null });

console.log('\n--- 1. Two proposals for one issue at the same clock time ---');
const first = defect();
const second = defect();
ok('the two cases share one issue id (as in codeRepairPhase3Test)', first.issue.issueId === second.issue.issueId, `${first.issue.issueId} / ${second.issue.issueId}`);
const a = await run(first.store, first.issue.issueId, author as never, { now: () => FIXED_TIME });
let b: Awaited<ReturnType<typeof proposeCodeRepair>> | undefined;
let err = '';
try { b = await run(second.store, second.issue.issueId, author as never, { now: () => FIXED_TIME }); } catch (e) { err = (e as Error).message; }
ok('1. the first is proposed', a.status === 'PROPOSED', `${a.status}: ${a.reason}`);
ok('1. the second is proposed too (no "branch already exists")', b?.status === 'PROPOSED', err || `${b?.status}: ${b?.reason}`);
ok('1. on two different branches', !!b && a.branch !== b.branch && a.repairId !== b.repairId, `${a.branch} / ${b?.branch}`);

console.log('\n--- 2. The id ---');
const issuePart = first.issue.issueId.replace(/^iss-/, '');
ok('2. it starts with the issue id and the time to the second', a.repairId.startsWith(`${issuePart}-20261130072354`), a.repairId);
ok('2. it fits the worktree id rule', /^[a-z0-9][a-z0-9-]{2,60}$/.test(a.repairId) && /^[a-z0-9][a-z0-9-]{2,60}$/.test(b?.repairId ?? ''), `${a.repairId} / ${b?.repairId}`);

fs.rmSync(root, { recursive: true, force: true });
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
