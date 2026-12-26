/**
 * perception/windowsState.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * OPT-PS-1: Persistent PowerShell Session Manager
 *
 * BEFORE: A new powershell.exe process was spawned on EVERY poll (every 4s).
 *         Each spawn cost 200–800ms of process startup + profile load.
 *
 * AFTER:  A single persistent PowerShell process is kept alive.
 *         Commands are sent via stdin and results read from stdout.
 *         This eliminates spawn overhead — queries now cost ~5–30ms instead
 *         of 200–800ms.
 *
 * Savings: ~170–770ms per poll cycle, running every 4 seconds.
 *
 * Safety:
 *   - If the persistent process crashes, falls back to one-shot spawn.
 *   - Restart guard prevents infinite restart loops.
 *   - Process is unref()'d so it does not block graceful shutdown.
 *   - Demarcation tokens (END_OF_OUTPUT) separate responses in the stream.
 */

import { spawn, ChildProcess } from 'child_process';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { parseWindows, runPsFile, type WindowInfo } from './windowsProbe.js';
import { childEnv } from '../system/childEnv.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export interface ActiveWindowInfo {
  title: string;
  processName: string;
  pid: number;
  hwnd?: string;
}

export interface OpenAppInfo {
  name: string;
  pid: number;
  windowTitle: string;
  hwnd?: string;
}

export interface WindowsStateResult {
  activeWindow: ActiveWindowInfo;
  openApps: OpenAppInfo[];
  /**
   * Set when the window list could not be read, with the reason. The lists are
   * then empty because nothing was read, not because nothing is open (phase
   * A5a, TRA-07: "what's running" used to answer with an empty list).
   */
  unavailable?: string;
  /** When Windows was asked for these lists. A background poll can get an old result again. */
  readAt?: number;
}

const EMPTY_RESULT: WindowsStateResult = {
  activeWindow: { title: '', processName: '', pid: 0 },
  openApps: [],
};

/**
 * The open windows of a reading, or why they could not be read: an action never
 * takes "not read" for "no such window" (phase A5c, owner Q3; review C5).
 */
export function openAppsOrWhy(state: WindowsStateResult): OpenAppInfo[] {
  if (state.unavailable) throw new Error(`The open windows could not be read: ${state.unavailable}`);
  return state.openApps;
}

/** No windows, because none could be read: says why (A5a). */
function unavailableResult(reason: string): WindowsStateResult {
  return { activeWindow: { ...EMPTY_RESULT.activeWindow }, openApps: [], unavailable: reason };
}

// ── Persistent Session Manager ────────────────────────────────────────────────

const END_TOKEN = '__JARVIS_END__';

/**
 * PowerShell that prints the window state as JSON. The session appends its own
 * end-of-response line, tagged with the query's id.
 *
 * Two fixes here:
 *   - The process-id variable was `$pid`, which is PowerShell's read-only
 *     automatic variable `$PID`. Assigning it throws "Cannot overwrite variable
 *     PID because it is read-only or constant", the catch below swallowed it,
 *     and every poll returned an empty active window and no open apps.
 *   - Add-Type compiled the C# helper on every poll; it now compiles once per
 *     session.
 */
export const INLINE_SCRIPT = `
try {
  if (-not ('FastWinAPI' -as [type])) {
    Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class FastWinAPI {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Auto)] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int max);
}
"@ -ErrorAction SilentlyContinue
  }

  $hwnd = [FastWinAPI]::GetForegroundWindow()
  $procId = 0; [FastWinAPI]::GetWindowThreadProcessId($hwnd, [ref]$procId) | Out-Null
  $sb = New-Object System.Text.StringBuilder 512
  [FastWinAPI]::GetWindowText($hwnd, $sb, 512) | Out-Null
  $title = $sb.ToString()
  $proc = if ($procId -gt 0) { Get-Process -Id $procId -ErrorAction SilentlyContinue } else { $null }
  $activeWindow = @{ title=$title; processName=if($proc){$proc.Name}else{''}; pid=$procId; hwnd=$hwnd.ToString() }

  $openApps = @([System.Diagnostics.Process]::GetProcesses() | Where-Object { $_.MainWindowTitle } | Select-Object -First 20 | ForEach-Object {
    @{ name=$_.ProcessName; pid=$_.Id; windowTitle=$_.MainWindowTitle; hwnd=$_.MainWindowHandle.ToString() }
  })

  @{ activeWindow=$activeWindow; openApps=$openApps } | ConvertTo-Json -Depth 3 -Compress
} catch {
  @{ error = "$($_.Exception.Message)" } | ConvertTo-Json -Compress
}`;

/**
 * One query as one line of stdin.
 *
 * `-Command -` reads stdin like the interactive prompt: a statement that spans
 * several lines (the window query's try/catch) only runs after a blank line
 * (PowerShell/PowerShell#21808: "You still need the trailing newlines to
 * ensure PowerShell sees the end of the `}` and runs it"). None was sent, so
 * each query ran only when the next one arrived: on the owner's PC every
 * query timed out ("PS query timed out after 15000ms", then "still finishing
 * a slow query") and every reading came from the slower fresh PowerShell.
 *
 * As one complete line it runs as soon as the line ends, and `finally` writes
 * the end line even when the command fails.
 */
export function framedQuery(command: string, id: string): string {
  const encoded = Buffer.from(command, 'utf8').toString('base64');
  return `try { & ([ScriptBlock]::Create([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('${encoded}')))) } finally { Write-Output '${END_TOKEN}:${id}' }\n`;
}

/** Terminal control sequences PowerShell 7 writes around its output. */
const CONTROL_SEQUENCES = /\x1b\[[0-9;?]*[A-Za-z]/g;

/** The session is running another query, or still finishing one that timed out. */
export class PSBusyError extends Error {}

interface PendingQuery {
  id: string;
  resolve: (v: string) => void;
  reject: (e: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

export class PersistentPSSession {
  private proc: ChildProcess | null = null;
  private buffer = '';
  private current: PendingQuery | null = null;
  /**
   * Queries that timed out but are still running inside PowerShell (it runs
   * stdin commands one after another). Their output is discarded when it
   * arrives. Before, the late output was handed to the NEXT query, and new
   * queries queued up behind the slow one, so one slow poll became a run of
   * timeouts.
   */
  private stale = new Map<string, number>();
  private seq = 0;
  private restarting = false;
  private restartCount = 0;
  private readonly MAX_RESTARTS = 5;
  // The first query compiles the C# helper; on a busy PC (models loading at
  // startup) that took longer than the old 6 s allowance.
  private _firstQueryDone = false;
  /** The session's first query (the warm-up): its id and when it was sent. */
  private warmup: { id: string; sentAt: number } | null = null;

  constructor(
    private readonly exe = 'powershell',
    private readonly args: string[] = ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', '-'],
    private readonly firstQueryTimeoutMs = 15_000,
    private readonly queryTimeoutMs = 4_000,
    /** A slow query still unfinished after this long means PowerShell is stuck. */
    private readonly staleLimitMs = 30_000,
    /**
     * The same for the session's first query, which starts PowerShell and
     * compiles the helper. On the owner's PC at a cold start (2026-12-04) it
     * took longer than 30 s while Whisper and the memory model loaded; the
     * session was killed and restarted, and the new one had to start and
     * compile again under the same load.
     */
    private readonly warmupStaleLimitMs = 120_000,
  ) {}

  start(): void {
    if (this.proc) return;
    this.restarting = false; // a fresh start re-enables crash recovery after stop()
    if (this.restartCount >= this.MAX_RESTARTS) {
      console.warn('[windowsState] Max PS restarts reached — falling back to one-shot mode.');
      return;
    }

    try {
      this.proc = spawn(this.exe, this.args, { stdio: ['pipe', 'pipe', 'pipe'], env: childEnv() });

      this.proc.unref();   // don't block Node.js exit
      // The process alone was not enough: its open stdin/stdout/stderr pipes
      // kept Node running after everything else had finished (a test, a
      // script, the Windows CI run of windowControlTest hung for 120 s). A
      // query in flight stays alive through its own timeout timer.
      for (const stream of [this.proc.stdin, this.proc.stdout, this.proc.stderr]) {
        (stream as unknown as { unref?: () => void } | null)?.unref?.();
      }
      this.buffer = '';
      this.stale.clear();
      this._firstQueryDone = false;
      this.warmup = null;

      this.proc.stdout?.on('data', (chunk: Buffer) => {
        this.buffer += chunk.toString();
        const token = new RegExp(`${END_TOKEN}:(\\d+)`);
        let m: RegExpExecArray | null;
        while ((m = token.exec(this.buffer)) !== null) {
          const text = this.buffer.substring(0, m.index).replace(CONTROL_SEQUENCES, '').trim();
          this.buffer = this.buffer.substring(m.index + m[0].length);
          const id = m[1]!;
          if (this.current && this.current.id === id) {
            const { resolve, timer } = this.current;
            clearTimeout(timer);
            this.current = null;
            resolve(text);
          } else {
            this.stale.delete(id); // late output of a query that timed out
          }
          if (this.warmup?.id === id) {
            const seconds = ((Date.now() - this.warmup.sentAt) / 1000).toFixed(1);
            this.warmup = null;
            if (Number(seconds) * 1000 > this.firstQueryTimeoutMs) {
              console.log(`[windowsState] PowerShell finished its first window query after ${seconds}s (it starts PowerShell and compiles a helper once); later queries are quick.`);
            }
          }
        }
      });

      this.proc.stderr?.on('data', (d: Buffer) => {
        const msg = d.toString().trim();
        // Ignore PS startup noise; only warn on actual errors
        if (msg && !msg.includes('WARNING') && !msg.includes('PSReadLine')) {
          console.warn('[windowsState] PS stderr:', msg.substring(0, 120));
        }
      });

      this.proc.on('exit', () => {
        this.proc = null;
        this.buffer = '';
        this.stale.clear();
        if (this.current) {
          const { reject, timer } = this.current;
          clearTimeout(timer);
          this.current = null;
          reject(new Error('PowerShell session exited unexpectedly.'));
        }
        if (!this.restarting) {
          this.restarting = true;
          this.restartCount++;
          setTimeout(() => {
            this.restarting = false;
            console.warn(`[windowsState] PS session restarting (attempt ${this.restartCount}/${this.MAX_RESTARTS})...`);
            this.start();
          }, 2000).unref?.();
        }
      });

      this.proc.on('error', (err) => {
        console.warn('[windowsState] PS spawn error:', err.message);
        this.proc = null;
        this.buffer = '';
        // Fail a query already sent rather than letting it wait out its timeout.
        if (this.current) {
          const { reject, timer } = this.current;
          clearTimeout(timer);
          this.current = null;
          reject(new Error(`PowerShell could not be started: ${err.message}`));
        }
      });

      console.log('[windowsState] OPT-PS-1: Persistent PowerShell session started.');
    } catch (err: any) {
      console.warn('[windowsState] Could not start persistent PS session:', err.message);
      this.proc = null;
      this.buffer = '';
    }
  }

  stop(): void {
    if (this.proc) {
      this.restarting = true; // a deliberate stop is not a crash to recover from
      this.proc.stdin?.end();
      this.proc.kill('SIGTERM');
      this.proc = null;
      this.buffer = '';
    }
  }

  isAlive(): boolean {
    return this.proc !== null && this.proc.exitCode === null;
  }

  /**
   * Run a query in the persistent session and return its stdout.
   * Rejects after the timeout if the query's end line has not arrived, and with
   * PSBusyError while an earlier query that timed out is still running.
   */
  query(command: string, timeoutMs?: number): Promise<string> {
    if (!this.isAlive()) {
      return Promise.reject(new Error('PS session not alive'));
    }
    if (this.current) {
      return Promise.reject(new PSBusyError('PS session busy'));
    }
    if (this.stale.size > 0) {
      const oldest = Math.min(...this.stale.values());
      // The warm-up may take longer before PowerShell counts as stuck.
      const limit = this.warmup && this.stale.has(this.warmup.id) ? Math.max(this.staleLimitMs, this.warmupStaleLimitMs) : this.staleLimitMs;
      if (Date.now() - oldest > limit) {
        console.warn(`[windowsState] PowerShell has not finished a query in ${limit / 1000}s — restarting the session.`);
        this.proc?.kill('SIGTERM'); // the exit handler restarts it
      }
      return Promise.reject(new PSBusyError('PS session still finishing a slow query'));
    }

    const id = String(++this.seq);
    const effectiveTimeout = timeoutMs ?? (this._firstQueryDone ? this.queryTimeoutMs : this.firstQueryTimeoutMs);
    if (!this._firstQueryDone) this.warmup = { id, sentAt: Date.now() };
    this._firstQueryDone = true;

    return new Promise<string>((resolve, reject) => {
      const timer = setTimeout(() => {
        if (this.current?.id !== id) return;
        this.current = null;
        this.stale.set(id, Date.now());
        reject(new Error(this.warmup?.id === id
          ? `PS query timed out after ${effectiveTimeout}ms (the first query: PowerShell is still starting; it is left to finish)`
          : `PS query timed out after ${effectiveTimeout}ms`));
      }, effectiveTimeout);
      this.current = { id, resolve, reject, timer };
      this.proc!.stdin!.write(framedQuery(command, id), 'utf8');
    });
  }

  /**
   * query(), but waits up to waitMs while the session is busy instead of
   * being refused, for callers that need the current state.
   */
  async queryWhenFree(command: string, waitMs: number): Promise<string> {
    const deadline = Date.now() + waitMs;
    for (;;) {
      try {
        return await this.query(command);
      } catch (err) {
        if (!(err instanceof PSBusyError) || Date.now() >= deadline) throw err;
        await new Promise((r) => setTimeout(r, 100));
      }
    }
  }
}

// Singleton persistent session
export const psSession = new PersistentPSSession();

// Auto-start on module load
psSession.start();

// ── Public API ────────────────────────────────────────────────────────────────

/** Last successful result, returned to background polls while the session is busy. */
let lastGood: WindowsStateResult = unavailableResult('the window list has not been read yet');
let lastLoggedError = '';
let lastLoggedAt = 0;
let suppressedErrors = 0;

/** One line per distinct failure, then at most once a minute — not every poll. */
function logPollFailure(message: string): void {
  const now = Date.now();
  if (message !== lastLoggedError || now - lastLoggedAt > 60_000) {
    const repeats = suppressedErrors > 0 ? ` (${suppressedErrors} more since the last report)` : '';
    console.warn(`[windowsState] Poll failed (non-fatal): ${message}${repeats}`);
    lastLoggedError = message;
    lastLoggedAt = now;
    suppressedErrors = 0;
  } else {
    suppressedErrors++;
  }
}

/**
 * A window handle as "0x" + hex: the form findHwnd() recognises and
 * win_automate.ps1 expects (it parses -Hwnd as base 16). The persistent
 * session prints IntPtr.ToString(), which is decimal, so handle 1311204 was
 * read as 0x1311204 — another handle, usually no window at all — and close or
 * focus silently did nothing, or hit a different window.
 */
export function normalizeHwnd(value: unknown): string {
  const s = String(value ?? '').trim();
  let n: number;
  if (/^0x[0-9a-f]+$/i.test(s)) n = parseInt(s.slice(2), 16);
  else if (/^\d+$/.test(s)) n = Number(s);
  else return '';
  return Number.isSafeInteger(n) ? `0x${n.toString(16).toUpperCase()}` : '';
}

export interface WindowsStateOptions {
  /**
   * Background polling: while the session is busy, return the last result
   * instead of waiting. Actions leave this off so they never act on an old
   * window list (closing the window that WAS active, not the one that is).
   */
  allowStale?: boolean;
  /** How long an action waits for a busy session before giving up. */
  waitMs?: number;
}

const ACTION_WAIT_MS = 5_000;
/** How long an action waits for a window list from a fresh PowerShell. */
const FRESH_LIST_TIMEOUT_MS = 15_000;

/**
 * The visible windows, read by a fresh PowerShell (the windows reading of
 * pnpm verify:windows), for an action the persistent session cannot answer.
 * On the owner's PC the session was busy for 10-30 s at a time, and "maximize
 * the notepad" failed with "Window matching notepad not found" while Notepad
 * was open. Tests stand in for it.
 */
export const freshWindowList = {
  read: async (): Promise<WindowInfo[]> => {
    const r = await runPsFile('probe', { JARVIS_PROBE_SECTION: 'windows' }, FRESH_LIST_TIMEOUT_MS);
    if (!r.ok) throw new Error(String(r.error ?? 'no reason given').slice(0, 160));
    return parseWindows(r);
  },
};

/** A current list for an action, without the session. No active window: that reading is the session's. */
async function freshStateForAction(reason: string): Promise<WindowsStateResult> {
  try {
    const windows = await freshWindowList.read();
    console.warn(`[windowsState] ${reason} — read ${windows.length} window(s) with a fresh PowerShell instead.`);
    return {
      activeWindow: { ...EMPTY_RESULT.activeWindow },
      openApps: windows.map((w) => ({ name: w.process, pid: w.pid, windowTitle: w.title, hwnd: w.hwnd })),
    };
  } catch (err) {
    const why = `no current window list for an action: ${reason}; a fresh one failed too: ${err instanceof Error ? err.message : String(err)}`;
    logPollFailure(why);
    return unavailableResult(why);
  }
}

export async function getWindowsState(
  options: WindowsStateOptions = {},
  session: PersistentPSSession = psSession,
): Promise<WindowsStateResult> {
  try {
    let stdout: string;
    const readAt = Date.now();

    if (session.isAlive()) {
      // OPT-PS-1: Use persistent session — no new process spawn
      // PHASE3-PS-1: timeout handled by session.query() adaptive logic
      stdout = options.allowStale
        ? await session.query(INLINE_SCRIPT)
        : await session.queryWhenFree(INLINE_SCRIPT, options.waitMs ?? ACTION_WAIT_MS);
    } else {
      // Fallback: one-shot spawn (original behaviour)
      const scriptPath = path.join(__dirname, 'get_windows_state.ps1');
      const { execa } = await import('execa');
      const result = await execa('powershell', [
        '-NonInteractive',
        '-NoProfile',
        '-ExecutionPolicy', 'Bypass',
        '-File', scriptPath,
      ], { reject: false, timeout: 2000, env: childEnv(), extendEnv: false }); // PHASE3-PS-1: 3000→2000ms one-shot fallback

      const code = result.exitCode ?? 'null/undefined';
      if (result.exitCode !== 0 || !result.stdout) {
        throw new Error(result.stderr?.trim() || `PowerShell exited with code ${code}`);
      }
      stdout = result.stdout.trim();
    }

    if (!stdout) return unavailableResult('PowerShell returned no window list');

    const parsed = JSON.parse(stdout);
    // "It could not be read" is not "nothing is open"; an action then reads the windows another way (below).
    if (typeof parsed.error === 'string') throw new Error(`PowerShell could not read the windows: ${parsed.error.slice(0, 160)}`);

    const openApps = Array.isArray(parsed.openApps)
      ? parsed.openApps
      : parsed.openApps
        ? [parsed.openApps]
        : [];

    lastGood = {
      readAt,
      activeWindow: {
        title:       parsed.activeWindow?.title       || '',
        processName: parsed.activeWindow?.processName || '',
        pid:         Number(parsed.activeWindow?.pid  || 0),
        hwnd:        normalizeHwnd(parsed.activeWindow?.hwnd),
      },
      openApps: openApps.map((app: any) => ({
        name:        app.name        || '',
        pid:         Number(app.pid  || 0),
        windowTitle: app.windowTitle || '',
        hwnd:        normalizeHwnd(app.hwnd),
      })),
    };
    return lastGood;

  } catch (err: any) {
    if (err instanceof PSBusyError) {
      // A background poll keeps the last state. An action never acts on a
      // window list that may no longer be true: it reads a fresh one, or
      // gets nothing and fails ("no window found").
      if (options.allowStale) return lastGood;
      return freshStateForAction(err.message);
    }
    if (!options.allowStale) return freshStateForAction(err.message);
    logPollFailure(err.message);
    return unavailableResult(String(err?.message ?? err));
  }
}
