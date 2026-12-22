/**
 * The gated launcher of the design: it starts nothing until it reads one line ("go") on stdin.
 * End of input before that line: it exits, having started nothing.
 *
 * After "go": on Windows it does not react to end of input, on purpose, so that a cleanup seen in
 * T5 can only be the kernel's. Off Windows, end of input means JARVIS is gone: it stops its group.
 */
import { spawn } from 'child_process';
import { fileURLToPath } from 'url';
import * as path from 'path';

const KILL_AFTER_MS = 1_500;
const win = process.platform === 'win32';
const say = (o) => { try { process.stdout.write(`${JSON.stringify(o)}\n`); } catch { /* the reader is gone */ } };
process.stdout.on('error', () => {});
if (!win) process.on('SIGTERM', () => {}); // its own group signal must not end it before it has finished

let buffered = ''; let gone = false; let started = false;
process.stdin.setEncoding('utf8');
process.stdin.on('data', (d) => {
  buffered += d;
  const end = buffered.indexOf('\n');
  if (end < 0 || started) return;
  started = true;
  void go(JSON.parse(buffered.slice(0, end)));
});
process.stdin.on('end', () => {
  if (gone) return;
  gone = true;
  if (!started) process.exit(0);
  if (win) return;
  try { process.kill(-process.pid, 'SIGTERM'); } catch { /* none left */ }
  setTimeout(() => process.kill(-process.pid, 'SIGKILL'), KILL_AFTER_MS); // ends the launcher too
});

async function go(req) {
  let breakaway;
  if (win && req.breakaway) { // before any spawn here, so the launcher's immediate job is the design's job
    const { createWithBreakaway } = await import('./win32.mjs');
    const member = path.join(path.dirname(fileURLToPath(import.meta.url)), 'member.mjs');
    breakaway = createWithBreakaway([process.execPath, member, req.dir, 'escapeL'].map((s) => `"${s}"`).join(' '));
  }
  // `cmd /d /s /c "…"` as tools/devTools.ts starts a server on Windows.
  const child = spawn(req.file, req.args, { stdio: 'ignore', windowsHide: true, windowsVerbatimArguments: !!req.verbatim });
  child.once('error', (e) => { say({ error: e.message }); process.exit(1); });
  child.once('spawn', () => say({ started: child.pid, ...(breakaway ? { breakaway } : {}) }));
}
setInterval(() => {}, 60_000);
setTimeout(() => process.exit(0), 150_000);
