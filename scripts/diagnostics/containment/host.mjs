/**
 * Stands in for JARVIS in T5: node host.mjs <dir> <contained|uncontained|leaked>. It is killed by the experiment.
 *   contained    the design: the job's only handle is here
 *   uncontained  Windows control: no job of ours (what happens today)
 *   leaked       Windows control: the job handle is inheritable, so other children hold it too
 */
import { spawn } from 'child_process';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { launch, treeRequest, w32 } from './gate.mjs';

const [dir, mode] = process.argv.slice(2);
const job = w32 && mode !== 'uncontained' ? w32.createJob() : undefined;
if (job && mode === 'leaked') w32.makeInheritable(job);
// Started before and after the launcher, detached, and expected to outlive this process: if either
// held the job's handle (or, on Linux, the launcher's stdin), the cleanup would not happen.
const bystander = async (name) => {
  const c = spawn(process.execPath, [path.join(path.dirname(fileURLToPath(import.meta.url)), 'member.mjs'), dir, name], { stdio: 'ignore', detached: true, windowsHide: true });
  await new Promise((resolve, reject) => { c.once('spawn', resolve); c.once('error', reject); });
};
await bystander('before');
const l = await launch(treeRequest(dir), job);
await bystander('after');
process.stdout.write(`${JSON.stringify({ launcher: l.pid, verified: l.verified })}\n`);
setInterval(() => {}, 60_000);
setTimeout(() => process.exit(0), 150_000);
