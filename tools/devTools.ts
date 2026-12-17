/**
 * tools/devTools.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The `dev` tool (P10), for projects in the project folders
 * (JARVIS_PROJECT_DIRS): list package scripts; run test, build, lint,
 * typecheck or check scripts (level 1) and report the exit code; start a
 * development server (dev, start, serve, preview — level 1) and confirm it
 * answers on its port; stop a server (level 2) — only one JARVIS started.
 * A script of a project other than JARVIS asks the owner before its first
 * run each session (SEC-07, below).
 *
 * The package manager (npm, pnpm or yarn, from the lock file) runs the
 * script; the script name is checked against package.json and an allowlist,
 * so nothing typed reaches a shell.
 *
 * Owner's PC, 2026-12-15: "pnpm run dev" started a second JARVIS in JARVIS's
 * own folder, and "it answers on port 9000" was reported about the running
 * JARVIS's own bridge, named in the new process's output. Now JARVIS's own
 * server scripts (and any script that runs jarvis.ts) are refused, and a port
 * counts only if it was not listening before the start and the process that
 * holds it is the started one or one of its children; when the system cannot
 * say which process holds it, the start is unverifiable, never verified.
 *
 * Review, 2026-12-17 (owner-approved remediation): every server gets a start
 * marker (DEV_SERVER_MARKER) that what it starts inherits; a stop finds the
 * server's processes by parent ids, process group and (Linux) that marker, and
 * reports three facts: root process ended, port closed, process tree
 * verified. Verified only where processes that detached themselves can be
 * ruled out (Linux); elsewhere a stop that worked is unverifiable. A cancelled
 * call never reports a start, and a stop reacts to the call's budget. Server
 * scripts that reach jarvis.ts through other scripts are refused.
 */

import { execFile, spawn, type ChildProcess } from 'child_process';
import { randomBytes } from 'crypto';
import { fileURLToPath } from 'url';
import { promisify } from 'util';
import * as fs from 'fs';
import * as path from 'path';
import type { AgentTool } from '../core/toolRegistryV2.js';
import type { Verifier } from '../core/verifiers.js';
import { projectRoots } from '../perception/gitProbe.js';
import { devPorts, httpInfo, portOpen } from '../perception/devProbe.js';
import { getWorkspaceRoot, isPathInside } from '../core/workspaceRoot.js';
import { realPathOf } from '../security/fsPolicy.js';
import { redact } from '../security/redactor.js';
import { childEnv } from '../system/childEnv.js';

type CheckStatus = 'verified' | 'failed' | 'unverifiable';
interface Check { status: CheckStatus; evidence: string }

class NotDone extends Error {}

/**
 * Scripts of projects other than JARVIS that ran this session (SEC-07): the
 * project, the script and its text. The risk engine asks the owner before the
 * first run of each; the same unchanged script then runs without asking until
 * JARVIS restarts. Changed text is a new script and asks again.
 */
const ranThisSession = new Set<string>();
const scriptKey = (project: string, script: string) =>
  `${realPathOf(project)}\u0000${script}\u0000${packageScripts(project)[script] ?? ''}`;

export function scriptRanThisSession(project: string, script: string): boolean {
  return ranThisSession.has(scriptKey(project, script));
}

/** Scripts JARVIS runs and waits for. */
export const RUN_SCRIPTS = /^(test|build|lint|typecheck|type-check|check)(:[\w.-]+)?$/i;
/** Scripts that start a server. */
export const SERVER_SCRIPTS = /^(dev|start|serve|preview)(:[\w.-]+)?$/i;
const SAFE_NAME = /^[\w:.-]{1,60}$/;

const RUN_MS = Number(process.env['JARVIS_DEV_RUN_TIMEOUT_MS'] ?? 10 * 60_000);
const SERVER_START_MS = Number(process.env['JARVIS_DEV_SERVER_START_MS'] ?? 30_000);
const OUTPUT_LINES = 40;

const verified = (evidence: string): Check => ({ status: 'verified', evidence });
const failed = (evidence: string): Check => ({ status: 'failed', evidence });
const unverifiable = (evidence: string): Check => ({ status: 'unverifiable', evidence });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** A folder with a package.json inside the project folders, or the reason it is not. */
export function projectProblem(raw: unknown): { project?: string; refused?: string } {
  const roots = projectRoots();
  const requested = typeof raw === 'string' && raw.trim() ? raw.trim() : roots[0] ?? '';
  if (/[\u0000-\u001f;|&<>`$]/.test(requested)) return { refused: 'The project path holds characters a folder name does not need.' };
  const resolved = path.resolve(roots[0] ?? process.cwd(), requested);
  const real = realPathOf(resolved);
  if (!roots.map((r) => realPathOf(r)).some((root) => isPathInside(root, real))) {
    return { refused: 'JARVIS runs scripts only in the project folders (JARVIS_PROJECT_DIRS).' };
  }
  if (!fs.existsSync(path.join(resolved, 'package.json'))) return { refused: `${resolved} has no package.json.` };
  return { project: resolved };
}

function needProject(raw: unknown): string {
  const { project, refused } = projectProblem(raw);
  if (!project) throw new NotDone(refused ?? 'No project.');
  return project;
}

export function packageScripts(project: string): Record<string, string> {
  try {
    const scripts = JSON.parse(fs.readFileSync(path.join(project, 'package.json'), 'utf8'))?.scripts;
    return scripts && typeof scripts === 'object' ? scripts : {};
  } catch {
    return {};
  }
}

const RUNS_JARVIS = /\bjarvis\.[cm]?[jt]s\b/i;
/** How many levels of scripts that run other scripts JARVIS follows. */
const SCRIPT_DEPTH = 10;
const escapeRegExp = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * Whether script `name` reaches jarvis.ts through other scripts of the same
 * package.json (review, 2026-12-17: "dev": "npm run boot" with "boot": "tsx
 * jarvis.ts" was allowed). Followed: any word of a script that names another
 * script (npm/pnpm/yarn run X, run-p/run-s/npm-run-all X or a pattern such as
 * boot:*, concurrently "npm:X"), and the pre/post scripts npm runs around
 * each. Returns the scripts on the way (empty: `name` itself), "too deep" when
 * the chain is longer than JARVIS follows, or undefined. A program that starts
 * jarvis.ts from its own code is not seen here.
 */
function jarvisThroughScripts(all: Record<string, string>, name: string): string[] | 'too deep' | undefined {
  const names = Object.keys(all);
  const seen = new Set<string>();
  const walk = (current: string, via: string[]): string[] | 'too deep' | undefined => {
    if (seen.has(current)) return undefined;
    if (via.length > SCRIPT_DEPTH) return 'too deep';
    seen.add(current);
    const text = String(all[current] ?? '');
    if (RUNS_JARVIS.test(text)) return via;
    const next = new Set<string>([`pre${current}`, `post${current}`].filter((n) => Object.hasOwn(all, n)));
    for (const word of text.split(/[\s"'`;&|()<>]+/)) {
      const ref = word.replace(/^npm:/, '');
      if (!ref) continue;
      if (ref.includes('*')) {
        const pattern = new RegExp(`^${ref.split('*').map(escapeRegExp).join('.*')}$`);
        for (const n of names) if (pattern.test(n)) next.add(n);
      } else if (Object.hasOwn(all, ref)) {
        next.add(ref);
      }
    }
    for (const n of next) {
      const found = walk(n, [...via, n]);
      if (found) return found;
    }
    return undefined;
  };
  return walk(name, []);
}

/** Why `script` cannot be run (`kind` run) or started as a server, or undefined. */
export function scriptProblem(project: string, script: unknown, kind: 'run' | 'server'): string | undefined {
  const name = typeof script === 'string' ? script.trim() : '';
  if (!name) return 'Say which script.';
  if (!SAFE_NAME.test(name)) return `"${name.slice(0, 40)}" is not a script name.`;
  const all = packageScripts(project);
  if (!Object.hasOwn(all, name)) return `package.json has no "${name}" script.`;
  // A second JARVIS: its own folder's server scripts, or a script that runs jarvis.ts,
  // itself (2026-12-15) or through other scripts (2026-12-17).
  if (kind === 'server') {
    if (realPathOf(project) === realPathOf(getWorkspaceRoot())) return `JARVIS does not start a second copy of itself: "${name}" is JARVIS's own server script.`;
    const via = jarvisThroughScripts(all, name);
    if (via === 'too deep') return `JARVIS does not start a second copy of itself, and cannot check "${name}": it runs other scripts more than ${SCRIPT_DEPTH} levels deep.`;
    if (via) return `JARVIS does not start a second copy of itself: "${name}" runs jarvis.ts${via.length ? ` through ${via.map((v) => `"${v}"`).join(', then ')}` : ''}.`;
  }
  const allowed = kind === 'run' ? RUN_SCRIPTS : SERVER_SCRIPTS;
  if (!allowed.test(name)) {
    return kind === 'run'
      ? `JARVIS runs only test, build, lint, typecheck and check scripts, not "${name}".`
      : `JARVIS starts only dev, start, serve and preview scripts as servers, not "${name}".`;
  }
  return undefined;
}

function packageManager(project: string): string {
  if (fs.existsSync(path.join(project, 'pnpm-lock.yaml'))) return 'pnpm';
  if (fs.existsSync(path.join(project, 'yarn.lock'))) return 'yarn';
  return 'npm';
}

/** How to start `<pm> run <script>` without a shell (on Windows the package managers are .cmd files). */
function scriptCommand(project: string, script: string): { file: string; args: string[] } {
  const pm = packageManager(project);
  return process.platform === 'win32'
    ? { file: process.env['ComSpec'] || 'cmd.exe', args: ['/d', '/s', '/c', `${pm} run ${script}`] }
    : { file: pm, args: ['run', script] };
}

function tail(text: string, lines = OUTPUT_LINES): string {
  return redact(text.split(/\r?\n/).filter((l) => l.trim()).slice(-lines).join('\n')).slice(-6_000);
}

// ── Scripts ──────────────────────────────────────────────────────────────────

function scripts(project: string): Record<string, unknown> {
  return {
    project,
    scripts: Object.entries(packageScripts(project)).slice(0, 60).map(([name, command]) => ({
      name, command: redact(String(command)).slice(0, 160),
      jarvis: RUN_SCRIPTS.test(name) ? 'runs it' : SERVER_SCRIPTS.test(name) ? 'starts it as a server' : 'does not run it',
    })),
  };
}

function runScript(project: string, script: string): Promise<Record<string, unknown>> {
  const { file, args } = scriptCommand(project, script);
  const started = Date.now();
  return new Promise((resolve) => {
    execFile(file, args, { cwd: project, timeout: RUN_MS, windowsHide: true, shell: false, maxBuffer: 16 * 1024 * 1024, env: childEnv({ CI: process.env['CI'] ?? '1', FORCE_COLOR: '0' }) },
      (err, stdout, stderr) => {
        const timedOut = !!err && (err as any).killed === true;
        const code = err ? (typeof (err as any).code === 'number' ? (err as any).code : null) : 0;
        const seconds = Math.round((Date.now() - started) / 100) / 10;
        resolve({
          project, script, exitCode: code, seconds, timedOut,
          output: tail(`${stdout}\n${stderr}`),
          did: `ran "${script}" in ${path.basename(project)}`,
          check: timedOut
            ? failed(`the script was stopped after ${Math.round(RUN_MS / 1000)} seconds`)
            : verified(`the script ran for ${seconds} s and exited with code ${code}${code === 0 ? '' : ' (it reported a failure)'}`),
        });
      });
  });
}

// ── Servers ──────────────────────────────────────────────────────────────────

interface Server {
  pid: number; project: string; script: string; port?: number; startedAt: string; child: ChildProcess; output: string[];
  /** JARVIS is stopping it (stop_server): its exit is not a crash. */
  stopping?: boolean;
  /** Settles when the process's exit (and its last output) has been recorded. */
  closed: Promise<void>;
  /** The value of its start marker (DEV_SERVER_MARKER), given to it and everything it starts. */
  marker?: string;
  /** Linux: its start time in clock ticks since boot; processes started before it are never searched. */
  startTicks?: number;
}

const servers = new Map<number, Server>();
/** Every server started this session by process id, kept after it exits (processTree: was this id's process ours, and has it exited?). */
const started = new Map<number, Server>();

/** Servers JARVIS started (the risk engine uses this to refuse other PIDs). */
export function isJarvisServer(pid: unknown): boolean {
  return typeof pid === 'number' && servers.has(pid);
}

export function jarvisServersIn(project: string): number[] {
  return [...servers.values()].filter((s) => s.project === project).map((s) => s.pid);
}

/** How a server JARVIS started ended: stopped by JARVIS (stop_server), or by itself — a crash, or a signal from elsewhere. */
export interface ServerExit { code: number | null; signal: string | null; at: string; by: 'jarvis' | 'itself' }

interface KnownServer { project: string; script: string; pid: number; exit?: ServerExit; lastLines: string[] }

/**
 * Servers JARVIS started at least once, by port, kept after they stop — with
 * how they ended and their last output lines (redacted): the error recovery
 * (core/stepRecovery.ts) and the diagnosis (core/diagnosis.ts) restart one
 * when its port stops answering, and say why it stopped. In memory only.
 */
const known = new Map<number, KnownServer>();

export function knownServerOnPort(port: number): { project: string; script: string } | undefined {
  const entry = known.get(port);
  return entry ? { project: entry.project, script: entry.script } : undefined;
}

/**
 * Waits (at most `ms`) for servers that may have just ended but whose exit
 * JARVIS has not recorded yet: the process is gone, or its port no longer
 * answers (on Linux an ended child still looks alive until it is reaped). On
 * a slow PC the diagnosis ran in that gap and said "stopped" without the exit
 * code (Windows), or "runs but does not answer" (Linux). Returns how many it
 * waited for; a server that is alive but hung costs at most `ms`.
 */
export async function settleServerExits(ms = 2_000): Promise<number> {
  const all = [...servers.values()];
  const silent = await Promise.all(all.map(async (s) => !alive(s.pid) || (s.port !== undefined && !(await portOpen(s.port)))));
  const ended = all.filter((_, i) => silent[i]);
  if (ended.length === 0) return 0;
  await Promise.race([Promise.all(ended.map((s) => s.closed)), sleep(ms)]);
  return ended.length;
}

/** Every server JARVIS started this session, by port: running or not, how it ended, its last lines. */
export function knownServers(): Array<{ port: number; project: string; script: string; pid: number; running: boolean; exit?: ServerExit; lastLines: string[] }> {
  return [...known].map(([port, k]) => {
    const live = servers.get(k.pid);
    return {
      port, project: k.project, script: k.script, pid: k.pid,
      running: !!live && alive(k.pid),
      ...(k.exit ? { exit: k.exit } : {}),
      lastLines: live ? lastLines(live.output) : k.lastLines,
    };
  });
}

/** The last few output lines, redacted and cut short. */
/**
 * The last lines a server wrote, kept for the diagnosis (core/diagnosis.ts
 * picks the telling one and skips npm's own). 20, not 6: npm on Windows
 * writes six or more "npm error …" lines after a crash, which pushed the
 * server's own error out of a 6-line window.
 */
export function lastLines(output: string[], n = 20): string[] {
  return tail(output.join('\n'), n).split('\n').filter(Boolean).map((l) => l.slice(0, 200));
}

/** The running server JARVIS started on `port`, if any. */
export function jarvisServerOnPort(port: number): { pid: number; project: string; script: string } | undefined {
  const server = [...servers.values()].find((s) => s.port === port && alive(s.pid));
  return server ? { pid: server.pid, project: server.project, script: server.script } : undefined;
}

/**
 * Whether a process runs (2026-12-17 review): running; gone (no such process,
 * or on Linux a zombie: ended, holding nothing, waiting for its new parent to
 * collect it); denied (it runs, but JARVIS may not signal it: EPERM, another
 * user's or an elevated process); unknown (its state could not be read).
 * Before, every error counted as gone, so a child JARVIS could not stop was
 * reported stopped.
 */
export type ProcessState = 'running' | 'gone' | 'denied' | 'unknown';

const errCode = (err: unknown): string => String((err as NodeJS.ErrnoException | undefined)?.code ?? '');
/** A /proc read that failed because the process has ended. */
const endedDuringRead = (err: unknown) => errCode(err) === 'ENOENT' || errCode(err) === 'ESRCH';

function processState(pid: number): ProcessState {
  try {
    process.kill(pid, 0);
  } catch (err) {
    return errCode(err) === 'ESRCH' ? 'gone' : errCode(err) === 'EPERM' ? 'denied' : 'unknown';
  }
  if (process.platform !== 'linux') return 'running';
  try {
    const stat = fs.readFileSync(`/proc/${pid}/stat`, 'utf8');
    return stat.slice(stat.lastIndexOf(')') + 2, stat.lastIndexOf(')') + 3) === 'Z' ? 'gone' : 'running';
  } catch (err) {
    return endedDuringRead(err) ? 'gone' : 'unknown';
  }
}

/** Not gone: running, or running where JARVIS may not signal it, or not known to have ended. */
function alive(pid: number): boolean {
  return activeDeps.processState(pid) !== 'gone';
}

/** Whether the started process itself has exited (Node saw its exit): its id may now name another process. */
const exited = (s: Server | undefined) => !!s && (s.child.exitCode !== null || s.child.signalCode !== null);

/**
 * Waits until `done()` holds or the step's limit passes: `normal` ms, or
 * `quick` ms once the call's time has run out (`signal` aborted), counted
 * from the step's start. True when `done()` held.
 */
async function waitFor(done: () => boolean, normal: number, quick: number, signal?: AbortSignal): Promise<boolean> {
  const t0 = Date.now();
  for (;;) {
    if (done()) return true;
    if (Date.now() - t0 >= (signal?.aborted ? quick : normal)) return done();
    await sleep(100);
  }
}

/** A signal for one lookup: aborted after `normal` ms, or `quick` ms after the call's own signal aborts. */
function stepSignal(normal: number, quick: number, signal?: AbortSignal): { signal: AbortSignal; done: () => void } {
  const ac = new AbortController();
  const timers = [setTimeout(() => ac.abort(), normal)];
  const onAbort = () => { timers.push(setTimeout(() => ac.abort(), quick)); };
  if (signal?.aborted) onAbort(); else signal?.addEventListener('abort', onAbort, { once: true });
  return { signal: ac.signal, done: () => { for (const t of timers) clearTimeout(t); signal?.removeEventListener('abort', onAbort); } };
}

/** The limits of a stop's steps once the call's time has run out (a few seconds in all, within the stop grace). */
const QUICK = { kill: 1_200, root: 800, tree: 1_500, rest: 500, port: 300 } as const;

/** How long taskkill may take (JARVIS_DEV_KILL_MS); it is ended after that, and each process is stopped directly. */
function killMs(): number {
  const ms = Number(process.env['JARVIS_DEV_KILL_MS'] ?? '3000');
  return Number.isFinite(ms) && ms > 0 ? ms : 3000;
}

function killTree(pid: number): Promise<void> {
  return new Promise((resolve) => {
    if (process.platform === 'win32') {
      // Bounded (2026-12-17): a taskkill that hangs no longer holds the stop.
      execFile('taskkill', ['/pid', String(pid), '/T', '/F'], { windowsHide: true, shell: false, env: childEnv(), timeout: killMs() }, () => resolve());
      return;
    }
    try { process.kill(-pid, 'SIGTERM'); } catch { try { process.kill(pid, 'SIGTERM'); } catch { /* gone */ } }
    resolve();
  });
}

/**
 * How long a stopped server's port may take to close. On Windows the npm/cmd
 * wrapper ends a moment before the node process under it, and a port checked
 * once, at once, was still open: a stop that worked was reported as failed
 * (Windows CI, 2026-12-03: "process 7676 (port 64528): stopped, port still open").
 */
function portCloseMs(): number {
  const ms = Number(process.env['JARVIS_DEV_PORT_CLOSE_MS'] ?? '5000');
  return Number.isFinite(ms) && ms >= 0 ? ms : 5000;
}

/** True once nothing answers on the port; false if it still does after `ms` (QUICK.port once the call's time ran out). */
async function portClosedWithin(port: number, ms: number, signal?: AbortSignal): Promise<boolean> {
  const t0 = Date.now();
  for (;;) {
    if (!(await portOpen(port))) return true;
    if (Date.now() - t0 >= (signal?.aborted ? Math.min(ms, QUICK.port) : ms)) return false;
    await sleep(100);
  }
}

/** Stops one process directly (Windows: TerminateProcess; a negative id off Windows: its process group). */
function terminate(pid: number): void {
  try { process.kill(pid, 'SIGKILL'); } catch { /* gone */ }
}

/**
 * How a stop went, fact by fact (owner's decision, 2026-12-17): whether the
 * started process itself ended; the processes still running (`denied`: of
 * those, the ones JARVIS may not signal); processes whose state could not be
 * read; whether the parent chains could be read; whether processes outside
 * them (the process group, the start marker) could be searched completely;
 * whether the call's time ran out during the stop.
 */
interface StopOutcome {
  rootEnded: boolean;
  survivors: number[];
  denied: number[];
  unknown: number[];
  treeRead: boolean;
  related: { complete: boolean; reason?: string };
  timedOut: boolean;
}

/**
 * Stops a started process and everything that belongs to it, and checks that
 * they are gone (2026-12-17). The kill (taskkill /T /F, or the process group
 * off Windows) is bounded; then each process still running is stopped
 * directly. Which processes belong to it:
 *  - its tree by parent ids, read before the kill off Windows (an orphan is
 *    re-parented there) and after it everywhere;
 *  - off Windows, its process group, and on Linux every process of this user
 *    started after it that carries its start marker (relatedProcesses): a
 *    child that detached itself, or whose parent had exited, has no parent
 *    chain to it (review, 2026-12-17: such a child survived a "verified" stop).
 * The search runs again after the processes were stopped, since one may have
 * started another as it was told to stop. Once the started process has
 * exited, its id is never signalled: another process may have it now.
 * When `signal` aborts (the call's time ran out), the remaining steps use the
 * QUICK limits and the stop still returns what it found.
 */
async function stopAndWait(server: Server, signal?: AbortSignal): Promise<StopOutcome> {
  const pid = server.pid;
  const win = process.platform === 'win32';
  const rootExited = () => exited(server);
  const lookup = async <T>(fn: (s: AbortSignal) => Promise<T>): Promise<T> => {
    const step = stepSignal(LIST_MS, QUICK.tree, signal);
    try { return await fn(step.signal); } finally { step.done(); }
  };
  const before = win ? undefined : await lookup((s) => activeDeps.processTree(pid, s));
  let killed = false;
  const settle = () => { killed = true; };
  await Promise.race([activeDeps.killTree(pid).then(settle, settle), waitFor(() => killed, killMs(), Math.min(killMs(), QUICK.kill), signal)]);
  await waitFor(() => rootExited() || activeDeps.processState(pid) === 'gone', 3_000, QUICK.root, signal);
  const after = await lookup((s) => activeDeps.processTree(pid, s));
  const treeRead = after !== undefined && (win || before !== undefined);
  const known = new Set<number>([pid, ...(before ?? []), ...(after ?? [])]);
  const related = { complete: true, reason: undefined as string | undefined };
  const candidates = () => [...known].filter((p) => p !== process.pid && !(p === pid && rootExited()));
  const stillThere = (p: number) => activeDeps.processState(p) !== 'gone';
  for (let round = 0; round < 4; round++) {
    const found = await lookup((s) => activeDeps.relatedProcesses(pid, server.marker, server.startTicks, s));
    if (!found.complete) { related.complete = false; related.reason ??= found.reason ?? 'some processes could not be inspected'; }
    const fresh = found.pids.filter((p) => !known.has(p));
    for (const p of found.pids) known.add(p);
    const live = candidates().filter(stillThere);
    if (round > 0 && fresh.length === 0) break;
    if (live.length === 0) { if (round > 0) break; continue; }
    // The group only while the started process runs: until then its id is certainly that group's.
    if (!win && !rootExited()) activeDeps.terminate(-pid);
    for (const p of live) activeDeps.terminate(p);
    await waitFor(() => live.every((p) => !stillThere(p)), 2_000, QUICK.rest, signal);
  }
  const states = candidates().map((p) => [p, activeDeps.processState(p)] as const);
  return {
    rootEnded: rootExited() || activeDeps.processState(pid) === 'gone',
    survivors: states.filter(([, s]) => s === 'running' || s === 'denied').map(([p]) => p),
    denied: states.filter(([, s]) => s === 'denied').map(([p]) => p),
    unknown: states.filter(([, s]) => s === 'unknown').map(([p]) => p),
    treeRead,
    related: related.reason === undefined ? { complete: related.complete } : { complete: related.complete, reason: related.reason },
    timedOut: !!signal?.aborted,
  };
}

const URL_PORT = /(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})/g;

const run = promisify(execFile);
const LIST_MS = 10_000;

/** Port → every process that holds a listening socket on it (a socket can be shared or inherited). */
type Listeners = Map<number, number[]>;
const hold = (out: Listeners, port: number, pid?: number) => {
  const holders = out.get(port) ?? [];
  if (pid !== undefined && !holders.includes(pid)) holders.push(pid);
  out.set(port, holders);
};

/**
 * Listening TCP sockets from `netstat -ano` output, in any language
 * (2026-12-17): a listening socket's remote address is 0.0.0.0:0 or [::]:0,
 * remote port 0, which no connection has. The State column (LISTENING,
 * ABHÖREN, ÉCOUTE, 待ち受け中 …) is translated and not read; the protocol,
 * the addresses and the process id are not.
 */
export function parseNetstatListeners(text: string): Listeners {
  const out: Listeners = new Map();
  for (const line of text.split(/\r?\n/)) {
    const f = line.trim().split(/\s+/);
    if (f.length < 4 || f[0]!.toUpperCase() !== 'TCP') continue;
    const local = /:(\d+)$/.exec(f[1]!)?.[1];
    const remotePort = /:(\d+)$/.exec(f[2]!)?.[1];
    const pid = Number(f[f.length - 1]);
    if (!local || remotePort !== '0' || !Number.isInteger(pid) || pid < 0) continue;
    hold(out, Number(local), pid);
  }
  return out;
}

/** TCP ports listening now, with the processes that hold each where the system says; undefined if it cannot be read. */
async function listListeners(signal?: AbortSignal): Promise<Listeners | undefined> {
  try {
    if (process.platform === 'win32') {
      const out: Listeners = new Map();
      for (const proto of ['TCP', 'TCPv6']) {
        const { stdout } = await run('netstat', ['-ano', '-p', proto], { windowsHide: true, timeout: LIST_MS, signal });
        for (const [port, pids] of parseNetstatListeners(stdout)) for (const pid of pids) hold(out, port, pid);
      }
      return out;
    }
    if (process.platform === 'linux') {
      const inodes = new Map<string, number>();
      for (const file of ['/proc/net/tcp', '/proc/net/tcp6']) {
        let text = '';
        try { text = fs.readFileSync(file, 'utf8'); } catch { continue; }
        for (const line of text.split('\n').slice(1)) {
          const f = line.trim().split(/\s+/);
          if (f[3] === '0A' && f[1] && f[9]) inodes.set(f[9], parseInt(f[1].split(':')[1]!, 16));
        }
      }
      const out: Listeners = new Map();
      for (const port of inodes.values()) hold(out, port);
      for (const pid of fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d))) {
        let fds: string[] = [];
        try { fds = fs.readdirSync(`/proc/${pid}/fd`); } catch { continue; }
        for (const fd of fds) {
          let link = '';
          try { link = fs.readlinkSync(`/proc/${pid}/fd/${fd}`); } catch { continue; }
          const inode = /^socket:\[(\d+)\]$/.exec(link)?.[1];
          const port = inode ? inodes.get(inode) : undefined;
          if (port !== undefined) hold(out, port, Number(pid));
        }
      }
      return out;
    }
    const { stdout } = await run('lsof', ['-nP', '-iTCP', '-sTCP:LISTEN', '-F', 'pn'], { timeout: LIST_MS, signal });
    const out: Listeners = new Map();
    let pid: number | undefined;
    for (const line of stdout.split('\n')) {
      if (line.startsWith('p')) pid = Number(line.slice(1));
      const port = /^n.*:(\d+)$/.exec(line)?.[1];
      if (port) hold(out, Number(port), pid);
    }
    return out;
  } catch {
    return undefined;
  }
}

/** A process's parent and, where the system says, when it started (comparable only within one table). */
interface ProcEntry { ppid: number; start?: number }
type ProcTable = Map<number, ProcEntry>;
/** Reads a /proc file (a parameter so a test can make one unreadable). */
type ReadFile = (file: string) => Buffer;
const readProcFile: ReadFile = (file) => fs.readFileSync(file);
/** /proc/<pid>/stat after the command name: [state, ppid, pgrp, session, …]; index 19 is the start time (clock ticks since boot). */
const statFields = (text: string) => text.slice(text.lastIndexOf(')') + 2).split(' ');
const PROC_IDS = () => fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).map(Number);

/**
 * The Windows process table from PowerShell lines "pid,ppid,created": created
 * in ms since 1970, empty when Windows gave none (2026-12-17: used to tell a
 * child from a process that got a reused parent id).
 */
export function parseWin32ProcessTable(text: string): ProcTable {
  const out: ProcTable = new Map();
  for (const line of text.split(/\r?\n/)) {
    const m = /^\s*(\d+),(\d+),(\d*)\s*$/.exec(line);
    if (m) out.set(Number(m[1]), { ppid: Number(m[2]), ...(m[3] ? { start: Number(m[3]) } : {}) });
  }
  return out;
}

const WIN32_PROCESSES = 'Get-CimInstance Win32_Process | ForEach-Object { $c = \'\'; try { if ($_.CreationDate) { $c = ([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds() } } catch {}; "$($_.ProcessId),$($_.ParentProcessId),$c" }';

/** Every process with its parent (and start time where known); undefined if it cannot be read completely. */
async function processTable(signal?: AbortSignal, read: ReadFile = readProcFile): Promise<ProcTable | undefined> {
  try {
    if (process.platform === 'linux') {
      const table: ProcTable = new Map();
      for (const pid of PROC_IDS()) {
        let f: string[];
        try {
          f = statFields(read(`/proc/${pid}/stat`).toString('utf8'));
        } catch (err) {
          if (endedDuringRead(err)) continue;
          return undefined; // an entry that cannot be read (2026-12-17): the table is incomplete, not "read"
        }
        table.set(pid, { ppid: Number(f[1]), start: Number(f[19]) });
      }
      return table;
    }
    if (process.platform === 'win32') {
      const { stdout } = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', WIN32_PROCESSES], { windowsHide: true, timeout: LIST_MS, signal });
      return parseWin32ProcessTable(stdout);
    }
    const { stdout } = await run('ps', ['-A', '-o', 'pid=,ppid='], { timeout: LIST_MS, signal });
    const table: ProcTable = new Map();
    for (const line of stdout.split('\n')) {
      const [pid, ppid] = line.trim().split(/\s+/).map(Number);
      if (pid) table.set(pid, { ppid: ppid ?? 0 });
    }
    return table;
  } catch {
    return undefined;
  }
}

/**
 * The tree under `root` in `table` (2026-12-17). A process is a child of its
 * parent only if it is not older than that parent: on Windows a parent id is
 * never updated, so after the parent ended and Windows gave its id to a new
 * process, an older process names the new one as its parent. When `root` has
 * exited and its id is in the table, that is another process now: neither it
 * nor what it started belongs to the tree; root's own orphans (older than it)
 * still do. Without start times, an exited root's id is followed no further.
 */
export function treeFrom(table: ProcTable, root: number, opts: { rootExited?: boolean } = {}): Set<number> {
  const tree = new Set<number>(opts.rootExited ? [] : [root]);
  const reuser = opts.rootExited ? table.get(root) : undefined;
  const rootStart = opts.rootExited ? undefined : table.get(root)?.start;
  const isChild = (entry: ProcEntry): boolean => {
    if (entry.ppid === root) {
      if (reuser) return reuser.start !== undefined && entry.start !== undefined && entry.start < reuser.start;
      return rootStart === undefined || entry.start === undefined || entry.start >= rootStart;
    }
    if (!tree.has(entry.ppid)) return false;
    const parentStart = table.get(entry.ppid)?.start;
    return parentStart === undefined || entry.start === undefined || entry.start >= parentStart;
  };
  for (let grew = true; grew;) {
    grew = false;
    for (const [pid, entry] of table) if (pid !== root && !tree.has(pid) && isChild(entry)) { tree.add(pid); grew = true; }
  }
  return tree;
}

/** A process and every process started under it (children, their children, …); undefined if it cannot be read. */
async function processTree(root: number, signal?: AbortSignal, read: ReadFile = readProcFile): Promise<Set<number> | undefined> {
  const table = await processTable(signal, read);
  return table && treeFrom(table, root, { rootExited: exited(started.get(root)) });
}

/**
 * The start marker (owner's decision, 2026-12-17): each server JARVIS starts
 * gets this variable with a new random value, and every process it starts
 * inherits it, detached or not. It ties those processes to the server so a
 * stop can find them on Linux; it is not a secret and proves nothing about
 * who started a process (any program can set it).
 */
export const DEV_SERVER_MARKER = 'JARVIS_DEV_SERVER_ID';

/**
 * Whether an environment block (NAME=value entries separated by NUL bytes)
 * holds exactly the entry `name=value`: compared as bytes, nothing of the
 * block is turned into text, and the buffer is zeroed before returning.
 */
export function envHasMarker(block: Buffer, name: string, value: string): boolean {
  const entry = Buffer.from(`${name}=${value}`);
  try {
    for (let at = block.indexOf(entry); at !== -1; at = block.indexOf(entry, at + 1)) {
      const end = at + entry.length;
      if ((at === 0 || block[at - 1] === 0) && (end === block.length || block[end] === 0)) return true;
    }
    return false;
  } finally {
    block.fill(0);
  }
}

/** /proc mounted so that other users' processes are hidden (hidepid), for a user who is not root; true when it cannot be told. */
function procHidesProcesses(): boolean {
  if (process.getuid?.() === 0) return false;
  try {
    for (const line of fs.readFileSync('/proc/self/mountinfo', 'utf8').split('\n')) {
      const [mount, fsPart] = line.split(' - ');
      if (mount?.split(' ')[4] !== '/proc' || fsPart?.split(' ')[0] !== 'proc') continue;
      return /(?:^|,)hidepid=(?:1|2|invisible|noaccess|ptraceable)(?:,|$)/.test(fsPart.split(' ')[2] ?? '');
    }
    return false;
  } catch {
    return true;
  }
}

/** Processes that belong to a server outside its parent chains, and whether the search was complete. */
interface Related { pids: number[]; complete: boolean; reason?: string }

/**
 * Processes that belong to the server `root` but that its parent chains may
 * not lead to (2026-12-17): off Windows, the members of its process group; on
 * Linux also every process of this user started at or after `since` (root's
 * start, clock ticks since boot) whose environment holds the start marker.
 * Owner's conditions for reading environments: only processes of the same
 * user; only those started after the server; the exact marker searched as
 * bytes (envHasMarker), each buffer zeroed after; nothing of any environment
 * kept, printed or returned (only process ids). Any process that cannot be
 * inspected (other than one that just ended) makes the search incomplete, and
 * the stop is then unverifiable. Windows and macOS cannot search this way:
 * incomplete, with the reason.
 */
async function relatedProcesses(root: number, marker: string | undefined, since: number | undefined, signal?: AbortSignal, read: ReadFile = readProcFile): Promise<Related> {
  if (process.platform === 'win32') return { pids: [], complete: false, reason: 'Windows cannot list processes that detached themselves' };
  if (process.platform !== 'linux') {
    const pids: number[] = [];
    try {
      const { stdout } = await run('ps', ['-A', '-o', 'pid=,pgid='], { timeout: LIST_MS, signal });
      for (const line of stdout.split('\n')) {
        const [pid, pgid] = line.trim().split(/\s+/).map(Number);
        if (pid && pgid === root) pids.push(pid);
      }
    } catch { /* the reason below says enough */ }
    return { pids, complete: false, reason: `processes that detached themselves cannot be found on ${process.platform}` };
  }
  const pids: number[] = [];
  let reason: string | undefined;
  if (marker === undefined || since === undefined) reason = "the server's start marker or start time is unknown";
  if (procHidesProcesses()) reason ??= "/proc hides other users' processes";
  const uid = process.getuid?.();
  let ids: number[] = [];
  try { ids = PROC_IDS(); } catch { return { pids, complete: false, reason: '/proc could not be read' }; }
  for (const pid of ids) {
    if (pid === process.pid) continue;
    let f: string[];
    try {
      f = statFields(read(`/proc/${pid}/stat`).toString('utf8'));
    } catch (err) {
      if (!endedDuringRead(err)) reason ??= 'some processes could not be inspected';
      continue;
    }
    if (f[0] === 'Z') continue;
    if (Number(f[2]) === root) { pids.push(pid); continue; }
    if (marker === undefined || since === undefined || !(Number(f[19]) >= since)) continue;
    let owner: number;
    try {
      owner = Number(/^Uid:\s+(\d+)/m.exec(read(`/proc/${pid}/status`).toString('utf8'))?.[1]);
    } catch (err) {
      if (!endedDuringRead(err)) reason ??= 'some processes could not be inspected';
      continue;
    }
    if (owner !== uid) continue;
    let block: Buffer;
    try {
      block = read(`/proc/${pid}/environ`);
    } catch (err) {
      if (!endedDuringRead(err)) reason ??= 'some processes of this user could not be inspected';
      continue;
    }
    if (envHasMarker(block, DEV_SERVER_MARKER, marker)) pids.push(pid);
  }
  return reason === undefined ? { pids, complete: true } : { pids, complete: false, reason };
}

/** How the server's port is found and its owner checked (the real functions; frozen). */
export const devToolDeps = Object.freeze({ listeners: listListeners, processTree, killTree, terminate, processState, relatedProcesses });
/** What startServer and stopServer use: devToolDeps, unless a test replaced a part. */
const activeDeps: {
  listeners: typeof listListeners; processTree: typeof processTree; killTree: typeof killTree; terminate: typeof terminate;
  processState: typeof processState; relatedProcesses: typeof relatedProcesses;
} = { ...devToolDeps };

/** The repository's tests folder: a test is a program started from a file in it. */
const TESTS_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'tests');
function startedFromTests(): boolean {
  const entry = process.argv[1];
  if (!entry) return false;
  try { return isPathInside(realPathOf(TESTS_DIR), realPathOf(path.resolve(entry))); } catch { return false; }
}

/**
 * Replaces lookups for a test and returns the function that puts them back.
 * Refused unless both hold: JARVIS_TEST_DEPS=1, and the program was started
 * from a file in the repository's tests folder. JARVIS itself starts from
 * jarvis.ts, so setting the variable (in .env, say) enables nothing there.
 */
export function replaceDevToolDeps(parts: Partial<typeof activeDeps>): () => void {
  if (process.env['JARVIS_TEST_DEPS'] !== '1' || !startedFromTests()) {
    throw new Error('The dev tool\'s lookups can be replaced only by a test started from the tests folder with JARVIS_TEST_DEPS=1.');
  }
  const saved = { ...activeDeps };
  Object.assign(activeDeps, parts);
  return () => { Object.assign(activeDeps, saved); };
}

async function startServer(project: string, script: string, portArg: unknown, signal?: AbortSignal): Promise<Record<string, unknown>> {
  const requested = Number.isInteger(portArg) && (portArg as number) > 0 && (portArg as number) < 65536 ? (portArg as number) : undefined;
  if (requested && await portOpen(requested)) throw new NotDone(`Port ${requested} is already in use.`);
  const watched = devPorts();
  // Every port listening before the start (2026-12-15): none of them is the new server's.
  const listeningBefore = await activeDeps.listeners(signal);
  const before = new Set<number>(listeningBefore ? listeningBefore.keys() : []);
  for (const p of watched) if (!signal?.aborted && !before.has(p) && await portOpen(p)) before.add(p);
  // Cancelled before anything started (2026-12-17 review): nothing is started.
  if (signal?.aborted) throw new NotDone("JARVIS's time for this step ran out before the server was started; nothing was started.");
  const { file, args } = scriptCommand(project, script);
  const marker = randomBytes(16).toString('hex');
  // Detached only off Windows, where the process group is what killTree
  // stops. On Windows a detached `cmd /c npm run …` gets no console of its
  // own, and the server it starts wrote nowhere JARVIS could read: Windows CI
  // showed 0 output lines while the server ran, so a crash could not be
  // explained. killTree uses `taskkill /T` there (as system/processRunner.ts).
  // A Ctrl+C in JARVIS's console now also reaches these servers on Windows.
  const child = spawn(file, args, {
    cwd: project, detached: process.platform !== 'win32', windowsHide: true, shell: false, stdio: ['ignore', 'pipe', 'pipe'],
    // Only start_server children get the marker; "run" (tests, builds) does not.
    env: childEnv({ ...(requested ? { PORT: String(requested) } : {}), BROWSER: 'none', FORCE_COLOR: '0', [DEV_SERVER_MARKER]: marker }),
  });
  if (!child.pid) throw new NotDone('The server process did not start.');
  let markClosed!: () => void;
  const closed = new Promise<void>((r) => { markClosed = r; });
  let startTicks: number | undefined;
  if (process.platform === 'linux') {
    try { startTicks = Number(statFields(fs.readFileSync(`/proc/${child.pid}/stat`, 'utf8'))[19]); } catch { startTicks = undefined; }
  }
  const server: Server = { pid: child.pid, project, script, startedAt: new Date().toISOString(), child, output: [], closed, marker, ...(Number.isFinite(startTicks) ? { startTicks } : {}) };
  started.set(server.pid, server);
  const keep = (data: Buffer) => {
    server.output.push(...data.toString().split(/\r?\n/).filter((l) => l.trim()));
    if (server.output.length > 200) server.output.splice(0, server.output.length - 200);
  };
  child.stdout?.on('data', keep);
  child.stderr?.on('data', keep);
  let exitCode: number | null | undefined;
  // How it ended is kept for the diagnosis; the last lines again on 'close',
  // when the output written just before the exit has arrived.
  const noteExit = (code: number | null, signal: NodeJS.Signals | null) => {
    const entry = server.port !== undefined ? known.get(server.port) : undefined;
    if (!entry || entry.pid !== server.pid) return;
    entry.exit ??= { code, signal, at: new Date().toISOString(), by: server.stopping ? 'jarvis' : 'itself' };
    entry.lastLines = lastLines(server.output);
  };
  child.on('exit', (code, signal) => { exitCode = code; servers.delete(server.pid); noteExit(code, signal); });
  child.on('close', (code, signal) => { noteExit(code, signal); markClosed(); });
  servers.set(server.pid, server);

  const deadline = Date.now() + SERVER_START_MS;
  let port: number | undefined;
  /** The process that holds the port, when the system says; null: it could not be read. */
  let owner: number | null | undefined;
  /** Ports the output named that answered before the start, and new ones another process holds. */
  const usedBefore = new Set<number>();
  const othersHold = new Map<number, number>();
  /** The system reports which processes hold ports (some holder is known). */
  const ownersReported = (m: Listeners) => [...m.values()].some((h) => h.length > 0);
  // The call's time budget (core/toolExecutionSandbox.ts) can end before
  // SERVER_START_MS: the loop then stops, so the result is a clean failure.
  while (Date.now() < deadline && !signal?.aborted && exitCode === undefined && port === undefined) {
    await sleep(250);
    const mentioned = [...server.output.join('\n').matchAll(URL_PORT)].map((m) => Number(m[1]));
    const candidates = [...new Set([...(requested ? [requested] : []), ...mentioned, ...watched])];
    // After every wait the signal is looked at again (2026-12-17 review): a
    // lookup the cancel ended (netstat or PowerShell stopped by the signal on
    // Windows) returns nothing, which is not "the system cannot say", and a
    // start confirmed after the cancel is not reported either.
    for (const candidate of candidates) {
      if (signal?.aborted) break;
      if (before.has(candidate)) { if (mentioned.includes(candidate)) usedBefore.add(candidate); continue; }
      const open = await portOpen(candidate);
      if (signal?.aborted) break;
      if (!open) continue;
      let now = await activeDeps.listeners(signal);
      if (signal?.aborted) break;
      // The system cannot say who holds ports: the start can only be unverifiable.
      if (!now || !ownersReported(now)) { port = candidate; owner = null; break; }
      let holders = now.get(candidate) ?? [];
      if (!holders.length) {
        // Listed with no owner: its socket may have closed between the two
        // reads (2026-12-16). Never accepted as it is: looked at again.
        const still = await portOpen(candidate);
        if (signal?.aborted) break;
        if (!still) continue;
        now = await activeDeps.listeners(signal);
        if (signal?.aborted) break;
        holders = now?.get(candidate) ?? [];
        if (!holders.length) continue;
      }
      const tree = await activeDeps.processTree(server.pid, signal);
      if (signal?.aborted) break;
      if (!tree) { port = candidate; owner = null; break; }
      const mine = holders.find((h) => tree.has(h));
      if (mine !== undefined) { port = candidate; owner = mine; break; }
      othersHold.set(candidate, holders[0]!);
    }
  }
  const did = `started "${script}" in ${path.basename(project)} (process ${server.pid})`;
  if (exitCode !== undefined) {
    return { project, script, pid: server.pid, did, output: tail(server.output.join('\n')), check: failed(`the server stopped at once (exit code ${exitCode})`) };
  }
  const http = port !== undefined && !signal?.aborted ? await httpInfo(port) : undefined;
  // Cancelled before the start was confirmed and reported: stopped, never reported as started.
  if (signal?.aborted) port = undefined;
  if (port === undefined) {
    const stop = await stopAndWait(server, signal);
    const stopped = stop.rootEnded && stop.survivors.length === 0;
    servers.delete(server.pid);
    const why = [
      ...(signal?.aborted ? [`JARVIS's time for this step ran out after ${Math.round((Date.now() - (deadline - SERVER_START_MS)) / 1000)} s`] : []),
      ...[...usedBefore].map((p) => `port ${p}, which it named, was already in use before the start`),
      ...[...othersHold].map(([p, pid]) => `port ${p} answers, but process ${pid} holds it, not the started server`),
    ];
    return { project, script, pid: server.pid, did, output: tail(server.output.join('\n')),
      check: failed(`no port of its own answered${signal?.aborted ? '' : ` within ${SERVER_START_MS / 1000} seconds`}${why.length ? ` (${why.join('; ')})` : ''}; ${stopped ? `JARVIS stopped it (process ${server.pid})` : `JARVIS could not stop process${stop.survivors.length === 1 ? '' : 'es'} ${(stop.survivors.length ? stop.survivors : [server.pid]).join(', ')}`}`) };
  }
  server.port = port;
  known.set(port, { project, script, pid: server.pid, lastLines: [] });
  const answers = `port ${port} answers${http ? ` (HTTP ${http.status})` : ''}`;
  return {
    project, script, pid: server.pid, port, did,
    check: owner
      ? verified(`it answers on port ${port}${http ? ` (HTTP ${http.status})` : ''}, held by process ${owner}, started for this server`)
      : unverifiable(`${answers} since the start, but JARVIS could not tell which process holds it`),
  };
}

/** What the process-tree check found, in words (a stop's third fact). */
function treeFinding(stop: StopOutcome): string {
  if (!stop.treeRead) return 'process tree: JARVIS could not check its child processes';
  if (stop.unknown.length) return `process tree: JARVIS could not check process${stop.unknown.length === 1 ? '' : 'es'} ${stop.unknown.join(', ')}`;
  if (!stop.related.complete) return `process tree not fully checked: ${stop.related.reason ?? 'some processes could not be inspected'}`;
  return 'process tree fully checked, nothing left running';
}

/**
 * Stops servers JARVIS started (2026-12-17): the servers of a project are
 * stopped together, and `signal` (the call's budget) shortens the remaining
 * steps, so the result is definite instead of "outcome unknown". Each stop
 * reports three facts separately (owner's decision): whether the started
 * process ended, whether its port closed, and whether the whole process tree
 * was verified. Verified only when all three hold for every server; where
 * processes that detached themselves cannot be ruled out (Windows, macOS, an
 * incomplete search on Linux), a stop that worked is unverifiable.
 */
async function stopServer(pidArg: unknown, projectArg: unknown, signal?: AbortSignal): Promise<Record<string, unknown>> {
  let pids: number[];
  if (typeof pidArg === 'number') {
    if (!isJarvisServer(pidArg)) throw new NotDone(`JARVIS stops only servers it started; process ${pidArg} is not one of them.`);
    pids = [pidArg];
  } else {
    const project = needProject(projectArg);
    pids = jarvisServersIn(project);
    if (!pids.length) throw new NotDone(`JARVIS started no server in ${project}.`);
  }
  const outcomes = await Promise.all(pids.map(async (pid) => {
    const server = (servers.get(pid) ?? started.get(pid))!;
    server.stopping = true;
    const stop = await stopAndWait(server, signal);
    const stopped = stop.rootEnded && stop.survivors.length === 0;
    const portClosed = server.port ? await portClosedWithin(server.port, stopped ? portCloseMs() : 0, signal) : true;
    if (stopped) servers.delete(pid);
    const treeVerified = stopped && stop.treeRead && stop.unknown.length === 0 && stop.related.complete;
    const running = stop.survivors.length
      ? ` (process${stop.survivors.length === 1 ? '' : 'es'} ${stop.survivors.join(', ')}${stop.denied.length ? `; JARVIS may not stop ${stop.denied.length === 1 ? `process ${stop.denied[0]}` : `processes ${stop.denied.join(', ')}`}` : ''})`
      : '';
    const text = `process ${pid}${server.port ? ` (port ${server.port})` : ''}: ${stopped ? 'stopped' : `still running${running}`}${server.port ? `, port ${portClosed ? 'closed' : 'still open'}` : ''}`
      + ` (root process ${stop.rootEnded ? 'ended' : 'still running'}; ${treeFinding(stop)}${stop.timedOut ? "; JARVIS's time for this step ran out during the stop" : ''})`;
    return { pid, port: server.port, stopped, portClosed, treeVerified, stop, text };
  }));
  const results = outcomes.map((o) => o.text).join('; ');
  const allDone = outcomes.every((o) => o.stopped && o.portClosed);
  return {
    stopped: pids, did: `stopped ${pids.length} server${pids.length === 1 ? '' : 's'}`,
    stops: outcomes.map((o) => ({ pid: o.pid, ...(o.port ? { port: o.port } : {}), rootEnded: o.stop.rootEnded, portClosed: o.portClosed, treeVerified: o.treeVerified, stillRunning: o.stop.survivors })),
    check: !allDone ? failed(results) : outcomes.every((o) => o.treeVerified) ? verified(results) : unverifiable(results),
  };
}

async function listServers(): Promise<Record<string, unknown>> {
  await settleServerExits();
  return {
    servers: await Promise.all([...servers.values()].map(async (s) => ({
      pid: s.pid, project: s.project, script: s.script, port: s.port, startedAt: s.startedAt,
      running: alive(s.pid), answering: s.port ? await portOpen(s.port) : false,
    }))),
    // Servers JARVIS started that have stopped since: how, and their last lines.
    stopped: knownServers().filter((k) => !k.running).map(({ running: _running, ...k }) => k),
  };
}

// ── The tool ─────────────────────────────────────────────────────────────────

export const DEV_ACTIONS = ['scripts', 'run', 'start_server', 'stop_server', 'servers'] as const;

const ownCheck: Verifier = async (_args, output) => {
  try {
    const parsed = JSON.parse(output) as { check?: Check };
    if (parsed.check) return parsed.check;
  } catch {
    // not a report
  }
  return { status: 'unverifiable', evidence: 'reading changes nothing' };
};

export const devTool: AgentTool = {
  name: 'dev',
  description:
    'Use for a project in the project folders: scripts (lists package.json scripts), run (script: test, build, lint, ' +
    'typecheck or check — reports the exit code and the last output lines), start_server (script: dev, start, serve or ' +
    'preview; optional port — JARVIS confirms it answers), stop_server (pid, or project: only servers JARVIS started), ' +
    'servers (lists them). project: the folder (default: the first project folder).',
  riskLevel: 'medium',
  inputSchema: {
    action: { type: 'string', description: DEV_ACTIONS.join(', '), required: true, enum: [...DEV_ACTIONS] },
    project: { type: 'string', description: 'The project folder.', required: false },
    script: { type: 'string', description: 'run / start_server: the package.json script.', required: false },
    port: { type: 'number', description: 'start_server: the port to ask for (PORT).', required: false },
    pid: { type: 'number', description: 'stop_server: the process JARVIS started.', required: false },
  },
  fallbacks: [],
  verify: ownCheck,
  async execute(args, signal) {
    const action = typeof args['action'] === 'string' ? args['action'].toLowerCase() : '';
    try {
      let body: Record<string, unknown>;
      switch (action) {
        case 'scripts': body = scripts(needProject(args['project'])); break;
        case 'run': {
          const project = needProject(args['project']);
          const problem = scriptProblem(project, args['script'], 'run');
          if (problem) throw new NotDone(problem);
          // Reached only after the registry's checks (and the owner's yes, where asked).
          ranThisSession.add(scriptKey(project, String(args['script']).trim()));
          body = await runScript(project, String(args['script']).trim());
          break;
        }
        case 'start_server': {
          const project = needProject(args['project']);
          const script = typeof args['script'] === 'string' && args['script'].trim() ? args['script'].trim() : 'dev';
          const problem = scriptProblem(project, script, 'server');
          if (problem) throw new NotDone(problem);
          ranThisSession.add(scriptKey(project, script));
          body = await startServer(project, script, args['port'], signal);
          break;
        }
        case 'stop_server': body = await stopServer(args['pid'], args['project'], signal); break;
        case 'servers': body = await listServers(); break;
        default: throw new NotDone(`Unknown dev action "${action}".`);
      }
      return JSON.stringify({ success: true, action, ...body }, null, 2);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      return JSON.stringify({ success: false, action, error: err instanceof NotDone ? message : `dev ${action} failed: ${message}` }, null, 2);
    }
  },
};
