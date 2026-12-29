/** What a repair of JARVIS's own code may change, and how its patch is judged (core/worktreeExecutor.ts, core/codeRepair.ts, core/compareVersions.ts). Only rules: nothing is written, no git, no model. tests/record/recorder.ts. */

import type { Case, Recording } from './recorder.js';

const PATHS = [
  'core/replyText.ts', './core/replyText.ts', 'core\\replyText.ts', 'tools/webTools.ts', 'tests/newTest.ts', 'voice/helpers.py', 'docs/a b.md', 'ünï/çode.ts', 'core/x..ts', 'a/.hidden/x.ts',
  '', '/etc/x', 'C:/x.ts', 'c:x.ts', '../x.ts', 'core/../jarvis.ts', 'core//x.ts', 'core/', 'core/x.ts.', 'core/x.ts ', 'core /x.ts', 'core/x.ts::$DATA', 'core/x.ts:s', 'JARVIS~1.TS', 'core/a~b.ts', 'core/a~12', '.', './', '..',
  '.env', '.env.local', 'config/.env', 'config/.environment', 'x.env', '.ENV', 'security/riskEngine.ts', 'Security/x.ts', './security/x.ts', 'core/security/x.ts', 'package.json', 'sub/package.json', 'package-lock.json', 'mypackage.json', 'pnpm-lock.yaml', 'yarn.lock', 'requirements.txt', 'voice/requirements-dev.txt',
  'data/goals.json', 'mydata/x', 'core/data/x.ts', '.git/config', 'a/.git', '.gitignore', 'node_modules/x', 'a/node_modules/b.js', '.github/workflows/ci.yml', 'docs/.github/x',
  'jarvis.ts', 'JARVIS.ts', './jarvis.ts', 'core/orchestrator.ts', 'core\\Orchestrator.ts', 'core/orchestrator.tsx', 'core/agents/x/y.ts', 'core/agents', 'core/agentRouting.ts', 'voice/stt.py', 'memory/vault.ts', 'control/pcControlKernel.ts', 'tests/openAppSmokeTest.ts', 'ai_workflows/_config/RUNTIME_PROTECTED_FILES.md', 'core/codeRepair.ts', 'skills/automation/skill.ts',
];

const T = 'one\ntwo\nthree\ntwo and a half\n';
const EDITS: Array<{ text: string; edits: Array<{ old?: unknown; new?: unknown }> }> = [
  { text: T, edits: [{ old: 'one', new: '1' }] }, { text: T, edits: [{ old: 'one\ntwo\n', new: '' }] }, { text: T, edits: [{ old: 'two', new: '2' }] }, { text: T, edits: [{ old: 'four', new: '4' }] }, { text: T, edits: [{ old: '', new: '4' }] },
  { text: T, edits: [{ old: 'one', new: 'zero' }, { old: 'zero', new: 'null' }] }, { text: T, edits: [{ old: 'one', new: 'x' }, { old: 'one', new: 'y' }] }, { text: T, edits: [] }, { text: T, edits: [{ old: 1, new: 'x' }] }, { text: T, edits: [{ old: 'one' }] },
  { text: 'a\r\nb\r\nc\r\n', edits: [{ old: 'a\nb', new: 'x\ny\r\nz' }] }, { text: 'a\r\nb\r\n', edits: [{ old: 'a\r\nb', new: 'x\ny' }] }, { text: 'a\nb\n', edits: [{ old: 'a\r\nb', new: 'x' }] }, { text: 'aaa', edits: [{ old: 'aa', new: 'b' }] }, { text: 'cost $1', edits: [{ old: '$1', new: '$& $$' }] },
];

const diff = (file: string, ...lines: string[]) => [`diff --git a/${file} b/${file}`, 'index 1..2 100644', `--- a/${file}`, `+++ b/${file}`, '@@ -1 +1 @@', ...lines].join('\n');
const M = (path: string, status = 'M') => ({ status, path });
const LINTS: Array<{ files: Array<{ status: string; path: string }>; diff: string }> = [
  { files: [], diff: '' }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-a', '+b') }, { files: [M('tests/aTest.ts', 'D')], diff: '' }, { files: [M('core/a.ts', 'D')], diff: '' }, { files: [M('voice/test_x.py', 'D'), M('src/a.spec.js', 'D'), M('src/a.test.ts', 'D'), M('src/testing.ts', 'D')], diff: '' },
  { files: [M('.env'), M('jarvis.ts')], diff: '' }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', "-ok('a', a === 1);") }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', "-ok('a', a === 1);", "+ok('a', a === 2);") }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', "-ok('a');", "-expect(b);", '-check(c)', "+  ok('a');") },
  { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '-assertEqual (a, b)', '-  assert a == b', '+book(a)') }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '+it.skip("x", f)') }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '-  process.exit(0);', '+process.exit(0);') }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '+process.exit( 0 );') },
  { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '+xit("a")', '+it.only') }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '+it.only("a")') }, { files: [M('voice/test_a.py')], diff: diff('voice/test_a.py', '+@pytest.mark.skipif(True)') }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-ok(1)', '+describe.skip()') }, { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', '+// SKIP this') },
  { files: [M('core/a.ts')], diff: diff('core/a.ts', '-const TIMEOUT_MS = 1_000;', '+const TIMEOUT_MS = 60_000;') }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-const TIMEOUT_MS = 1000;', '+const TIMEOUT_MS = 900;') }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-await sleep(100)', '+await sleep(200)') }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-sleep(100)', '+sleep(200)') },
  { files: [M('core/a.ts')], diff: diff('core/a.ts', '-  deadline(1, 500)', '+deadline(2, 400)') }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-  deadline(1, 500)', '+deadline(2, 501)', '+deadline(3, 502)') }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-wait()', '+wait()') }, { files: [M('core/a.ts'), M('core/b.ts')], diff: `${diff('core/a.ts', '-timeout: 5')}\n${diff('core/b.ts', '+timeout: 9')}` },
  { files: [M('tests/aTest.ts')], diff: diff('tests/aTest.ts', "--- ok('a comment')", "-ok('b')") }, { files: [M('core/a.ts')], diff: diff('core/a.ts', '-waitMs = 5', '-waitMs = 5', '+waitMs = 6') },
];

const REPLIES = [
  '{"files":[{"path":"core/a.ts","edits":[{"old":"a","new":"b"}]},{"path":"tests/bTest.ts","content":"x"}],"testName":"tests/bTest.ts","explanation":"it"}', '```json\n{"files":[{"path":"a","content":""}]}\n```', '```\n{"files":[{"path":"a","content":"x"}],"testName":""}```', '{"files":[]}', '{"files":"a"}', '{}', '{"files":[{"path":"a"}]}', '{"files":[{"path":"a","edits":[{"old":"","new":"b"}]}]}', '{"files":[{"path":"a","edits":[{"new":"b"}]}]}', '{"files":[{"path":"a","edits":[{"old":"b"}]}]}', '{"files":[{"path":"a","edits":[],"content":"x"}]}', '{"files":[null]}', '{"files":[{"content":"x"}],"testName":7,"explanation":null}', '{"files":[{"path":"a","content":5}]}', 'I cannot do that.', '', '{"files":[{"path":"a","content":"x"}]',
];
const OUTPUTS = ['', '=== Results: 3 passed, 0 failed ===', '=== Results: 3 passed, 1 failed ===', '=== Results: 3 passed, 1 failed ===\n=== Results: 4 passed, 0 failed ===', 'x === Results: 0 passed, 12 failed === y', '=== Results: 3 passed 1 failed ===', 'SyntaxError: no'];
const RUNS = ['  PASS    routeGoldenTest   1204ms\n  FAIL    factRulesTest   5ms\n  SKIP    aTest\n PASS bTest 1ms\n  PASS    noname 5ms\n  TIMEOUT c2Test 12ms more\r\n', '', '  PASS aTest 1ms\n  FAIL aTest 2ms'];
const COMPARED = [
  { problem: 'there is no commit abc' }, { touched: ['tests/fixed-set.json', 'tests/aTest.ts'] }, { worse: ['aTest'] }, { better: ['aTest', 'bTest'] }, {}, { ok: false, worse: ['aTest', 'bTest'], better: ['cTest'], problem: 'x' },
];
const KNOWN = { status: 'KNOWN', file: 'core/replyText.ts', line: 5, frames: [], commit: 'abc' };
const ISSUES: Array<Record<string, unknown> | null> = [
  null, {}, { status: 'RESOLVED' }, { status: 'DUPLICATE' }, { status: 'BLOCKED' }, { status: 'VERIFYING' }, { category: 'external' }, { category: 'permission' }, { sourceLocation: { status: 'UNKNOWN', reason: 'the text has no way', frames: [], commit: '' } }, { sourceLocation: { status: 'EXTERNAL', frames: [], commit: '' } }, { sourceLocation: { ...KNOWN, line: undefined } },
  ...['security/x.ts', 'tests/aTest.ts', 'node_modules/a.js', 'jarvis.ts', 'data/x.ts', 'voice/stt.py', 'voice/helpers.py'].map((file) => ({ sourceLocation: { ...KNOWN, file } })),
];

export const repair = (): Recording => ({
  name: 'repair',
  about: 'what a repair of JARVIS\'s own code may change, and how its patch is judged',
  async cases(): Promise<Case[]> {
    const { pathProblem, applyEdits, lintPatch } = await import('../../core/worktreeExecutor.js');
    const { parseAuthorReply, reportsFailedCheck, codeRepairProblem } = await import('../../core/codeRepair.js');
    const { outcomes, sayComparison } = await import('../../core/compareVersions.js');
    const or = <A>(f: () => A): A | { no: string } => {
      // The words of a broken JSON are those of the engine that read it.
      try { return f(); } catch (err) { return { no: err instanceof SyntaxError ? 'not JSON' : (err as Error).message }; }
    };
    const issue = { status: 'OPEN', category: 'code_defect', sourceLocation: KNOWN };
    return [
      ...PATHS.map((path) => ({ in: { path }, out: pathProblem(path) ?? null })),
      ...EDITS.map((one) => ({ in: one, out: or(() => applyEdits('core/a.ts', one.text, one.edits as never)) })),
      ...LINTS.map((one) => ({ in: one, out: lintPatch(one.files, one.diff) })),
      ...REPLIES.map((reply) => ({ in: { reply }, out: or(() => { const { tokens: _tokens, ...patch } = parseAuthorReply(reply); return patch; }) })),
      ...OUTPUTS.map((output) => ({ in: { output }, out: reportsFailedCheck(output) })),
      ...RUNS.map((run) => ({ in: { run }, out: Object.fromEntries(outcomes(run)) })),
      ...COMPARED.map((compared) => ({ in: { compared }, out: sayComparison({ ok: true, tests: 15, worse: [], better: [], touched: [], ms: { before: 0, after: 0 }, ...compared }) })),
      ...ISSUES.map((one) => ({ in: { issue: one }, out: codeRepairProblem((one && { ...issue, ...one }) as never) ?? null })),
    ] as Case[];
  },
});
