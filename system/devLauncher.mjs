/**
 * system/devLauncher.mjs
 * ─────────────────────────────────────────────────────────────────────────────
 * Starts one dev server for JARVIS (system/processContainer.ts), after JARVIS
 * has put this process in a job: what it starts is then in the job from its
 * first moment. It starts nothing before it reads one line, {"file","args"}, on
 * its input. End of input before that means JARVIS is gone: it exits.
 *
 * Folder, environment, output and error are its own, passed on as they are, and
 * it ends as the command ends, with its exit code.
 */
import { spawn } from 'child_process';

let text = '';
let told = false;
process.stdin.setEncoding('utf8');
process.stdin.on('data', (data) => {
  if (told) return;
  text += data;
  const end = text.indexOf('\n');
  if (end < 0) return;
  told = true;
  start(JSON.parse(text.slice(0, end)));
});
const gone = () => { if (!told) process.exit(0); };
process.stdin.on('end', gone);
process.stdin.on('error', gone);

function start({ file, args }) {
  const child = spawn(file, args, { stdio: ['ignore', 'inherit', 'inherit'], windowsHide: true, shell: false });
  child.once('error', (err) => {
    console.error(`JARVIS could not start ${file}: ${err.code ?? err.message}`);
    process.exitCode = 127;
  });
  child.once('exit', (code) => process.exit(code ?? 1));
}
