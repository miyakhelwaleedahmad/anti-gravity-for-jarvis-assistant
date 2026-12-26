/**
 * scripts/compareWithBefore.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Whether a change made anything worse (core/compareVersions.ts):
 *
 *   npx tsx scripts/compareWithBefore.ts <commit before> [<commit after>]
 *
 * Without the second one, the checked-out commit is compared; changes that
 * are not committed are not looked at. Exit code 1: something is worse.
 */

import * as path from 'path';
import { fileURLToPath } from 'url';
import { compareVersions, sayComparison } from '../core/compareVersions.js';
import { runProcess } from '../system/processRunner.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const commit = async (name: string) => (await runProcess('git', ['-C', repo, 'rev-parse', '--verify', '--end-of-options', `${name}^{commit}`], { timeoutMs: 20_000 })).stdout.trim();
const [before, after = 'HEAD'] = process.argv.slice(2).filter((a) => a !== '--');
if (!before) {
  console.error('Usage: npx tsx scripts/compareWithBefore.ts <commit before> [<commit after>]');
  process.exit(2);
}
const c = await compareVersions(repo, await commit(before), await commit(after));
console.log(sayComparison(c));
if (!c.problem && !c.touched.length) console.log(`Time for all: ${Math.round(c.ms.before / 1000)} s before, ${Math.round(c.ms.after / 1000)} s after.`);
process.exit(c.ok ? 0 : 1);
