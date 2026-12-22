/**
 * system/processContainer.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Keeps a dev server and everything it starts in one Windows job (containment
 * design v3, PR 3): Windows ends them all when JARVIS ends, also in a crash,
 * and a stop can show that nothing in the job is left.
 *
 * Node cannot start a process inside a job, so JARVIS starts a small launcher
 * (system/devLauncher.mjs) that does nothing until told, puts it in the job,
 * checks that it is there, and only then tells it which command to run.
 *
 * Not covered: a process made for the server by another program (a Windows
 * service, a scheduled task, WMI) is not in the job.
 */

import { spawn, type ChildProcess } from 'child_process';
import * as fs from 'fs';
import { fileURLToPath } from 'url';
import { childEnv } from './childEnv.js';
import type { HeldProcess, JobDriver, ProcessJob } from './windowsJob.js';

export const DEV_LAUNCHER = fileURLToPath(new URL('./devLauncher.mjs', import.meta.url));

/**
 * JARVIS_DEV_CONTAINMENT. auto (default; owner's choice, 2026-12-22): a server that cannot be contained starts all
 * the same, and JARVIS says it is not protected. require: it is not started. off: containment is not tried.
 */
export type ContainmentPolicy = 'auto' | 'require' | 'off';
export function containmentPolicy(env: NodeJS.ProcessEnv = process.env): ContainmentPolicy {
  const v = (env['JARVIS_DEV_CONTAINMENT'] ?? '').trim().toLowerCase();
  return v === 'require' || v === 'off' ? v : 'auto';
}

/** The job could not be used. The command was not started. */
export class NotContained extends Error {}

const messageOf = (err: unknown) => (err instanceof Error ? err.message : String(err));

/**
 * Starts a command in a job of its own. All in one turn of the event loop: until Node has handled the launcher's
 * exit it holds the launcher's handle, so the id put in the job can only be the launcher's.
 */
export function startContained(driver: JobDriver, command: { file: string; args: string[]; cwd: string; extraEnv?: Record<string, string> }): { child: ChildProcess; container: ServerContainer } {
  if (!fs.existsSync(DEV_LAUNCHER)) throw new NotContained(`${DEV_LAUNCHER} is missing`);
  let job: ProcessJob;
  try { job = driver.create(); } catch (err) { throw new NotContained(messageOf(err)); }
  let child: ChildProcess | undefined;
  try {
    child = spawn(process.execPath, [DEV_LAUNCHER], {
      cwd: command.cwd, env: childEnv(command.extraEnv), // no keys; the launcher passes its own on stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true, shell: false,
      detached: process.platform !== 'win32', // elsewhere (tests only) a process group stands in for the job
    });
    child.on('error', () => undefined); // a launcher that could not be started has no id, seen below
    child.stdin!.on('error', () => undefined); // it ended before it was told: its exit says so
    if (!child.pid || child.exitCode !== null) throw new Error('the launcher did not start');
    job.assign(child.pid);
  } catch (err) {
    // Not told to start anything: the end of its input ends it as well.
    child?.kill();
    child?.stdin?.destroy();
    job.close();
    throw new NotContained(messageOf(err));
  }
  child.stdin!.end(`${JSON.stringify({ file: command.file, args: command.args })}\n`);
  return { child, container: new ServerContainer(job) };
}

/** How long a job whose server is gone is watched before its handle is closed whatever it holds. */
const FINISH_MS = 30_000;

/** One server's job, and the handles JARVIS holds on its processes from the moment it is stopped. */
export class ServerContainer {
  private readonly held = new Map<number, HeldProcess>();
  private readonly denied = new Set<number>();
  private told = false;
  private closed = false;
  private finishing = false;
  /** Once true, always true: a job with no process can get none. */
  private empty = false;
  constructor(private readonly job: ProcessJob) {}

  /** Whether the process with this id is in the job now. */
  has(pid: number): boolean { return !this.closed && this.job.pids().includes(pid); }

  /** Takes a handle on each process of the job not held yet; how many were new. */
  private hold(): number {
    let fresh = 0;
    for (const pid of this.job.pids()) {
      if (this.held.has(pid) || this.denied.has(pid)) continue;
      const h = this.job.hold(pid);
      if (h === 'gone') continue;
      if (h === 'denied') this.denied.add(pid); else this.held.set(pid, h);
      fresh++;
    }
    return fresh;
  }

  /** Ends every process in the job. A handle on each is taken first, so its end can be confirmed. */
  terminate(): void {
    if (this.closed || this.empty) return;
    try { this.hold(); } catch { /* the stop matters more; ended() asks again */ }
    this.job.terminate();
    this.told = true;
  }

  /**
   * Whether the job is empty: Windows counts no process in it, and each one JARVIS holds has ended. The count alone
   * came up to 34 ms early (PR 1). Throws when Windows cannot be asked, or no longer (closed).
   */
  ended(): boolean {
    if (this.empty) return true;
    if (this.closed) throw new Error('it was closed before it was seen empty');
    if (this.job.active() > 0) {
      if (this.hold() > 0 && this.told) this.job.terminate(); // started while the others were being ended
      return false;
    }
    this.empty = [...this.held.values()].every((h) => h.ended());
    return this.empty;
  }

  /** Every process JARVIS took a handle on (or was refused one: `denied`), and whether it has ended (undefined: not known). */
  processes(): Array<{ pid: number; ended?: boolean; denied?: true }> {
    return [
      ...[...this.held].map(([pid, h]) => {
        if (this.empty) return { pid, ended: true };
        if (this.closed) return { pid };
        try { return { pid, ended: h.ended() }; } catch { return { pid }; }
      }),
      ...[...this.denied].map((pid) => ({ pid, denied: true as const })),
    ];
  }

  /** Closes the handles; Windows ends whatever is still in the job. */
  close(): void {
    if (this.closed) return;
    this.closed = true;
    for (const h of this.held.values()) h.close();
    this.job.close();
  }

  /** The server has ended: ends what it left running, and closes the job once it is empty. Does not wait, or keep JARVIS from exiting. */
  finish(): void {
    if (this.finishing || this.closed) return;
    this.finishing = true;
    const until = Date.now() + FINISH_MS;
    const look = () => {
      let over = Date.now() > until;
      try { over = this.ended() || over; } catch { over = true; }
      if (over) this.close(); else setTimeout(look, 50).unref();
    };
    try { this.terminate(); } catch { this.close(); return; }
    look();
  }
}
