/**
 * core/compareVersions.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Two versions of JARVIS side by side (phase 8 of the self-aware plan): a
 * fixed set of tests (tests/fixed-set.json) runs on the code before a repair
 * and on the code after it, each in a temporary worktree of its own, never in
 * the checkout. Whatever passed before must pass after.
 *
 * The set is read from the running code, and a repair that changes the list,
 * one of its tests, their reference answers or the test runner is not
 * accepted: it would mark its own work.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { childEnv } from '../system/childEnv.js';
import { runProcess } from '../system/processRunner.js';

const RUN_MS = 20 * 60_000;
const npx = process.platform === 'win32' ? 'npx.cmd' : 'npx';

export interface Comparison {
  /** Nothing is worse, and the fixed set was not touched. */
  ok: boolean;
  tests: number;
  worse: string[];
  better: string[];
  /** Files of the fixed set the new version changes. */
  touched: string[];
  /** How long all of them took, in ms; the first run may be slower on a cold disk, so this never decides. */
  ms: { before: number; after: number };
  /** Why it could not be compared. */
  problem?: string;
}

export function fixedSet(repo: string): string[] {
  const names = (JSON.parse(fs.readFileSync(path.join(repo, 'tests', 'fixed-set.json'), 'utf8')) as { tests: string[] }).tests;
  if (!names.length || !names.every((n) => /^[A-Za-z0-9]+Test$/.test(n))) throw new Error('tests/fixed-set.json is not a list of tests');
  return names;
}

/** "  PASS    routeGoldenTest   1204ms" → the outcome and time of each test. */
export function outcomes(output: string): Map<string, { status: string; ms: number }> {
  const found = new Map<string, { status: string; ms: number }>();
  for (const m of output.matchAll(/^ {2}([A-Z]+) +([A-Za-z0-9]+Test) +(?:(\d+)ms)?/gm)) found.set(m[2]!, { status: m[1]!, ms: Number(m[3] ?? 0) });
  return found;
}

export async function compareVersions(repo: string, before: string, after: string, runTests: typeof runSet = runSet): Promise<Comparison> {
  const result: Comparison = { ok: false, tests: 0, worse: [], better: [], touched: [], ms: { before: 0, after: 0 } };
  const git = (args: string[]) => runProcess('git', ['--no-pager', '-c', 'core.fsmonitor=false', '-C', repo, ...args], { timeoutMs: 5 * 60_000, env: childEnv({ GIT_TERMINAL_PROMPT: '0' }) });
  let names: string[];
  try { names = fixedSet(repo); } catch (err) { return { ...result, problem: (err as Error).message }; }
  result.tests = names.length;
  for (const c of [before, after]) {
    if (!/^[0-9a-f]{7,64}$/.test(c) || (await git(['cat-file', '-e', `${c}^{commit}`])).exitCode !== 0) return { ...result, problem: `there is no commit ${c.slice(0, 40)}` };
  }
  const touched = await git(['diff', '--name-only', before, after, '--', 'tests/fixed-set.json', 'tests/runAll.ts', 'tests/fixtures', ...names.map((n) => `tests/${n}.ts`)]);
  if (touched.exitCode !== 0) return { ...result, problem: 'git could not compare the two' };
  result.touched = touched.stdout.split('\n').filter(Boolean);
  if (result.touched.length) return result;

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-compare-'));
  try {
    const seen: Map<string, { status: string; ms: number }>[] = [];
    // One after the other: on a slow PC two at once would slow each other and time out.
    for (const [name, commit] of [['before', before], ['after', after]] as const) {
      const tree = path.join(dir, name);
      const made = await git(['worktree', 'add', '--detach', tree, commit]);
      if (made.exitCode !== 0) return { ...result, problem: `the version ${name} could not be laid out` };
      if (!fs.existsSync(path.join(tree, 'node_modules'))) fs.symlinkSync(path.join(repo, 'node_modules'), path.join(tree, 'node_modules'), process.platform === 'win32' ? 'junction' : 'dir');
      // An older version may not have a test yet.
      const there = names.filter((n) => fs.existsSync(path.join(tree, 'tests', `${n}.ts`)));
      const o = outcomes(there.length ? await runTests(tree, there, path.join(dir, `data-${name}`)) : '');
      if (name === 'before' && ![...o.values()].some((t) => t.status === 'PASS')) return { ...result, problem: 'no test passes on the version before, so nothing can be compared' };
      seen.push(o);
      result.ms[name] = [...o.values()].reduce((sum, t) => sum + t.ms, 0);
    }
    for (const n of names) {
      const [was, is] = [seen[0]!.get(n)?.status === 'PASS', seen[1]!.get(n)?.status === 'PASS'];
      if (was && !is) result.worse.push(n);
      if (!was && is) result.better.push(n);
    }
    result.ok = result.worse.length === 0;
    return result;
  } catch (err) {
    return { ...result, ok: false, problem: (err as Error).message.slice(0, 200) };
  } finally {
    for (const name of ['before', 'after']) {
      const tree = path.join(dir, name);
      // The link first: it must never be followed into the real packages.
      try { fs.unlinkSync(path.join(tree, 'node_modules')); } catch { /* not linked */ }
      if (fs.existsSync(tree)) await git(['worktree', 'remove', '--force', tree]);
    }
    try { fs.rmSync(dir, { recursive: true, force: true }); } catch { /* best effort */ }
  }
}

async function runSet(tree: string, names: string[], data: string): Promise<string> {
  fs.mkdirSync(data, { recursive: true });
  const r = await runProcess(npx, ['tsx', 'tests/runAll.ts', '--ci', `--only=${names.join(',')}`], {
    cwd: tree, timeoutMs: RUN_MS, env: childEnv({ JARVIS_DATA_ROOT: data, JARVIS_WORKSPACE_ROOT: tree, CI: '1' }),
  });
  return `${r.stdout}\n${r.stderr}`;
}

export function sayComparison(c: Comparison): string {
  if (c.problem) return `I could not compare it with the version before: ${c.problem}. Compare it before you merge.`;
  if (c.touched.length) return `Do not merge it: it changes the fixed test set (${c.touched.join(', ')}).`;
  if (c.worse.length) return `Do not merge it: ${c.worse.length} of ${c.tests} fixed tests passed before and fail with it (${c.worse.join(', ')}).`;
  return `Compared with the version before: none of the ${c.tests} fixed tests is worse${c.better.length ? `, and ${c.better.length} better` : ''}.`;
}
