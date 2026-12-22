/**
 * One process of the test tree: node member.mjs <dir> <name>.
 * It writes <dir>/<name>.json and stays until <dir>/stop exists, at most LIFE_MS, so nothing it
 * starts can outlive the experiment by much, whatever the result.
 *
 *   A ─┬─ B ── D          (ordinary children)
 *      ├─ C               (detached: true; only when <dir>/with-detached exists)
 *      └─ X ── E          (X exits at once, so E is an orphan)
 */
import { spawn } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';

const LIFE_MS = 120_000;
const [dir, name] = process.argv.slice(2);
const has = (f) => fs.existsSync(path.join(dir, f));
const child = (n, opts = {}) => {
  const c = spawn(process.execPath, [fileURLToPath(import.meta.url), dir, n], { stdio: 'ignore', windowsHide: true, ...opts });
  return new Promise((resolve, reject) => { c.once('spawn', resolve); c.once('error', reject); });
};
const report = (extra = {}) => {
  const tmp = path.join(dir, `${name}.tmp`);
  fs.writeFileSync(tmp, JSON.stringify({ name, pid: process.pid, ppid: process.ppid, ...extra }));
  fs.renameSync(tmp, path.join(dir, `${name}.json`)); // never read half-written
};

// B ignores SIGTERM: a stop that only asks politely leaves it running (Linux).
if (name === 'B') process.on('SIGTERM', () => {});

if (name === 'A') {
  await child('B');
  if (has('with-detached')) await child('C', { detached: true });
  await child('X');
} else if (name === 'B') await child('D');
else if (name === 'X') {
  // On Windows libuv kills a process's ordinary children when it exits, so an orphan must be detached
  // (first run of this spike: E was gone at once). Elsewhere detached would put E in its own session.
  await child('E', { detached: process.platform === 'win32' });
  report(); process.exit(0);
}

if (process.platform === 'win32' && name === 'A' && has('breakaway')) {
  const { createWithBreakaway } = await import('./win32.mjs');
  const q = (s) => `"${s}"`;
  report({ breakaway: createWithBreakaway([process.execPath, fileURLToPath(import.meta.url), dir, 'escapeA'].map(q).join(' ')) });
} else report();

setTimeout(() => process.exit(0), LIFE_MS);
setInterval(() => { if (has('stop')) process.exit(0); }, 200);
