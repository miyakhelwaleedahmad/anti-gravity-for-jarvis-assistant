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
 * reports three facts: root process ended, port closed, and the server's
 * processes. Owner's decision, 2026-12-18 (replacing "verified on Linux"): a
 * stop reports three levels (one process, every tracked process, the whole
 * workload); the last needs containment. Since 2026-12-22 a server runs in a
 * Windows job (system/processContainer.ts) and a stop can show it; where there
 * is no job, a stop that worked is unverifiable. A cancelled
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
import { containmentPolicy, NotContained, startContained, type ServerContainer } from '../system/processContainer.js';
import { windowsJobs } from '../system/windowsJob.js';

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
  /** When the system says it was created (Linux: start ticks read at the spawn; Windows: FILETIME from a table read while Node held it). */
  created?: Start;
  /** Windows: the last time (FILETIME) a process table showed it running: the end of its known lifetime once it exited. */
  aliveAt?: Start;
  /**
   * When Node saw it exit (FILETIME, step 6, 2026-12-19). Node holds its handle until then, so Windows gives
   * its id to no other process before: a process naming it as parent and made before then was made by it.
   */
  exitedAt?: Start;
  /** The job that holds it and everything it starts. */
  container?: ServerContainer;
  /** Why it has none. */
  uncontained?: string;
}

/** A time in ms since 1970 as a Windows FILETIME (100 ns since 1601), as decimal digits (step 6). */
export function filetimeFromMs(ms: number): string {
  return ((BigInt(Math.floor(ms)) + 11644473600000n) * 10000n).toString();
}

/** Windows: the end of the started process's known lifetime: the later of the last table that showed it and Node seeing it exit (step 6). */
export function windowsRootAliveAt(s: { aliveAt?: Start; exitedAt?: Start }): Start | undefined {
  if (s.aliveAt === undefined) return s.exitedAt;
  if (s.exitedAt === undefined) return s.aliveAt;
  return startCmp(s.exitedAt, s.aliveAt) > 0 ? s.exitedAt : s.aliveAt;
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
 * How long JARVIS still waits for a tool once its time ran out: the rule of core/toolExecutionSandbox.ts
 * (protected, not exported). tests/devStopDeadlineTest.ts fails when the two differ.
 */
export function stopGraceMs(): number {
  const v = Number(process.env['JARVIS_TOOL_STOP_GRACE_MS']);
  return Number.isFinite(v) && v >= 0 ? v : 5_000;
}

/** Kept free at the end of the grace to put the result together. */
const RESULT_MS = 300;
/** One look at a port (perception/devProbe.ts, portOpen). */
const PROBE_MS = 300;
/** Kept free after the forced stop to see the processes end. */
const CONFIRM_MS = 500;
/**
 * What the forced stop may always take, also when the grace is shorter: without it a server's processes are left
 * running. On Windows it is a PowerShell run; elsewhere one request to the pidfd helper.
 */
const forceMs = () => (process.platform === 'win32' ? 1_500 : 500);

/** The one deadline of a call: unknown while its budget runs (it pauses while the owner answers), fixed when its signal aborts. */
interface CallClock { deadline(): number | undefined }
const callClocks = new WeakMap<AbortSignal, CallClock>();
/** The clock of a call's signal. Made when the call starts, so the moment it aborts is known to every step. */
function clockOf(signal: AbortSignal | undefined): CallClock {
  if (!signal) return { deadline: () => undefined };
  const had = callClocks.get(signal);
  if (had) return had;
  let at: number | undefined;
  const mark = () => { at ??= performance.now() + stopGraceMs() - RESULT_MS; };
  if (signal.aborted) mark(); else signal.addEventListener('abort', mark, { once: true });
  const clock: CallClock = { deadline: () => { if (signal.aborted) mark(); return at; } };
  callClocks.set(signal, clock);
  return clock;
}

/** How long each kind of read took here lately (ms), to see whether another one still fits. */
const lately = new Map<string, number[]>();
function tookLately(what: string): number | undefined {
  const all = [...(lately.get(what) ?? [])].sort((a, b) => a - b);
  return all.length ? all[Math.floor(all.length / 2)] : undefined;
}
const tookNow = (what: string, ms: number) => { lately.set(what, [...(lately.get(what) ?? []), Math.round(ms)].slice(-5)); };
const FORCED_STOP = 'forced stop';
const PROCESS_LIST = 'process list';

/**
 * The time one stop has (2026-12-22): every step takes its limit from the call's one deadline, less `keep`,
 * what must stay free for the steps after it. Before, each step had its own limit after the deadline, about
 * 6.3 s together against a grace of 5 s (or the 2 s of a test): on the owner's PC the result came too late.
 */
class StopTime {
  keep = 0;
  /** Each step with its time, for the report ("process list: 2160 ms"). */
  readonly steps: string[] = [];
  private readonly clock: CallClock;
  constructor(private readonly signal?: AbortSignal) { this.clock = clockOf(signal); this.search(); }
  /** Before the forced stop: leave it the time it takes here. */
  search(): void {
    this.keep = Math.max(forceMs(), tookLately(FORCED_STOP) ?? 0) + CONFIRM_MS + PROBE_MS;
  }
  /** What a step that may take `cap` ms may take now. */
  limit(cap: number): number {
    const end = this.clock.deadline();
    return end === undefined ? cap : Math.max(0, Math.min(cap, end - this.keep - performance.now()));
  }
  /** The call's time ran out and nothing is left for a step. */
  spent(): boolean { return this.limit(1) === 0; }
  /** Whether a read that takes what it took here lately can still end in time. */
  fits(what: string): boolean { const ms = tookLately(what); return ms === undefined ? !this.spent() : this.limit(ms) >= ms; }
  /** Waits until `done()` holds, at most `cap` ms and never past the deadline. True when it held. */
  async waitFor(done: () => boolean | Promise<boolean>, cap: number): Promise<boolean> {
    const t0 = performance.now();
    for (;;) {
      if (await done()) return true;
      const left = Math.min(cap - (performance.now() - t0), this.limit(cap));
      if (left <= 0) return done();
      await sleep(Math.min(100, left));
    }
  }
  /** Runs `fn` with a signal that aborts at its limit, but not before `floor` ms; undefined when it did not end by then. */
  async within<T>(cap: number, fn: (s: AbortSignal) => Promise<T>, floor = 0): Promise<T | undefined> {
    const ac = new AbortController();
    const t0 = performance.now();
    let timer: NodeJS.Timeout | undefined;
    const arm = () => {
      clearTimeout(timer);
      const left = Math.min(cap - (performance.now() - t0), Math.max(floor - (performance.now() - t0), this.limit(cap)));
      timer = setTimeout(() => ac.abort(), Math.max(0, left));
    };
    this.signal?.addEventListener('abort', arm, { once: true });
    arm();
    const cut = new Promise<undefined>((resolve) => { ac.signal.addEventListener('abort', () => setTimeout(() => resolve(undefined), 0), { once: true }); });
    try {
      const work = fn(ac.signal);
      work.catch(() => undefined); // it may end after it was cut off
      return await Promise.race([work, cut]);
    } finally {
      clearTimeout(timer);
      this.signal?.removeEventListener('abort', arm);
    }
  }
  /** within(), noted in the report with its time. */
  async step<T>(what: string, cap: number, fn: (s: AbortSignal) => Promise<T>, floor = 0): Promise<T | undefined> {
    const t0 = performance.now();
    let ended = false;
    const got = await this.within(cap, async (s) => { const v = await fn(s); ended = !s.aborted; return v; }, floor);
    const ms = Math.round(performance.now() - t0);
    if (ended && got !== undefined) tookNow(what, ms);
    this.steps.push(`${what}: ${ms} ms${ended ? (got === undefined ? ', failed' : '') : ', cut off'}`);
    return got;
  }
  skip(what: string): void { this.steps.push(`${what}: not started, no time left for it`); }
}

/** How long the first kill may take (JARVIS_DEV_KILL_MS); after that each process is stopped directly. */
function killMs(): number {
  const ms = Number(process.env['JARVIS_DEV_KILL_MS'] ?? '3000');
  return Number.isFinite(ms) && ms > 0 ? ms : 3000;
}

/**
 * The first kill: the started process only, through what JARVIS holds
 * (2026-12-17). Off Windows its process group (SIGTERM), and on Windows the
 * process itself through Node's handle (TerminateProcess); both only while
 * Node has not seen it exit, since until then no other process can have its
 * id. No taskkill: `/T` follows parent ids, which Windows never updates, so
 * it could stop an older process that names a reused id as its parent; and a
 * bare id may belong to another program once the started one exited (a
 * Windows CI runner was lost during the first run of these tests there).
 */
function killTree(pid: number): Promise<void> {
  const server = started.get(pid);
  if (!server || exited(server)) return Promise.resolve();
  if (process.platform !== 'win32') {
    try { process.kill(-pid, 'SIGTERM'); } catch { server.child.kill('SIGTERM'); }
  } else {
    server.child.kill();
  }
  return Promise.resolve();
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

/** True once nothing answers on the port; false if it still does after `ms`, or when the stop's time is over. Looks at least once. */
function portClosedWithin(port: number, ms: number, time: StopTime): Promise<boolean> {
  time.keep = PROBE_MS;
  return time.waitFor(async () => !(await portOpen(port)), ms);
}

/**
 * When a process started, as the system says it (review, 2026-12-18): Linux
 * clock ticks since boot (from /proc); Windows the full creation FILETIME (100 ns
 * since 1601) as decimal digits, since it does not fit a JS number exactly.
 */
export type Start = number | string;
/** A process as JARVIS recorded it: its id, when it started, its parent (Windows), and (Linux) the key of the pidfd held for it. */
export interface ProcessRecord { pid: number; start?: Start; ppid?: number; key?: string }
/** A process to stop: a recorded one, or (`root`) the started process itself, stopped only through Node's handle. */
export interface KillTarget extends ProcessRecord { root?: boolean }
/**
 * What happened to each: stopped (it exited), signalled (killed, exit not yet
 * seen), gone (it had already exited), reused (its id now names another
 * process: not touched), denied (JARVIS may not stop it), unverified (its
 * identity could not be proved through a handle: not touched), unknown (the
 * attempt failed in an unexpected way).
 */
/**
 * How a stop through a handle went. `mismatch` (Windows, step 2, 2026-12-19): the handle's process has the
 * recorded creation time but another parent, so it is that process but its ownership is not shown; it is
 * not stopped, and never counted as ended.
 */
export type KillOutcome = 'stopped' | 'signalled' | 'gone' | 'reused' | 'mismatch' | 'denied' | 'unverified' | 'unknown';
const KILL_OUTCOMES: readonly KillOutcome[] = ['stopped', 'signalled', 'gone', 'reused', 'mismatch', 'denied', 'unverified', 'unknown'];

/**
 * Whether two readings name the same start time: exactly equal, both known
 * (review, 2026-12-18: a ±1 ms tolerance could take a later process for an
 * earlier one; an unknown time is never the same process).
 */
export function sameStart(a?: Start, b?: Start): boolean {
  return a !== undefined && b !== undefined && String(a) === String(b);
}
const asBig = (x: Start) => BigInt(typeof x === 'number' ? Math.trunc(x) : x);
/** Order of two start times of the same kind (both known): negative, zero or positive. */
function startCmp(a: Start, b: Start): number {
  const x = asBig(a);
  const y = asBig(b);
  return x < y ? -1 : x > y ? 1 : 0;
}

/**
 * Linux (review, 2026-12-18): a helper holds a pidfd for each process found to
 * belong to a server, from the moment it is found until the stop ends. "bind"
 * opens the pidfd first, then reads the start ticks for that id, then checks
 * the pidfd's process has not exited: while it runs no other process can have
 * its id, so the ticks read are that process's, and they must equal the
 * record. "kill" and "alive" act only through the held pidfds: an id is never
 * opened again, so a later process with the same id and even the same clock
 * tick is never touched. Needs Linux 5.3 and Python 3.9 or newer.
 */
const LINUX_BINDER = [
  'import json, os, select, signal, sys',
  'try:',
  '    import resource',
  '    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)',
  '    resource.setrlimit(resource.RLIMIT_NOFILE, (hard, hard))',
  'except Exception:',
  '    pass',
  'held = {}',
  'def stat(pid):',
  '    try:',
  '        with open("/proc/%d/stat" % pid, "rb") as f:',
  '            s = f.read()',
  '    except OSError:',
  '        return None',
  '    fl = s[s.rindex(b")") + 2:].split()',
  '    return fl[0], int(fl[19]), int(fl[1]), int(fl[2])',
  'def ended(fd):',
  '    return bool(select.select([fd], [], [], 0)[0])',
  // The exact marker entry in a process's environment: read into one buffer, searched as bytes,
  // the buffer zeroed after; nothing of it kept or written out (the owner's conditions, 2026-12-17).
  'ENV_MAX = 4 * 1024 * 1024',
  'def has_marker(pid, needle):',
  '    try:',
  '        efd = os.open("/proc/%d/environ" % pid, os.O_RDONLY)',
  '    except OSError:',
  '        return False',
  '    buf = bytearray(ENV_MAX)',
  '    view = memoryview(buf)',
  '    n = 0',
  '    try:',
  '        while n < ENV_MAX:',
  '            k = os.readv(efd, [view[n:]])',
  '            if k <= 0:',
  '                break',
  '            n += k',
  '        if n >= ENV_MAX:',
  '            return False',
  '        z = b"\\0"',
  '        return buf.startswith(needle + z) or buf.find(z + needle + z, 0, n) >= 0',
  '    except OSError:',
  '        return False',
  '    finally:',
  '        os.close(efd)',
  '        view.release()',
  '        buf[:n] = bytes(n)',
  'def attributed(pid, st, checks):',
  '    if "ppid" in checks and st[2] == checks["ppid"]:',
  '        return True',
  '    if "pgid" in checks and st[3] == checks["pgid"]:',
  '        return True',
  '    if "marker" in checks:',
  '        return has_marker(pid, ("%s=%s" % (checks["marker"][0], checks["marker"][1])).encode())',
  '    return False',
  'while True:',
  '    line = sys.stdin.readline()',
  '    if not line:',
  '        break',
  '    req = json.loads(line)',
  '    op = req.get("op")',
  '    out = {}',
  '    if op == "probe":',
  '        try:',
  '            fd = os.pidfd_open(os.getpid()); os.close(fd)',
  '            out["pidfd"] = hasattr(signal, "pidfd_send_signal")',
  '        except Exception:',
  '            out["pidfd"] = False',
  '    elif op == "bind":',
  '        for item in req["procs"]:',
  '            pid, start = item[0], item[1]',
  '            checks = item[2] if len(item) > 2 else None',
  '            key = "%d:%d" % (pid, start)',
  '            if key in held:',
  '                out[key] = "bound"; continue',
  '            try:',
  '                fd = os.pidfd_open(pid)',
  '            except ProcessLookupError:',
  '                out[key] = "gone"; continue',
  '            except Exception:',
  '                out[key] = "unverified"; continue',
  '            st = stat(pid)',
  '            if st is None or st[0] == b"Z" or ended(fd):',
  '                os.close(fd); out[key] = "gone"; continue',
  '            if st[1] != start:',
  '                os.close(fd); out[key] = "reused"; continue',
  // Step 5 (2026-12-19): at least one reason it was taken must still hold for the pinned process,
  // read while it still runs (checked again after the reads), so a later owner of its id is never bound.
  '            if checks:',
  '                ok = attributed(pid, st, checks)',
  '                if ended(fd):',
  '                    os.close(fd); out[key] = "gone"; continue',
  '                if not ok:',
  '                    os.close(fd); out[key] = "unattributed"; continue',
  '            held[key] = fd; out[key] = "bound"',
  '    elif op == "kill":',
  '        for key in req["keys"]:',
  '            fd = held.get(key)',
  '            if fd is None:',
  '                out[key] = "unverified"; continue',
  '            if ended(fd):',
  '                out[key] = "gone"; continue',
  '            try:',
  '                signal.pidfd_send_signal(fd, signal.SIGKILL); out[key] = "signalled"',
  '            except ProcessLookupError:',
  '                out[key] = "gone"',
  '            except PermissionError:',
  '                out[key] = "denied"',
  '            except Exception:',
  '                out[key] = "unknown"',
  '    elif op == "alive":',
  '        for key in req["keys"]:',
  '            fd = held.get(key)',
  '            if fd is not None:',
  '                out[key] = not ended(fd)',
  '    elif op == "close":',
  '        break',
  '    sys.stdout.write(json.dumps(out) + "\\n")',
  '    sys.stdout.flush()',
].join('\n');

/** Why a process was taken as the server's, to be re-checked on the pinned process (step 5, 2026-12-19). */
export interface BindChecks { ppid?: number; pgid?: number; marker?: [string, string] }
export type BindOutcome = 'bound' | 'gone' | 'reused' | 'unattributed' | 'unverified';
/** Pidfds held for one stop (Linux): the only way a recorded process other than the started one is stopped there. */
export interface ProcessBinder {
  /**
   * Holds a pidfd for each process now running with that id and those start ticks; key "pid:start". With
   * `checks` (step 5), only if, once held, its parent, its process group or the server's marker in its
   * environment is still as recorded (any one): otherwise "unattributed", not held.
   */
  bind(procs: Array<{ pid: number; start: number; checks?: BindChecks }>): Promise<Map<string, BindOutcome>>;
  /** SIGKILL through held pidfds only. */
  kill(keys: string[]): Promise<Map<string, KillOutcome>>;
  /** Whether each held pidfd's process still runs (absent: not held). */
  alive(keys: string[]): Promise<Map<string, boolean>>;
  close(): void;
}

/**
 * Starts the pidfd helper (Linux, python3); undefined where it cannot run, and then nothing is stopped by its id.
 * Each request waits at most LIST_MS and never past the stop's deadline (`time`; step 4, 2026-12-19): a helper that
 * stops answering never holds a stop past its grace.
 */
export async function openProcessBinder(time: StopTime = new StopTime()): Promise<ProcessBinder | undefined> {
  if (process.platform !== 'linux') return undefined;
  let child: ChildProcess;
  try {
    child = spawn('python3', ['-I', '-c', LINUX_BINDER], { stdio: ['pipe', 'pipe', 'ignore'], env: childEnv(), windowsHide: true });
  } catch {
    return undefined;
  }
  let broken = false;
  let buffer = '';
  const waiting: Array<(line: string | undefined) => void> = [];
  const fail = () => { broken = true; while (waiting.length) waiting.shift()!(undefined); };
  child.on('error', fail);
  child.on('exit', fail);
  child.stdin?.on('error', () => { /* a closed helper: reported by the next request */ });
  child.stdout?.setEncoding('utf8');
  child.stdout?.on('data', (d: string) => {
    buffer += d;
    for (let i = buffer.indexOf('\n'); i >= 0; i = buffer.indexOf('\n')) {
      const line = buffer.slice(0, i);
      buffer = buffer.slice(i + 1);
      waiting.shift()?.(line);
    }
  });
  const ask = async (request: object): Promise<Record<string, unknown> | undefined> => {
    if (broken) return undefined;
    let answered = false;
    // A helper that works answers in a few ms: it gets HELPER_MS also when the stop's time is over.
    const line = await time.within(LIST_MS, () => new Promise<string | undefined>((resolve) => {
      waiting.push((l) => { answered = true; resolve(l); });
      child.stdin?.write(`${JSON.stringify(request)}\n`);
    }), HELPER_MS);
    if (!answered) { fail(); child.kill('SIGKILL'); }
    try { return line === undefined ? undefined : JSON.parse(line) as Record<string, unknown>; } catch { return undefined; }
  };
  const close = () => {
    if (!broken) { try { child.stdin?.end(`${JSON.stringify({ op: 'close' })}\n`); } catch { /* gone */ } }
    // Through Node's handle on the helper, if it has not left by itself.
    setTimeout(() => { if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL'); }, 2_000).unref();
  };
  const probe = await ask({ op: 'probe' });
  if (probe?.['pidfd'] !== true) { close(); return undefined; }
  return {
    async bind(procs) {
      const out = new Map<string, BindOutcome>();
      const valid = procs.filter((p) => Number.isInteger(p.pid) && Number.isInteger(p.start));
      for (const p of valid) out.set(`${p.pid}:${p.start}`, 'unverified');
      if (!valid.length) return out;
      const answer = await ask({ op: 'bind', procs: valid.map((p) => (p.checks && Object.keys(p.checks).length ? [p.pid, p.start, p.checks] : [p.pid, p.start])) });
      for (const [key, o] of Object.entries(answer ?? {})) if (o === 'bound' || o === 'gone' || o === 'reused' || o === 'unattributed') out.set(key, o);
      return out;
    },
    async kill(keys) {
      const out = new Map<string, KillOutcome>(keys.map((k) => [k, 'unverified']));
      if (!keys.length) return out;
      const answer = await ask({ op: 'kill', keys });
      for (const [key, o] of Object.entries(answer ?? {})) out.set(key, (KILL_OUTCOMES as readonly string[]).includes(String(o)) ? o as KillOutcome : 'unknown');
      return out;
    },
    async alive(keys) {
      const out = new Map<string, boolean>();
      if (!keys.length) return out;
      const answer = await ask({ op: 'alive', keys });
      for (const [key, o] of Object.entries(answer ?? {})) if (typeof o === 'boolean') out.set(key, o);
      return out;
    },
    close,
  };
}

/**
 * Windows: each recorded process is stopped through one .NET process handle.
 * GetProcessById then .Handle opens it once, and while it is open Windows
 * gives the id to no other process. Through that handle the full creation
 * FILETIME (StartTime.ToFileTimeUtc, 100 ns) must equal the record exactly,
 * and the parent id (read while the handle is held) must equal the record's;
 * only then Kill() and WaitForExit() act through the same handle. A record
 * without a creation time or a parent id is not put into the script; only
 * digits from the record are.
 */
export function win32KillScript(targets: ProcessRecord[]): string {
  const rows = targets
    .filter((t) => Number.isInteger(t.pid) && t.start !== undefined && /^\d+$/.test(String(t.start)) && Number.isInteger(t.ppid))
    .map((t) => `$targets += ,@(${t.pid},'${String(t.start)}',${t.ppid})`);
  return [
    "$ErrorActionPreference = 'Stop'",
    '$targets = @()',
    ...rows,
    '$held = @()',
    'foreach ($t in $targets) {',
    "  $id = [int]$t[0]; $want = [long]$t[1]; $parent = [int]$t[2]; $r = 'unknown'; $p = $null",
    '  try {',
    '    $p = [System.Diagnostics.Process]::GetProcessById($id)',
    '    $null = $p.Handle',
    '    $s = $p.StartTime.ToFileTimeUtc()',
    "    if ($s -ne $want) { $r = 'reused' }",
    '    else {',
    '      $c = Get-CimInstance Win32_Process -Filter "ProcessId = $id"',
    "      if (-not $c -or $p.HasExited) { $r = 'gone' }",
    "      elseif ([int]$c.ParentProcessId -ne $parent) { $r = 'mismatch' }",
    "      else { $p.Kill(); $r = 'signalled'; $held += ,@($id, $p); $p = $null }",
    '    }',
    '  } catch {',
    '    $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }',
    "    if ($e -is [System.ArgumentException] -or $e -is [System.InvalidOperationException]) { $r = 'gone' }",
    "    elseif ($e -is [System.ComponentModel.Win32Exception] -and $e.NativeErrorCode -eq 5) { $r = 'denied' }",
    '  } finally { if ($p) { $p.Dispose() } }',
    "  if ($r -ne 'signalled') { \"$id,$r\" }",
    '}',
    "foreach ($h in $held) { $r = 'signalled'; try { if ($h[1].WaitForExit(2000)) { $r = 'stopped' } } catch {} finally { $h[1].Dispose() }; \"$($h[0]),$r\" }",
  ].join('\n');
}

/** The Windows script's answer, "pid,outcome" per line: anything unexpected is "unknown". */
export function parseKillOutcomes(text: string): Map<number, KillOutcome> {
  const out = new Map<number, KillOutcome>();
  for (const line of text.split(/\r?\n/)) {
    const m = /^\s*(\d+),(\w+)\s*$/.exec(line);
    if (m) out.set(Number(m[1]), (KILL_OUTCOMES as readonly string[]).includes(m[2]!) ? m[2] as KillOutcome : 'unknown');
  }
  return out;
}

/** Windows: recorded processes (creation FILETIME and parent id) stopped through handles; where that cannot run, none is touched. */
async function stopRecordedWindows(targets: ProcessRecord[], signal?: AbortSignal): Promise<Map<number, KillOutcome>> {
  const out = new Map<number, KillOutcome>(targets.map((t) => [t.pid, 'unverified']));
  if (!targets.length) return out;
  // Its own limit (Windows CI, 2026-12-19): with the call's signal itself, a stop after the call's time ran out
  // never ran, and the server's children were left running. It always gets forceMs().
  const time = new StopTime(signal);
  time.keep = PROBE_MS;
  await time.within(LIST_MS + 2_500, async (s) => {
    try {
      const { stdout } = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', win32KillScript(targets)],
        { timeout: LIST_MS + 2_500, signal: s, windowsHide: true, env: childEnv() });
      for (const [pid, o] of parseKillOutcomes(stdout)) out.set(pid, o);
    } catch {
      // PowerShell missing, failed or cut off: what it did not answer for stays "unverified", and the stop says so.
    }
  }, forceMs());
  return out;
}

/**
 * Stops processes (2026-12-17, review 2026-12-18): the started process only
 * through Node's handle (and off Windows its group, both only while Node has
 * not seen it exit); every other one only where its identity is proved through
 * a handle: on Linux a pidfd held since it was found (`binder`, key in the
 * record), on Windows its full creation time and parent id checked on a .NET
 * handle. Anything else is "unverified" and not touched. Never a signal to a
 * bare process id.
 */
async function terminate(targets: KillTarget[], signal?: AbortSignal, binder?: ProcessBinder): Promise<Map<number, KillOutcome>> {
  const out = new Map<number, KillOutcome>();
  const held: KillTarget[] = [];
  const windows: ProcessRecord[] = [];
  for (const t of targets) {
    if (t.root) {
      const server = started.get(t.pid);
      if (!server || exited(server)) { out.set(t.pid, 'gone'); continue; }
      if (process.platform !== 'win32') { try { process.kill(-t.pid, 'SIGKILL'); } catch { /* the group is gone */ } }
      out.set(t.pid, server.child.kill('SIGKILL') ? 'signalled' : 'gone');
    } else if (process.platform === 'linux' && binder && t.key) {
      held.push(t);
    } else if (process.platform === 'win32' && t.start !== undefined && t.ppid !== undefined) {
      windows.push({ pid: t.pid, start: t.start, ppid: t.ppid });
    } else {
      out.set(t.pid, 'unverified');
    }
  }
  if (held.length && binder) {
    const result = await binder.kill(held.map((t) => t.key!));
    for (const t of held) out.set(t.pid, result.get(t.key!) ?? 'unverified');
  }
  for (const [pid, o] of await stopRecordedWindows(windows, signal)) out.set(pid, o);
  return out;
}

/** Linux: a process's start time now (clock ticks since boot); undefined when it is gone or a zombie. */
function procStartTicks(pid: number): number | undefined {
  try {
    const f = statFields(fs.readFileSync(`/proc/${pid}/stat`, 'utf8'));
    return f[0] === 'Z' ? undefined : Number(f[19]);
  } catch {
    return undefined;
  }
}

/**
 * How a stop went, fact by fact (owner's decision, 2026-12-17): whether the
 * started process itself ended; the processes still running (`denied`: of
 * those, the ones JARVIS may not signal); processes whose state could not be
 * read; whether the parent chains could be read; whether processes outside
 * them (the process group, the start marker) could be searched completely;
 * whether the call's time ran out during the stop.
 */
/**
 * How one process's end was confirmed (owner's decision, 2026-12-18): through
 * Node's handle on the started process; a pidfd JARVIS held (Linux); a .NET
 * handle (Windows); a complete process table showing the id gone or held by a
 * later process; or the system saying no running process has that id. A
 * process JARVIS can no longer find in a search is never "confirmed".
 */
export type EndEvidence = 'node-handle' | 'pidfd' | 'win-handle' | 'process-table' | 'process-state';
/**
 * Windows and macOS (step 2, 2026-12-19): one record's state from the system's answer (`st`), the outcome
 * of its own stop through a handle (`o`, kept per process: id and creation time, never per bare id), and
 * the latest process table. "Identified": known to be the recorded process, with the recorded parent.
 * The same creation time with another parent (a torn table read) is that process with its ownership not
 * shown: running, not identified, never "ended".
 */
export function judgeRecordElsewhere(r: ProcessRecord, st: ProcessState, o: KillOutcome | undefined, table: ProcTable | undefined): { state: ProcessState; evidence?: EndEvidence; identified: boolean } {
  const byHandle = o === 'stopped' || o === 'reused';
  if (st === 'denied') return byHandle ? { state: 'gone', evidence: 'win-handle', identified: false } : { state: 'denied', identified: false };
  if (st === 'unknown') return byHandle ? { state: 'gone', evidence: 'win-handle', identified: false } : { state: 'unknown', identified: false };
  if (st === 'gone') return { state: 'gone', evidence: byHandle ? 'win-handle' : 'process-state', identified: false };
  if (byHandle) return { state: 'gone', evidence: 'win-handle', identified: false };
  if (o === 'gone') return { state: 'gone', evidence: 'process-state', identified: false };
  if (o === 'mismatch' || r.start === undefined || !table) return { state: 'running', identified: false };
  const e = table.get(r.pid);
  if (!e || !sameStart(e.start, r.start)) return { state: 'gone', evidence: 'process-table', identified: false };
  return { state: 'running', identified: r.ppid === undefined || e.ppid === r.ppid };
}

/** One process of a stop (the first of the three levels: this process, by its identity). */
export interface ProcessReport {
  pid: number;
  start?: Start;
  role: 'root' | 'tracked';
  terminated: 'confirmed' | 'running' | 'unconfirmed' | 'denied';
  evidence?: EndEvidence;
  /** Why its end is unconfirmed: its state could not be read and no handle could answer, or its identity could not be established. */
  reason?: 'state-unreadable' | 'identity-unconfirmed';
}

interface StopOutcome {
  /** Each process JARVIS tracked for the server, the started one first. */
  processes: ProcessReport[];
  rootEnded: boolean;
  survivors: number[];
  denied: number[];
  unknown: number[];
  /** Not confirmed ended: state unreadable with no handle to ask, or identity not established (never stopped by a bare id). */
  unconfirmed: number[];
  treeRead: boolean;
  related: { complete: boolean; reason?: string };
  timedOut: boolean;
  /** It ran in a job and was stopped through it: whether the job was seen empty, or why it could not be read. */
  job?: { ended: boolean; unreadable?: string };
}

const messageOf = (err: unknown) => (err instanceof Error ? err.message : String(err));

/**
 * Stops a server through its job: one call ends every process in it, and no process list is read. Undefined when
 * Windows refused that call: the job is then closed, which ends its processes too, and the stop goes the way of a
 * server without a job.
 */
async function stopContained(server: Server, box: ServerContainer, signal: AbortSignal | undefined, time: StopTime): Promise<StopOutcome | undefined> {
  time.keep = PROBE_MS;
  const t0 = performance.now();
  try {
    box.terminate();
  } catch (err) {
    box.close();
    delete server.container;
    server.uncontained = `Windows did not stop its job: ${messageOf(err)}`;
    time.steps.push(`job stop: refused (${messageOf(err)})`);
    time.search();
    return undefined;
  }
  let unreadable: string | undefined;
  const ended = await time.waitFor(() => {
    try { unreadable = undefined; return box.ended(); } catch (err) { unreadable = messageOf(err); return true; }
  }, 10_000) && unreadable === undefined;
  // Wait briefly for Node to see it, so its exit is recorded as this stop's.
  if (!exited(server)) await time.waitFor(() => exited(server), 1_000);
  time.steps.push(`job stop: ${Math.round(performance.now() - t0)} ms`);
  const all = box.processes();
  if (ended) box.close(); else box.finish();
  const processes = all.map((p): ProcessReport => ({
    pid: p.pid, role: p.pid === server.pid ? 'root' : 'tracked',
    ...(p.ended ? { terminated: 'confirmed', evidence: 'win-handle' } : p.ended === false ? { terminated: 'running' } : { terminated: 'unconfirmed', reason: 'state-unreadable' }),
  }));
  return {
    processes,
    rootEnded: ended || exited(server),
    survivors: all.filter((p) => p.ended === false).map((p) => p.pid),
    denied: [], unknown: [], unconfirmed: processes.filter((p) => p.terminated === 'unconfirmed').map((p) => p.pid),
    treeRead: true, related: { complete: true },
    timedOut: !!signal?.aborted,
    job: { ended, ...(unreadable !== undefined ? { unreadable } : {}) },
  };
}

/**
 * Stops a started process and everything that belongs to it, and checks that
 * they are gone (2026-12-17). Which processes belong to it:
 *  - its tree by parent ids, read before the kill (while Node still holds the
 *    started process, so no other process can have its id) and after it;
 *  - off Windows, its process group, and on Linux every process of this user
 *    started after it that carries its start marker (relatedProcesses): a
 *    child that detached itself, or whose parent had exited, has no parent
 *    chain to it (review, 2026-12-17: such a child survived a "verified" stop).
 * Each is recorded by id AND start time, and only that process is stopped,
 * through a handle (terminate): one that exited, and whose id another process
 * now has, is never touched. The started process is stopped through Node's
 * handle only. The search runs again after the processes were stopped, since
 * one may have started another as it was told to stop. When `signal` aborts
 * (the call's time ran out), the remaining steps share what is left of the
 * grace (StopTime) and the stop still returns what it found.
 */
async function stopAndWait(server: Server, signal?: AbortSignal, time = new StopTime(signal)): Promise<StopOutcome> {
  if (server.container) {
    const stop = await stopContained(server, server.container, signal, time);
    if (stop) return stop;
  }
  const pid = server.pid;
  const linux = process.platform === 'linux';
  const rootExited = () => exited(server);
  const rootRuns = () => !rootExited() && activeDeps.processState(pid) !== 'gone';
  // Linux: pidfds held from the moment each process is found until the stop ends (review, 2026-12-18).
  const binder = linux ? await openProcessBinder(time) : undefined;
  /** Every process found to belong to the server ("pid@start"): what may be stopped, and only that. */
  const known = new Map<string, ProcessRecord & { lost?: 'gone' | 'reused' | 'unattributed' | 'unverified'; via?: { ppid?: number; group?: boolean; marker?: boolean } }>();
  const recordKey = (p: number, start: Start | undefined) => `${p}@${start ?? '?'}`;
  /** Records a process (true when new); `how` is why it was taken, re-checked when its pidfd is taken (step 5). */
  const remember = (p: number, start: Start | undefined, ppid?: number, how: { ppid?: number; group?: boolean; marker?: boolean } = {}) => {
    if (p === pid || p === process.pid) return false;
    const key = recordKey(p, start);
    const had = known.get(key);
    if (had) {
      const before = JSON.stringify(had.via ?? {});
      had.via = { ...had.via, ...how };
      // A new reason to take it: a record its earlier reasons no longer explained may be bound now.
      if (had.lost === 'unattributed' && JSON.stringify(had.via) !== before) delete had.lost;
      return false;
    }
    known.set(key, { pid: p, ...(start !== undefined ? { start } : {}), ...(ppid !== undefined ? { ppid } : {}), via: { ...how } });
    return true;
  };
  /** The latest process table (Windows and macOS check identities against it). */
  let table: ProcTable | undefined;
  /**
   * Windows (step 6): each recorded process's lifetime as far as known, from its creation to a moment it
   * certainly ran (a table read listing it, or the start of the stop through its handle that found it),
   * so a tree read finds its children after it ended.
   */
  const lifetimes = new Map<number, { start: Start; until: Start }>();
  const lived = (p: number, start: Start, at: Start | undefined) => {
    if (linux || at === undefined) return;
    const had = lifetimes.get(p);
    if (had && !sameStart(had.start, start)) { if (startCmp(start, had.start) < 0) return; lifetimes.delete(p); }
    const cur = lifetimes.get(p);
    if (!cur || startCmp(at, cur.until) > 0) lifetimes.set(p, { start, until: at });
  };
  let firstRead = true;
  const readTree = async (): Promise<ProcTree | undefined> => {
    // The first list says which processes to stop: always read, with the time a forced stop always gets. A later
    // one is not started when it cannot end in time: it would only take the time the forced stop needs.
    const first = firstRead;
    firstRead = false;
    if (!first && !time.fits(PROCESS_LIST)) { time.skip(PROCESS_LIST); return undefined; }
    return time.step(PROCESS_LIST, LIST_MS, (s) => activeDeps.processTree(pid, s, undefined, { deadParents: lifetimes }), first ? forceMs() : 0);
  };
  const readRelated = async (): Promise<Related> =>
    await time.within(LIST_MS, (s) => activeDeps.relatedProcesses(pid, server.marker, server.startTicks, s, undefined, !rootExited()))
      ?? { pids: [], complete: false, reason: "JARVIS's time for this step ran out before it could search for processes that detached themselves" };
  /** Records a tree read; true when it named a process not recorded before (step 3, D2a). */
  const note = (tree: ProcTree | undefined): boolean => {
    if (!tree) return false;
    if (tree.table) table = tree.table;
    // Every recorded process this table still lists (same creation time) ran when it was read.
    if (tree.table) for (const r of known.values()) { const e = tree.table.get(r.pid); if (r.start !== undefined && e?.start !== undefined && sameStart(e.start, r.start)) lived(r.pid, r.start, tree.table.readAt); }
    let fresh = false;
    for (const p of tree) { const pp = tree.table?.get(p)?.ppid; fresh = remember(p, tree.starts?.get(p), pp, pp !== undefined ? { ppid: pp } : {}) || fresh; }
    return fresh;
  };
  /** Linux: holds a pidfd for each new record (its identity checked as it is taken). */
  const bindNew = async () => {
    if (!binder) return;
    const todo = [...known.values()].filter((r) => !r.key && !r.lost && typeof r.start === 'number');
    if (!todo.length) return;
    // Why each was taken, re-checked on the pinned process (step 5): its parent, the server's group, its marker.
    const checksOf = (r: (typeof todo)[number]): BindChecks => ({
      ...(r.via?.ppid !== undefined ? { ppid: r.via.ppid } : {}),
      ...(r.via?.group ? { pgid: pid } : {}),
      ...(r.via?.marker && server.marker ? { marker: [DEV_SERVER_MARKER, server.marker] as [string, string] } : {}),
    });
    const result = await binder.bind(todo.map((r) => ({ pid: r.pid, start: r.start as number, checks: checksOf(r) })));
    for (const r of todo) {
      const o = result.get(`${r.pid}:${r.start}`);
      if (o === 'bound') r.key = `${r.pid}:${r.start}`; else r.lost = o ?? 'unverified';
    }
  };
  let held = new Map<string, boolean>();
  const refresh = async () => {
    if (!binder) return;
    const keys = [...known.values()].map((r) => r.key).filter((k): k is string => !!k);
    held = await binder.alive(keys);
  };
  const related = { complete: true, reason: undefined as string | undefined };
  /** Group members the search could not attribute (the server had exited) are fine only if already recorded. */
  const absorb = (found: Related) => {
    let fresh = false;
    for (const p of found.pids) fresh = remember(p, found.starts?.[p], undefined, found.via?.[p] === 'group' ? { group: true } : found.via?.[p] === 'marker' ? { marker: true } : {}) || fresh;
    const unexplained = (found.unattributed ?? []).filter((u) => !known.has(recordKey(u.pid, u.start)));
    if (!found.complete && (found.reason !== UNATTRIBUTED || unexplained.length)) {
      related.complete = false;
      related.reason ??= found.reason ?? 'some processes could not be inspected';
    }
    return fresh;
  };
  /** The outcome of each record's own stop, by its identity (id and creation time), never by a bare id (step 2, W1). */
  const outcomes = new Map<string, KillOutcome>();
  /**
   * Its state now (the id runs, and it is still the recorded process) and, when
   * it has ended, how that was confirmed. On Linux a pidfd JARVIS holds is named
   * as the evidence whenever it shows the end. A state that cannot be read is
   * asked through the handle JARVIS holds (owner's decision, 2026-12-18): the
   * pidfd (Linux), or the outcome of the stop through a .NET handle (Windows);
   * only when no handle can answer does it stay unknown.
   */
  const judge = (r: ProcessRecord & { lost?: string }): { state: ProcessState; evidence?: EndEvidence; identified: boolean } => {
    const st = activeDeps.processState(r.pid);
    if (!linux) return judgeRecordElsewhere(r, st, outcomes.get(recordKey(r.pid, r.start)), table);
    const ended = r.lost === 'gone' || r.lost === 'reused' || (!!r.key && held.get(r.key) === false);
    const answers = !!r.key && held.get(r.key) === true;
    // "Denied" by its id: the held pidfd is asked first (step 7); if it shows the end, the id now names another process.
    if (st === 'denied') return ended ? { state: 'gone', evidence: 'pidfd', identified: false } : { state: st, identified: answers };
    if (st === 'unknown') return ended ? { state: 'gone', evidence: 'pidfd', identified: false } : answers ? { state: 'running', identified: true } : { state: 'unknown', identified: false };
    if (ended) return { state: 'gone', evidence: 'pidfd', identified: false };
    if (st === 'gone') return { state: st, evidence: 'process-state', identified: false };
    return { state: 'running', identified: answers }; // held and running, or not held: then neither shown gone nor stoppable
  };
  const stateOf = (r: ProcessRecord & { lost?: string }): ProcessState => judge(r).state;
  /** Still to be stopped: running, not to be signalled by JARVIS, or not known to have ended (asked through its handle when stopped). */
  const live = (r: ProcessRecord) => { const st = stateOf(r); return st === 'running' || st === 'denied' || st === 'unknown'; };

  try {
    const before = await readTree();
    note(before);
    await bindNew();
    // The process group, while the started process is still the one Node holds: then the group id is certainly its.
    absorb(await readRelated());
    await bindNew();
    let killed = false;
    const settle = () => { killed = true; };
    await Promise.race([activeDeps.killTree(pid).then(settle, settle), time.waitFor(() => killed, killMs())]);
    await time.waitFor(() => !rootRuns(), 3_000);
    // Windows and macOS (CI, 2026-12-19): each tree read is a PowerShell (or ps) run of a second or more, so once
    // the call's time ran out no further one is made; what is known is stopped, and the search is reported cut short.
    const noMoreReads = () => !linux && !!signal?.aborted;
    const timeCut = "JARVIS's time for this step ran out before it could search the process tree again";
    const cutShort = () => { if (related.reason?.includes(timeCut)) return; related.complete = false; related.reason = related.reason ? `${related.reason}; ${timeCut}` : timeCut; };
    const after = noMoreReads() && before !== undefined ? (cutShort(), undefined) : await readTree();
    note(after);
    await bindNew();
    const treeRead = before !== undefined && (after !== undefined || noMoreReads());
    /** One search: the tree (after the first round) and the group/marker search; true when either found a new process (step 3, D2a). */
    const search = async (withTree: boolean): Promise<boolean> => {
      let fresh = false;
      time.search();
      if (withTree) fresh = note(await readTree());
      fresh = absorb(await readRelated()) || fresh;
      await bindNew();
      await refresh();
      return fresh;
    };
    /** Stops every record still to be stopped (and the started process if it runs); false when there was none. */
    let forced = false;
    const stopLive = async (): Promise<boolean> => {
      const running = [...known.values()].filter(live);
      if (running.length === 0 && !rootRuns()) return false;
      // One target per id: two records can share an id only when the older one has ended (step 2, W1).
      const byPid = new Map<number, typeof running[number]>();
      for (const r of running) {
        const prev = byPid.get(r.pid);
        if (!prev || (r.start !== undefined && (prev.start === undefined || startCmp(r.start, prev.start) > 0))) byPid.set(r.pid, r);
      }
      const targets: KillTarget[] = [...byPid.values(), ...(rootRuns() ? [{ pid, root: true }] : [])];
      const calledAt = filetimeFromMs(Date.now());
      // Always tried, also when the time is over; the time it may take beyond the deadline is given once.
      time.keep = PROBE_MS;
      const result = await time.step(FORCED_STOP, LIST_MS + 3_000, () => activeDeps.terminate(targets, signal, binder), forced ? 0 : forceMs() + 50);
      forced = true;
      for (const t of targets) {
        const o = t.root ? undefined : result?.get(t.pid);
        if (o) outcomes.set(recordKey(t.pid, t.start), o);
        // Stopped through a handle it opened during that call: it ran when the call started (step 6).
        if (o === 'stopped' && t.start !== undefined) lived(t.pid, t.start, calledAt);
      }
      await time.waitFor(async () => { await refresh(); return !rootRuns() && running.every((r) => !live(r)); }, 2_000);
      return true;
    };
    let exhausted = true;
    for (let round = 0; round < 4; round++) {
      if (round > 0 && (noMoreReads() || time.spent())) { cutShort(); exhausted = false; break; }
      const fresh = await search(round > 0);
      if (round > 0 && !fresh) { exhausted = false; break; }
      if (!(await stopLive()) && round > 0) { exhausted = false; break; }
    }
    // Every round found new processes: one more search after the last (step 3, D2b). If it finds more,
    // they are stopped too, but more may still be starting: the search is reported incomplete.
    if (exhausted && !noMoreReads() && !time.spent() && (await search(true))) {
      await stopLive();
      const still = 'processes were still being started after 4 search rounds (one more search found more)';
      related.complete = false;
      related.reason = related.reason ? `${related.reason}; ${still}` : still;
    }
    await refresh();
    // A process may look ended (its main thread a zombie) a moment before its pidfd says so, while its other
    // threads still exit: wait briefly for the pidfd, so the end is confirmed through the handle when it can be.
    const pidfdBehind = () => [...known.values()].some((r) => !!r.key && held.get(r.key) === true && activeDeps.processState(r.pid) === 'gone');
    if (pidfdBehind()) await time.waitFor(async () => { await refresh(); return !pidfdBehind(); }, 1_000);
    // The started process ended: wait briefly for Node to see it, so its end is confirmed through Node's handle.
    if (!rootRuns() && !rootExited()) await time.waitFor(() => rootExited(), 1_000);
    const judged = [...known.values()].map((r) => ({ r, ...judge(r) }));
    // Owner's decision (2026-12-18): known to be running (or there and not JARVIS's to signal) is a survivor;
    // not confirmed ended (state unreadable with no handle to ask, or identity not established) is unconfirmed.
    const classified = judged.map((j) => ({
      ...j,
      terminated: (j.state === 'gone' ? 'confirmed' : j.state === 'denied' ? 'denied' : j.state === 'running' && j.identified ? 'running' : 'unconfirmed') as ProcessReport['terminated'],
      reason: j.state === 'unknown' ? 'state-unreadable' as const : j.state === 'running' && !j.identified ? 'identity-unconfirmed' as const : undefined,
    }));
    const states = judged.map(({ r, state }) => [r.pid, state] as const);
    const rootEnded = !rootRuns();
    const survivors = [...(rootEnded ? [] : [pid]), ...classified.filter((c) => c.terminated === 'running' || c.terminated === 'denied').map((c) => c.r.pid)];
    const rootStart = server.created ?? server.startTicks;
    const rootState = activeDeps.processState(pid);
    const processes: ProcessReport[] = [
      {
        pid, ...(rootStart !== undefined ? { start: rootStart } : {}), role: 'root',
        ...(rootEnded
          ? { terminated: 'confirmed' as const, evidence: rootExited() ? 'node-handle' as const : 'process-state' as const }
          // Not ended: Node holds it and has not seen it exit, so it is still there (step 7), whatever its state reads.
          : { terminated: rootState === 'denied' ? 'denied' as const : 'running' as const }),
      },
      ...classified.map(({ r, state, evidence, terminated, reason }): ProcessReport => (
        { pid: r.pid, ...(r.start !== undefined ? { start: r.start } : {}), role: 'tracked', terminated, ...(state === 'gone' && evidence ? { evidence } : {}), ...(reason ? { reason } : {}) })),
    ];
    return {
      processes,
      rootEnded,
      survivors,
      denied: [...new Set(classified.filter((c) => c.terminated === 'denied' || (c.terminated === 'running' && outcomes.get(recordKey(c.r.pid, c.r.start)) === 'denied')).map((c) => c.r.pid))],
      unknown: states.filter(([, st]) => st === 'unknown').map(([p]) => p),
      unconfirmed: classified.filter((c) => c.terminated === 'unconfirmed').map((c) => c.r.pid),
      treeRead,
      related: related.reason === undefined ? { complete: related.complete } : { complete: related.complete, reason: related.reason },
      timedOut: !!signal?.aborted,
    };
  } finally {
    binder?.close();
  }
}

const URL_PORT = /(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})/g;

const run = promisify(execFile);
const LIST_MS = 10_000;
/** What one pidfd-helper request may always take (step 4). */
const HELPER_MS = 300;

/** Told why a read gave no answer. */
type Problem = (what: string) => void;
/**
 * How a program JARVIS read from failed, and after how long (2026-12-22: a start on the owner's PC was
 * "unverifiable", and nothing said whether netstat or PowerShell had failed). Only the kind of failure: never
 * the command, its output or its error message.
 */
export function readProblem(err: unknown, ms: number): string {
  const e = (err ?? {}) as { name?: string; code?: unknown; killed?: boolean };
  const after = `after ${(ms / 1000).toFixed(1)} s`;
  if (e.name === 'AbortError') return `cut off ${after}: the call's time ran out`;
  if (e.code === 'ENOENT' || e.code === 'EACCES') return `could not run (${e.code})`;
  if (e.killed) return `timed out ${after}`;
  const how = typeof e.code === 'number' ? `exit code ${e.code}` : typeof e.code === 'string' && /^[A-Z][A-Z0-9_]*$/.test(e.code) ? e.code : undefined;
  return `failed ${after}${how ? ` (${how})` : ''}`;
}
/** Runs a program to read from it; when it fails, `problem` hears which read it was and how it failed. */
async function readFrom(what: string, file: string, args: string[], signal: AbortSignal | undefined, problem: Problem | undefined): Promise<string> {
  const t0 = performance.now();
  try {
    return (await run(file, args, { windowsHide: true, timeout: LIST_MS, signal })).stdout;
  } catch (err) {
    problem?.(`${what} ${readProblem(err, performance.now() - t0)}`);
    throw err;
  }
}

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
async function listListeners(signal?: AbortSignal, problem?: Problem): Promise<Listeners | undefined> {
  try {
    if (process.platform === 'win32') {
      const out: Listeners = new Map();
      for (const proto of ['TCP', 'TCPv6']) {
        const stdout = await readFrom(`port list (netstat, ${proto})`, 'netstat', ['-ano', '-p', proto], signal, problem);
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
    const stdout = await readFrom('port list (lsof)', 'lsof', ['-nP', '-iTCP', '-sTCP:LISTEN', '-F', 'pn'], signal, problem);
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
interface ProcEntry { ppid: number; start?: Start; startError?: string }
/** Every process with its parent and start time; `readAt` (Windows): when it was read, as a FILETIME (the clock creation times use). */
type ProcTable = Map<number, ProcEntry> & { readAt?: Start };
/** Reads a /proc file (a parameter so a test can make one unreadable). */
type ReadFile = (file: string) => Buffer;
const readProcFile: ReadFile = (file) => fs.readFileSync(file);
/** /proc/<pid>/stat after the command name: [state, ppid, pgrp, session, …]; index 19 is the start time (clock ticks since boot). */
const statFields = (text: string) => text.slice(text.lastIndexOf(')') + 2).split(' ');
const PROC_IDS = () => fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).map(Number);

/**
 * The Windows process table from PowerShell: "NOW,<filetime>" (when it was
 * read), then "pid,ppid,created" with created the full creation FILETIME
 * (100 ns, digits kept as text: review, 2026-12-18; it was ms before), empty
 * when Windows gave none.
 */
export function parseWin32ProcessTable(text: string): ProcTable {
  const out: ProcTable = new Map();
  for (const line of text.split(/\r?\n/)) {
    const now = /^\s*NOW,(\d+)\s*$/.exec(line);
    if (now) { out.readAt = now[1]!; continue; }
    const m = /^\s*(\d+),(\d+),(\d*)(?:,(.*?))?\s*$/.exec(line);
    if (!m) continue;
    // Why a start time is missing (2026-12-20): the exception's type and Win32 code, reduced to safe characters.
    const why = !m[3] && m[4] ? (m[4].replace(/[^\w.:-]/g, '').slice(0, 80) || 'unreadable') : undefined;
    out.set(Number(m[1]), { ppid: Number(m[2]), ...(m[3] ? { start: m[3] } : {}), ...(why ? { startError: why } : {}) });
  }
  return out;
}

/**
 * The time first (any process listed after it was running at that time or
 * later), then the parents (CIM), then each process's full creation time
 * (System.Diagnostics.Process.StartTime: CIM's CreationDate stops at
 * microseconds). Where the start time cannot be read, the reason is written
 * instead (2026-12-20): the innermost exception's type, its Win32 error code
 * where it has one, or "null"; never the exception's message.
 */
export const WIN32_PROCESSES = '$now = [DateTime]::UtcNow.ToFileTimeUtc(); $parents = @{}; Get-CimInstance Win32_Process | ForEach-Object { $parents[[int]$_.ProcessId] = [int]$_.ParentProcessId }; "NOW,$now"; foreach ($p in [System.Diagnostics.Process]::GetProcesses()) { $s = \'\'; $why = \'\'; $t = $null; try { $t = $p.StartTime } catch { $why = \'error\'; $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }; $why = $e.GetType().Name; if ($e -is [System.ComponentModel.Win32Exception]) { $why = $why + \':\' + $e.NativeErrorCode } }; if (-not $why) { if ($null -eq $t) { $why = \'null\' } else { $s = $t.ToFileTimeUtc() } }; if ($parents.ContainsKey($p.Id)) { if ($why) { "$($p.Id),$($parents[$p.Id]),,$why" } else { "$($p.Id),$($parents[$p.Id]),$s" } }; $p.Dispose() }';

/** Every process with its parent (and start time where known); undefined if it cannot be read completely. */
async function processTable(signal?: AbortSignal, read: ReadFile = readProcFile, problem?: Problem): Promise<ProcTable | undefined> {
  try {
    if (process.platform === 'linux') {
      const table: ProcTable = new Map();
      for (const pid of PROC_IDS()) {
        let f: string[];
        try {
          f = statFields(read(`/proc/${pid}/stat`).toString('utf8'));
        } catch (err) {
          if (endedDuringRead(err)) continue;
          problem?.('process list (/proc) has an entry that could not be read');
          return undefined; // an entry that cannot be read (2026-12-17): the table is incomplete, not "read"
        }
        table.set(pid, { ppid: Number(f[1]), start: Number(f[19]) });
      }
      return table;
    }
    if (process.platform === 'win32') {
      return parseWin32ProcessTable(await readFrom('process list (PowerShell)', 'powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', WIN32_PROCESSES], signal, problem));
    }
    const stdout = await readFrom('process list (ps)', 'ps', ['-A', '-o', 'pid=,ppid='], signal, problem);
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
 * The tree under `root` in `table` (2026-12-17; review 2026-12-18). A process
 * is a child only when that can be shown, never by default:
 *  - its creation time and its parent's are both known, and it is not older
 *    than its parent (a parent id is never updated on Windows: an older
 *    process naming an id names the id's earlier owner);
 *  - the running root's creation time is known (from the table, or
 *    `rootCreated`, the time the system recorded when it was started);
 *  - an exited root's direct children must have started inside its lifetime:
 *    at or after `rootCreated` and no later than `rootAliveAt` (the last time
 *    it was seen running), and before any later owner of its id. Without both
 *    ends of that window none is taken (Linux re-parents orphans, so there
 *    a process naming an exited root's id belongs to a later owner).
 */
export function treeFrom(table: ProcTable, root: number, opts: { rootExited?: boolean; rootCreated?: Start; rootAliveAt?: Start; deadParents?: ReadonlyMap<number, { start: Start; until: Start }> } = {}): Set<number> {
  const entryStart = table.get(root)?.start;
  // Running, but the id's process is not the one started (its creation time differs): nothing is its.
  if (!opts.rootExited && entryStart !== undefined && opts.rootCreated !== undefined && !sameStart(entryStart, opts.rootCreated)) return new Set();
  const tree = new Set<number>(opts.rootExited ? [] : [root]);
  const later = opts.rootExited ? table.get(root) : undefined;
  const rootStart = opts.rootExited ? opts.rootCreated : entryStart ?? opts.rootCreated;
  const notBefore = (a?: Start, b?: Start) => a !== undefined && b !== undefined && startCmp(a, b) >= 0;
  const isChild = (entry: ProcEntry): boolean => {
    if (entry.ppid === root) {
      if (!opts.rootExited) return notBefore(entry.start, rootStart);
      if (entry.start === undefined || opts.rootCreated === undefined || opts.rootAliveAt === undefined) return false;
      if (later && !(later.start !== undefined && startCmp(entry.start, later.start) < 0)) return false;
      return notBefore(entry.start, opts.rootCreated) && notBefore(opts.rootAliveAt, entry.start);
    }
    if (!tree.has(entry.ppid)) {
      // A known process of the server that has ended (step 6, Windows): its children made in its lifetime,
      // from its creation to a moment it certainly ran, and before any later owner of its id.
      const dead = opts.deadParents?.get(entry.ppid);
      if (!dead || entry.start === undefined) return false;
      const now = table.get(entry.ppid);
      if (now && now.start !== undefined && sameStart(now.start, dead.start)) return false; // it still runs, and is not the server's
      if (now && !(now.start !== undefined && startCmp(entry.start, now.start) < 0)) return false;
      return notBefore(entry.start, dead.start) && notBefore(dead.until, entry.start);
    }
    return notBefore(entry.start, table.get(entry.ppid)?.start);
  };
  for (let grew = true; grew;) {
    grew = false;
    for (const [pid, entry] of table) if (pid !== root && !tree.has(pid) && isChild(entry)) { tree.add(pid); grew = true; }
  }
  return tree;
}

/** A process tree, with each member's start time and the whole table it was read from (to tell a process from a later one with its id). */
export type ProcTree = Set<number> & { starts?: Map<number, Start>; table?: ProcTable };

/**
 * A process and every process started under it (children, their children, …);
 * undefined if it cannot be read. For a server JARVIS started, its creation
 * time as the system recorded it is kept (Linux: read at the spawn; Windows:
 * from the first table read while Node still held it), and on Windows the
 * last time a table showed it running: the two ends of its lifetime.
 */
async function processTree(root: number, signal?: AbortSignal, read: ReadFile = readProcFile, extra: { deadParents?: ReadonlyMap<number, { start: Start; until: Start }>; problem?: Problem } = {}): Promise<ProcTree | undefined> {
  const table = await processTable(signal, read, extra.problem);
  if (!table) return undefined;
  const server = started.get(root);
  const ended = exited(server);
  const entry = table.get(root);
  if (server && !ended && entry?.start !== undefined) {
    server.created ??= entry.start;
    if (process.platform === 'win32' && table.readAt !== undefined && sameStart(entry.start, server.created)) server.aliveAt = table.readAt;
  }
  const tree = treeFrom(table, root, {
    rootExited: ended,
    ...(server?.created !== undefined ? { rootCreated: server.created } : {}),
    ...(ended && process.platform === 'win32' && server && windowsRootAliveAt(server) !== undefined ? { rootAliveAt: windowsRootAliveAt(server)! } : {}),
    ...(process.platform === 'win32' && extra.deadParents ? { deadParents: extra.deadParents } : {}),
  });
  const starts = new Map<number, Start>();
  for (const p of tree) { const st = table.get(p)?.start; if (st !== undefined) starts.set(p, st); }
  return Object.assign(tree, { starts, table });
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
interface Related {
  pids: number[];
  complete: boolean;
  reason?: string;
  /** Start time of each (Linux): what is stopped is that process, not its id. */
  starts?: Record<number, number>;
  /** Why each was taken (step 5): its process group, or the server's marker; re-checked when its pidfd is taken. */
  via?: Record<number, 'group' | 'marker'>;
  /** Members of the process group named after the server when the server could not be verified (review, 2026-12-18): not taken. */
  unattributed?: Array<{ pid: number; start: number }>;
}
/** The reason given when the only gap is group members that could not be attributed. */
const UNATTRIBUTED = "members of the server's process group, found after it exited, without its marker: they cannot be shown to be its";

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
async function relatedProcesses(root: number, marker: string | undefined, since: number | undefined, signal?: AbortSignal, read: ReadFile = readProcFile, groupVerified = true): Promise<Related> {
  if (process.platform === 'win32') return { pids: [], complete: false, reason: 'Windows cannot list processes that detached themselves, nor children made just before their parent ended on its own' };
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
  const starts: Record<number, number> = {};
  const via: Record<number, 'group' | 'marker'> = {};
  const unattributed: Array<{ pid: number; start: number }> = [];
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
    // The process group named after the server: its members only while the server is verified as the
    // process Node started and still holds (review, 2026-12-18): after it exited, a later owner of its
    // id may lead a group of that id. Then a member counts only through the marker, below.
    const inGroup = Number(f[2]) === root;
    if (inGroup && groupVerified) { pids.push(pid); starts[pid] = Number(f[19]); via[pid] = 'group'; continue; }
    const unclaimed = () => { if (inGroup) unattributed.push({ pid, start: Number(f[19]) }); };
    if (marker === undefined || since === undefined || !(Number(f[19]) >= since)) { unclaimed(); continue; }
    let owner: number;
    try {
      owner = Number(/^Uid:\s+(\d+)/m.exec(read(`/proc/${pid}/status`).toString('utf8'))?.[1]);
    } catch (err) {
      if (!endedDuringRead(err)) reason ??= 'some processes could not be inspected';
      unclaimed();
      continue;
    }
    if (owner !== uid) { unclaimed(); continue; }
    let block: Buffer;
    try {
      block = read(`/proc/${pid}/environ`);
    } catch (err) {
      if (!endedDuringRead(err)) reason ??= 'some processes of this user could not be inspected';
      unclaimed();
      continue;
    }
    if (envHasMarker(block, DEV_SERVER_MARKER, marker)) { pids.push(pid); starts[pid] = Number(f[19]); via[pid] = 'marker'; } else unclaimed();
  }
  if (unattributed.length) reason ??= UNATTRIBUTED;
  return reason === undefined ? { pids, complete: true, starts, via, unattributed } : { pids, complete: false, reason, starts, via, unattributed };
}

/** How the server's port is found and its owner checked (the real functions; frozen). */
export const devToolDeps = Object.freeze({ listeners: listListeners, processTree, killTree, terminate, processState, relatedProcesses, jobDriver: windowsJobs });
/** What startServer and stopServer use: devToolDeps, unless a test replaced a part. */
const activeDeps: {
  listeners: typeof listListeners; processTree: typeof processTree; killTree: typeof killTree; terminate: typeof terminate;
  processState: typeof processState; relatedProcesses: typeof relatedProcesses; jobDriver: typeof windowsJobs;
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

/**
 * Starts the server's command: in a job when one can be used, else as before, with the reason (owner's choice,
 * 2026-12-22). With JARVIS_DEV_CONTAINMENT=require a server that cannot be contained is not started.
 */
async function spawnServer(file: string, args: string[], cwd: string, extraEnv: Record<string, string>, signal?: AbortSignal): Promise<{ child: ChildProcess; container?: ServerContainer; uncontained?: string }> {
  const policy = containmentPolicy();
  let uncontained = 'it is turned off (JARVIS_DEV_CONTAINMENT=off)';
  if (policy !== 'off') {
    const driver = await activeDeps.jobDriver();
    if (signal?.aborted) throw new NotDone("JARVIS's time for this step ran out before the server was started; nothing was started.");
    if ('unavailable' in driver) uncontained = driver.unavailable;
    else {
      try {
        return startContained(driver, { file, args, cwd, extraEnv });
      } catch (err) {
        if (!(err instanceof NotContained)) throw err;
        uncontained = err.message;
      }
    }
    if (policy === 'require') throw new NotDone(`JARVIS could not contain the server (${uncontained}), and JARVIS_DEV_CONTAINMENT=require: nothing was started.`);
  }
  // Detached only off Windows, where the process group is what killTree
  // stops. On Windows a detached `cmd /c npm run …` gets no console of its
  // own, and the server it starts wrote nowhere JARVIS could read: Windows CI
  // showed 0 output lines while the server ran, so a crash could not be
  // explained. Stops go through Node's handle and identity-checked handles,
  // not `taskkill /T` (2026-12-17; killTree, terminate).
  // A Ctrl+C in JARVIS's console now also reaches these servers on Windows.
  return { child: spawn(file, args, { cwd, detached: process.platform !== 'win32', windowsHide: true, shell: false, stdio: ['ignore', 'pipe', 'pipe'], env: childEnv(extraEnv) }), uncontained };
}

/** Said with every start that is not contained. */
const notProtected = (why: string) => `not protected: if JARVIS crashes or closes, this server may keep running (${why})`;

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
  // Only start_server children get the marker; "run" (tests, builds) does not.
  const { child, container, uncontained } = await spawnServer(file, args, project,
    { ...(requested ? { PORT: String(requested) } : {}), BROWSER: 'none', FORCE_COLOR: '0', [DEV_SERVER_MARKER]: marker }, signal);
  if (!child.pid) throw new NotDone('The server process did not start.');
  let markClosed!: () => void;
  const closed = new Promise<void>((r) => { markClosed = r; });
  let startTicks: number | undefined;
  if (process.platform === 'linux') {
    try { startTicks = Number(statFields(fs.readFileSync(`/proc/${child.pid}/stat`, 'utf8'))[19]); } catch { startTicks = undefined; }
  }
  const server: Server = { pid: child.pid, project, script, startedAt: new Date().toISOString(), child, output: [], closed, marker, ...(Number.isFinite(startTicks) ? { startTicks, created: startTicks } : {}), ...(container ? { container } : { uncontained }) };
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
  child.on('exit', (code, signal) => { server.exitedAt = filetimeFromMs(Date.now()); exitCode = code; servers.delete(server.pid); noteExit(code, signal); server.container?.finish(); });
  child.on('close', (code, signal) => { noteExit(code, signal); markClosed(); });
  servers.set(server.pid, server);

  const deadline = Date.now() + SERVER_START_MS;
  let port: number | undefined;
  /** The process that holds the port, when the system says; null: it could not be read. */
  let owner: number | null | undefined;
  /** Why the holder could not be read: which read failed, and how. */
  let unknownOwner = '';
  const problem: Problem = (what) => { unknownOwner = what; };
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
      unknownOwner = '';
      let now = await activeDeps.listeners(signal, problem);
      if (signal?.aborted) break;
      // The system cannot say who holds ports: the start can only be unverifiable.
      if (!now || !ownersReported(now)) { unknownOwner ||= now ? 'the port list names no process' : 'the port list could not be read'; port = candidate; owner = null; break; }
      let holders = now.get(candidate) ?? [];
      if (!holders.length) {
        // Listed with no owner: its socket may have closed between the two
        // reads (2026-12-16). Never accepted as it is: looked at again.
        const still = await portOpen(candidate);
        if (signal?.aborted) break;
        if (!still) continue;
        now = await activeDeps.listeners(signal, problem);
        if (signal?.aborted) break;
        holders = now?.get(candidate) ?? [];
        if (!holders.length) continue;
      }
      if (server.container) {
        // No process list needed: Windows says which processes are in the server's job.
        try {
          const mine = holders.find((h) => server.container!.has(h));
          if (mine !== undefined) { port = candidate; owner = mine; break; }
        } catch (err) { unknownOwner = `the server's job could not be read (${messageOf(err)})`; port = candidate; owner = null; break; }
        othersHold.set(candidate, holders[0]!);
        continue;
      }
      const readAt = performance.now();
      const tree = await activeDeps.processTree(server.pid, signal, undefined, { problem });
      if (signal?.aborted) break;
      if (tree) tookNow(PROCESS_LIST, performance.now() - readAt);
      if (!tree) { unknownOwner ||= 'the process list could not be read'; port = candidate; owner = null; break; }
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
  const unprotected = server.uncontained === undefined ? '' : `; ${notProtected(server.uncontained)}`;
  const answers = `port ${port} answers${http ? ` (HTTP ${http.status})` : ''}`;
  return {
    project, script, pid: server.pid, port, did,
    containment: server.container ? 'job' : 'none', ...(server.uncontained !== undefined ? { notContained: server.uncontained } : {}),
    check: owner
      ? verified(`it answers on port ${port}${http ? ` (HTTP ${http.status})` : ''}, held by process ${owner}, started for this server${unprotected}`)
      : unverifiable(`${answers} since the start, but JARVIS could not tell which process holds it: ${unknownOwner}${unprotected}`),
  };
}

/**
 * How a stop ended, in one word (containment design v3, 3.4). "timeout": the call's time ran out before every
 * process JARVIS tracked was confirmed ended and the port closed. "failed": with time left, or because JARVIS may
 * not stop it, something still runs or the port stays open. "unverifiable": nothing known is left, but only
 * containment can show that nothing else is. "forced", the one success: the server ran in a job, Windows ended
 * everything in it, each process's end was confirmed through a handle, and the port closed.
 */
export type StopResult = 'forced' | 'timeout' | 'failed' | 'unverifiable';
function stopResult(stop: StopOutcome, confirmed: boolean, done: boolean): StopResult {
  if (stop.job?.ended && confirmed && done) return 'forced';
  if (stop.denied.length) return 'failed';
  if (stop.timedOut && !(confirmed && done)) return 'timeout';
  return done ? 'unverifiable' : 'failed';
}

/** What is never claimed for a server that ran without a job. */
const WORKLOAD_UNVERIFIED = "complete cleanup could not be verified: this server's processes were not contained, so a process that detached itself and hid from the search cannot be ruled out";
const HANDLE_EVIDENCE: readonly EndEvidence[] = ['node-handle', 'pidfd', 'win-handle'];

/**
 * What the stop found about the server's processes, in words (owner's decision,
 * 2026-12-18): every process JARVIS found and tracked confirmed terminated or
 * not; what the search itself could not cover; and, always, that complete
 * cleanup is not verified. Never "nothing left running".
 */
function treeFinding(stop: StopOutcome): string {
  if (stop.job) {
    const n = stop.processes.length;
    const all = `${n === 1 ? 'the one process' : `all ${n} processes`} in its Windows job`;
    if (stop.job.unreadable !== undefined) return `complete cleanup could not be verified: Windows was told to end everything in its job, but the job could not be read afterwards (${stop.job.unreadable})`;
    if (!stop.job.ended) return 'complete cleanup could not be verified: Windows was told to end everything in its job, but not all of it was seen to end';
    if (stop.unconfirmed.length) return `its Windows job is empty, but JARVIS could not confirm through a handle that ${stop.unconfirmed.length === 1 ? 'process' : 'processes'} ${stop.unconfirmed.join(', ')} ended`;
    return `${all} ${n === 1 ? 'was' : 'were'} confirmed terminated, ${n === 1 ? '' : 'each '}through a handle on that exact process`;
  }
  const parts: string[] = [];
  for (const p of stop.processes) {
    if (p.reason === 'state-unreadable') parts.push(`JARVIS could not confirm that process ${p.pid} ended: its state could not be read and no handle could answer`);
    if (p.reason === 'identity-unconfirmed') parts.push(`JARVIS could not confirm by a handle that process ${p.pid} was the same process, so it did not stop it and could not confirm it ended`);
  }
  const n = stop.processes.length;
  if (stop.processes.every((p) => p.terminated === 'confirmed')) {
    const byHandle = stop.processes.every((p) => p.evidence !== undefined && HANDLE_EVIDENCE.includes(p.evidence));
    parts.push(`all ${n} process${n === 1 ? '' : 'es'} JARVIS found and tracked for it ${n === 1 ? 'was' : 'were'} confirmed terminated${byHandle ? (n === 1 ? ', through a handle on that exact process' : ', each through a handle on that exact process') : ''}`);
  }
  if (!stop.treeRead) parts.push('process tree: JARVIS could not check its child processes');
  else if (!stop.related.complete) parts.push(`process tree not fully checked: ${stop.related.reason ?? 'some processes could not be inspected'}`);
  parts.push(WORKLOAD_UNVERIFIED);
  return parts.join('; ');
}

/**
 * Stops servers JARVIS started (2026-12-17): the servers of a project are
 * stopped together, and `signal` (the call's budget) shortens the remaining
 * steps, so the result is definite instead of "outcome unknown". Each stop
 * reports separately (owner's decision): whether the started process ended,
 * whether its port closed, and the three cleanup levels (owner's decision,
 * 2026-12-18): each process (`processes`, confirmed through a handle on it),
 * every process JARVIS found and tracked (`trackedCleanupVerified`), and the
 * whole workload (`workloadCleanupVerified`: only for a server that ran in a
 * Windows job, found empty: then the stop is verified). Failed when a process known to be the server's
 * still runs or may not be stopped, or a port stays open; unverifiable when
 * a process's end could not be confirmed (no handle could answer, or its
 * identity could not be established) or the workload cannot be proved ended.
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
    const time = new StopTime(signal);
    const stop = await stopAndWait(server, signal, time);
    // In a job, also: seen empty, or not readable (then nothing known still runs).
    const stopped = stop.rootEnded && stop.survivors.length === 0 && (!stop.job || stop.job.ended || stop.job.unreadable !== undefined);
    const portClosed = server.port ? await portClosedWithin(server.port, stopped ? portCloseMs() : 0, time) : true;
    stop.timedOut ||= !!signal?.aborted; // also when it ran out while waiting for the port
    if (stopped) servers.delete(pid);
    // The second level: every process JARVIS found and tracked confirmed terminated (owner's decision, 2026-12-18).
    // The third, the whole workload, only for a server that ran in a job, whose job is empty ("forced").
    const trackedCleanupVerified = stopped && stop.processes.every((p) => p.terminated === 'confirmed');
    const outcome = stopResult(stop, trackedCleanupVerified, stopped && portClosed);
    const running = stop.survivors.length
      ? ` (process${stop.survivors.length === 1 ? '' : 'es'} ${stop.survivors.join(', ')}${stop.denied.length ? `; JARVIS may not stop ${stop.denied.length === 1 ? `process ${stop.denied[0]}` : `processes ${stop.denied.join(', ')}`}` : ''})`
      : '';
    const text = `process ${pid}${server.port ? ` (port ${server.port})` : ''}: ${trackedCleanupVerified ? 'stopped' : stopped ? 'stop not fully confirmed' : `still running${running}`}${server.port ? `, port ${portClosed ? 'closed' : 'still open'}` : ''}`
      + ` (root process ${stop.rootEnded ? 'ended' : 'still running'}; ${treeFinding(stop)}${stop.timedOut ? `; JARVIS's time for this step ran out during the stop${outcome === 'timeout' ? ', so the stop timed out and is not confirmed' : ''}` : ''})`;
    return { pid, port: server.port, stopped, portClosed, trackedCleanupVerified, outcome, steps: time.steps, stop, text };
  }));
  const results = outcomes.map((o) => o.text).join('; ');
  // Failed: a process known to be the server's still runs (or may not be stopped), or a port stays open. A process
  // whose end could not be confirmed (no handle could answer) leaves the stop unverifiable (owner's decision, 2026-12-18).
  const allDone = outcomes.every((o) => o.stopped && o.portClosed);
  return {
    stopped: pids, did: `stopped ${pids.length} server${pids.length === 1 ? '' : 's'}`,
    stops: outcomes.map((o) => ({
      pid: o.pid, ...(o.port ? { port: o.port } : {}), outcome: o.outcome, rootEnded: o.stop.rootEnded, portClosed: o.portClosed,
      processes: o.stop.processes,
      trackedCleanupVerified: o.trackedCleanupVerified,
      workloadCleanupVerified: o.outcome === 'forced', containment: o.stop.job ? 'job' : 'none',
      ...(!o.stop.treeRead ? { searchIncomplete: 'the process tree could not be read' } : !o.stop.related.complete ? { searchIncomplete: o.stop.related.reason ?? 'some processes could not be inspected' } : {}),
      stillRunning: o.stop.survivors,
      steps: o.steps,
    })),
    // Verified claims that the whole workload ended, which only a job can show.
    check: !allDone ? failed(results) : outcomes.every((o) => o.outcome === 'forced') ? verified(results) : unverifiable(results),
  };
}

async function listServers(): Promise<Record<string, unknown>> {
  await settleServerExits();
  return {
    servers: await Promise.all([...servers.values()].map(async (s) => ({
      pid: s.pid, project: s.project, script: s.script, port: s.port, startedAt: s.startedAt,
      running: alive(s.pid), answering: s.port ? await portOpen(s.port) : false, containment: s.container ? 'job' : 'none',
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
  // The time a server has to answer, and room for the checks before and after it.
  timeNeededMs: (args) => (String(args['action'] ?? '').toLowerCase() === 'start_server' ? SERVER_START_MS + 15_000 : undefined),
  verify: ownCheck,
  async execute(args, signal) {
    const action = typeof args['action'] === 'string' ? args['action'].toLowerCase() : '';
    clockOf(signal); // from the start of the call: the moment its time runs out counts for every later step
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
