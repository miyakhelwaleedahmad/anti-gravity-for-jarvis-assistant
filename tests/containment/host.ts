/**
 * tests/containment/host.ts: stands in for JARVIS where the test has to end it (tests/serverContainmentTest.ts,
 * section 5). It uses the real dev tool. host.ts <mode> <project folder> <port> <token>; one JSON line per answer.
 *
 *   run            starts the server, and two programs of its own that must outlive it; then waits for "exit"
 *   ui             the same, from inside a job with UI limits (such a job may refuse another one inside it)
 *   before-assign, after-assign, after-go   ends itself, as in a crash, at that point of the launch
 */
import { spawn } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';

const [mode, dir, port, token] = process.argv.slice(2) as [string, string, string, string];
const say = (o: unknown) => fs.writeSync(1, `${JSON.stringify(o)}\n`);
const { devTool, replaceDevToolDeps } = await import('../../tools/devTools.js');
const { windowsJobs } = await import('../../system/windowsJob.js');
const real = await windowsJobs();
if ('unavailable' in real) { say({ error: real.unavailable }); process.exit(1); }
/** Ends this process as the Task Manager does: nothing of it runs any more. */
const crash = () => { process.kill(process.pid, 'SIGKILL'); };

const start = async () => JSON.parse(String(await devTool.execute({ action: 'start_server', project: dir, script: 'dev', port: Number(port) })));
if (mode === 'run' || mode === 'ui') {
  if (mode === 'ui') {
    const { limitOwnUi } = await import('./win32.js');
    say({ outer: limitOwnUi() });
  }
  // Started before and after the server: had either got the job's handle, the server would live on with it.
  const bystander = () => { const c = spawn(process.execPath, ['-e', 'setTimeout(() => {}, 240000)', token], { detached: true, stdio: 'ignore', windowsHide: true }); c.unref(); return c.pid; };
  const before = bystander();
  const started = await start();
  say({ started, bystanders: [before, bystander()] });
  process.stdin.on('data', () => process.exit(0));
} else {
  const { startContained } = await import('../../system/processContainer.js');
  const note = (pid: number) => fs.writeFileSync(path.join(dir, 'launcher.pid'), String(pid));
  const dying = { create() {
    const job = real.create();
    return { ...job, assign(pid: number) {
      note(pid);
      if (mode === 'before-assign') crash();
      job.assign(pid);
      if (mode === 'after-assign') crash();
    } };
  } };
  if (mode === 'after-go') {
    startContained(dying, { file: process.execPath, args: ['server.js', token], cwd: dir, extraEnv: { PORT: port } });
    crash();
  } else {
    replaceDevToolDeps({ jobDriver: async () => dying });
    await start();
  }
  say({ error: 'still here' });
}
