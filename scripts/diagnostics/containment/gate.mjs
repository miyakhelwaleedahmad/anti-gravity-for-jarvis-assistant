/** The launch sequence of the design (v2, section 1.4), steps 3 to 8. */
import { spawn } from 'child_process';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const win = process.platform === 'win32';
export const w32 = win ? await import('./win32.mjs') : undefined;

export function treeRequest(dir) {
  const member = path.join(here, 'member.mjs');
  return win
    ? { file: process.env.ComSpec || 'cmd.exe', args: ['/d', '/s', '/c', `""${process.execPath}" "${member}" "${dir}" A"`], verbatim: true, dir }
    : { file: process.execPath, args: [member, dir, 'A'], dir };
}

/** `job` undefined: the launcher is not put in a job (the "today" control on Windows, and Linux). */
export async function launch(req, job) {
  const child = spawn(process.execPath, [path.join(here, 'launcher.mjs')], { stdio: ['pipe', 'pipe', 'ignore'], windowsHide: true, detached: !win });
  let verified;
  if (job) {
    // Same synchronous turn as spawn: Node still holds the launcher's handle, so its id cannot be reused.
    if (!child.pid || child.exitCode !== null) throw new Error('the launcher did not start');
    const h = w32.openProcess(child.pid, w32.ACCESS.setQuota | w32.ACCESS.terminate | w32.ACCESS.queryLimited);
    try { w32.assign(job, h); verified = w32.inJob(h, job); } catch (e) { child.kill(); throw e; } finally { w32.closeHandle(h); }
    if (!verified) { child.kill(); throw new Error('assigned, but IsProcessInJob says no'); }
  }
  const reply = new Promise((resolve, reject) => {
    let text = '';
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (d) => { text += d; const i = text.indexOf('\n'); if (i >= 0) resolve(JSON.parse(text.slice(0, i))); });
    child.once('exit', (code) => reject(new Error(`the launcher exited (${code}) before it answered`)));
    setTimeout(() => reject(new Error('the launcher did not answer within 30 s')), 30_000).unref();
  });
  child.stdin.on('error', () => {});
  child.stdin.write(`${JSON.stringify(req)}\n`);
  const answer = await reply;
  if (answer.error) throw new Error(`the launcher could not start the command: ${answer.error}`);
  return { child, pid: child.pid, verified, ...answer };
}
