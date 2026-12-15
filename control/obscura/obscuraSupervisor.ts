/**
 * control/obscura/obscuraSupervisor.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * One Obscura process for JARVIS (Phase D, owner-approved 2026-12-11), spoken
 * to with the official MCP client (@modelcontextprotocol/client 2.4.0, pinned).
 *
 *  - Started on first use, never at JARVIS start-up; `obscura mcp` only
 *    (obscuraConfig.ts).
 *  - About 15 s after JARVIS starts, its program file is read once in the
 *    background (owner-approved 2026-12-13): launching blocks JARVIS while
 *    Windows reads it, 9-16 s from a busy disk on the owner's PC, 16 ms once it
 *    is cached. A start asked for during that read waits for it. Windows may
 *    drop the file from its cache later; later starts then block as before.
 *  - Handshake: the legacy `initialize` (the SDK's default mode), offering
 *    only 2024-11-05, the version Obscura v0.2.9 answers; no server/discover.
 *    A server answering another version is refused.
 *  - One call at a time: Obscura keeps one active tab and its state.
 *  - Stopped after 5 idle minutes, and when JARVIS exits: Obscura ends when its
 *    input closes, and an `exit` handler ends any process still running.
 *  - A call in flight when Obscura stops, or one JARVIS stops waiting for, is
 *    an unknown outcome (core/outcomeUnknown.ts): never sent again. Three
 *    crashes in five minutes keep Obscura off until that time has passed.
 *  - Only the 22 allowed tools are ever sent (obscuraAllowlist.ts), checked
 *    here as well as in the adapter: a call that bypasses the adapter is
 *    refused, and nothing reaches Obscura (PR #70 review, issue 7).
 *  - Messages from Obscura are read up to 10 MiB, the SDK's own default
 *    (obscuraConfig.ts); screenshots are kept under it by the adapter.
 */

import { Client, ProtocolError, SdkError, SdkErrorCode } from '@modelcontextprotocol/client';
import * as fs from 'fs';
import * as path from 'path';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';
import { OUTCOME_UNKNOWN_MARK } from '../../core/outcomeUnknown.js';
import { OBSCURA_ALLOWED_NAMES } from './obscuraAllowlist.js';
import { OBSCURA_LIMITS, OBSCURA_PROTOCOL_VERSION, obscuraCommand, type ObscuraCommand } from './obscuraConfig.js';

export type ObscuraErrorKind = 'config' | 'start' | 'stopped' | 'timeout' | 'off' | 'refused' | 'unclear';

/** Why an Obscura call did not complete. `outcomeUnknown`: it may have happened; never repeat it. */
export class ObscuraError extends Error {
  constructor(readonly kind: ObscuraErrorKind, message: string, readonly outcomeUnknown = false) {
    super(message);
    this.name = 'ObscuraError';
  }
}

export interface ObscuraTool { name: string; description?: string; inputSchema?: unknown }
export interface ObscuraContent { type: string; text?: string; data?: string; mimeType?: string }
export interface ObscuraCallResult { content?: ObscuraContent[]; isError?: boolean }

/** What a holder of the turn can do: Obscura's own tool list, and calls. */
export interface ObscuraTurn {
  readonly tools: readonly ObscuraTool[];
  call(name: string, args: Record<string, unknown>, timeoutMs?: number): Promise<ObscuraCallResult>;
}

export interface ObscuraSupervisorOptions {
  /** How to start Obscura; tests start a stand-in. Default: `<JARVIS_OBSCURA_PATH> mcp`. */
  command?: () => ObscuraCommand;
  startTimeoutMs?: number;
  idleMs?: number;
  callTimeoutMs?: number;
  crashLimit?: number;
  crashWindowMs?: number;
  /** A start that took this long is labelled "slow start" in the log (a label, not a limit). */
  slowStartMs?: number;
  now?: () => number;
  /** Reads the program file for the start-up read; tests hold it. Default: readProgramFile. */
  readProgram?: (file: string, signal?: AbortSignal) => Promise<number>;
  bootReadTimeoutMs?: number;
}

/** How the start-up read of the program file went. */
export interface ObscuraBootRead {
  outcome: 'read' | 'skipped' | 'failed' | 'timeout';
  ms: number;
  bytes?: number;
  reason?: string;
}

/** The start-up read reads this much at a time: the file is never held in memory whole. */
export const PROGRAM_READ_CHUNK_BYTES = 1024 * 1024;

/** Reads a file to its end in 1 MiB chunks on Node's thread pool, keeping nothing; resolves with the bytes read. */
export function readProgramFile(file: string, signal?: AbortSignal): Promise<number> {
  return new Promise((resolve, reject) => {
    let bytes = 0;
    const stream = fs.createReadStream(file, { highWaterMark: PROGRAM_READ_CHUNK_BYTES, signal });
    stream.on('data', (chunk) => { bytes += chunk.length; });
    stream.on('error', reject);
    stream.on('end', () => resolve(bytes));
  });
}

/**
 * How the last start went, for the log and the tests. Times are this.o.now()
 * values (ms); only durations, the stage and the existing error's first line
 * are kept: no command, arguments or environment.
 */
export interface ObscuraStartRecord {
  outcome: 'started' | 'timeout' | 'failed' | 'stopped';
  requestedAt: number;
  spawnedAt?: number;
  handshakeAt?: number;
  readyAt?: number;
  totalMs: number;
  /** Where a start that did not finish stopped. */
  stage?: 'spawn' | 'handshake' | 'tool list';
  reason?: string;
  /** How long stopping a start that did not finish took. */
  stopMs?: number;
  pid?: number;
  /** How long the start waited for the start-up read of the program file. */
  bootReadWaitMs?: number;
}

interface Live {
  client: Client;
  transport: StdioClientTransport;
  pid?: number;
  tools: ObscuraTool[];
  closed: boolean;
  stopRequested: boolean;
  started: boolean;
}

// Processes still running when JARVIS exits are ended here, whatever stopped
// JARVIS (a crash, process.exit, a signal handled elsewhere).
const livePids = new Set<number>();
let exitHookSet = false;
function setExitBackstop(): void {
  if (exitHookSet) return;
  exitHookSet = true;
  process.on('exit', () => {
    for (const pid of livePids) { try { process.kill(pid); } catch { /* already gone */ } }
  });
}

const seconds = (ms: number) => Math.round(ms / 100) / 10;
const alive = (pid: number | undefined): boolean => {
  if (!pid) return false;
  try { process.kill(pid, 0); return true; } catch { return false; }
};
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
// eslint-disable-next-line no-control-regex
const ANSI = /\u001b\[[0-9;]*m/g;

/** A Windows path (drive or share; folders may contain spaces, the last part may not). */
const WINDOWS_PATH = /(?:[A-Za-z]:|\\\\[^\\\s]+\\[^\\\s]+)\\(?:[^\\/:*?"<>|\r\n]+\\)*[^\\/:*?"<>|\r\n\s]+/g;
/** A POSIX path of two parts or more (not "and/or", not inside a web address). */
const POSIX_PATH = /(?<![\w.~:/])\/(?:[^/\r\n:"'()]+\/)+[^/\s:"'()]+/g;
const fileName = (p: string): string => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

/**
 * A start failure's text without private folders: each known path (the
 * Obscura program, JARVIS_OBSCURA_PATH), then any other absolute path, is
 * replaced by its file name ("spawn C:\\Tools\\obscura.exe ENOENT" →
 * "spawn obscura.exe ENOENT").
 */
export function withoutPrivatePaths(text: string, known: readonly string[] = []): string {
  let out = text;
  for (const p of [...new Set(known.filter((k) => k && k.length > 1))].sort((a, b) => b.length - a.length)) out = out.split(p).join(fileName(p));
  return out.replace(WINDOWS_PATH, fileName).replace(POSIX_PATH, fileName);
}

/** The paths a start failure may name: the configured Obscura program, as written and as resolved. */
function obscuraPaths(command?: string): string[] {
  const raw = process.env['JARVIS_OBSCURA_PATH']?.trim().replace(/^"(.*)"$/, '$1');
  return [command ?? '', raw ?? '', raw ? path.resolve(raw) : ''];
}

export class ObscuraSupervisor {
  private live?: Live;
  private starting?: { live?: Live; promise: Promise<Live> };
  private generation = 0;
  private crashes: number[] = [];
  private idleTimer?: NodeJS.Timeout;
  private queue: Promise<unknown> = Promise.resolve();
  private stderrLines = 0;
  /** The paths Obscura's own error output may name (cmd.exe echoes the program path on Windows). */
  private stderrPaths: readonly string[] = [];
  /** The last start, as logged (start timing). */
  lastStart?: ObscuraStartRecord;
  /** The start-up read of the program file, once per supervisor. */
  private programRead?: Promise<ObscuraBootRead>;
  private programReadRunning = false;
  /** Starts waiting for the start-up read; stop() ends their wait. */
  private readonly stopListeners = new Set<() => void>();
  lastBootRead?: ObscuraBootRead;
  private readonly o: Required<Omit<ObscuraSupervisorOptions, 'command'>> & { command: () => ObscuraCommand };

  constructor(options: ObscuraSupervisorOptions = {}) {
    this.o = {
      command: options.command ?? (() => obscuraCommand(process.env)),
      startTimeoutMs: options.startTimeoutMs ?? OBSCURA_LIMITS.startTimeoutMs,
      idleMs: options.idleMs ?? OBSCURA_LIMITS.idleMs,
      callTimeoutMs: options.callTimeoutMs ?? OBSCURA_LIMITS.callTimeoutMs,
      crashLimit: options.crashLimit ?? OBSCURA_LIMITS.crashLimit,
      crashWindowMs: options.crashWindowMs ?? OBSCURA_LIMITS.crashWindowMs,
      slowStartMs: options.slowStartMs ?? 10_000,
      now: options.now ?? Date.now,
      readProgram: options.readProgram ?? readProgramFile,
      bootReadTimeoutMs: options.bootReadTimeoutMs ?? OBSCURA_LIMITS.bootReadTimeoutMs,
    };
  }

  running(): boolean { return !!this.live && !this.live.closed; }
  pid(): number | undefined { return this.running() ? this.live?.pid : undefined; }

  /** Obscura's own tool list (starts Obscura when needed). */
  tools(): Promise<ObscuraTool[]> {
    return this.exclusive(async (turn) => [...turn.tools]);
  }

  /** Runs `fn` while no other call is made; Obscura is started first when needed. */
  exclusive<T>(fn: (turn: ObscuraTurn) => Promise<T>): Promise<T> {
    const run = async (): Promise<T> => {
      this.clearIdle();
      const live = await this.ensure();
      try {
        return await fn({ tools: live.tools, call: (name, args, timeoutMs) => this.callOn(live, name, args, timeoutMs) });
      } finally {
        this.armIdle();
      }
    };
    const result = this.queue.then(run, run);
    this.queue = result.then(() => undefined, () => undefined);
    return result;
  }

  /** Stops Obscura now (also one that is starting); waits until its process is gone. */
  async stop(): Promise<void> {
    this.generation++;
    this.clearIdle();
    for (const endWait of [...this.stopListeners]) endWait();
    const lives = [this.live, this.starting?.live].filter((l): l is Live => !!l);
    this.live = undefined;
    await Promise.all(lives.map((l) => this.closeLive(l)));
  }

  // ── The start-up read ──────────────────────────────────────────────────────

  /**
   * Reads the program file once, in the background, so Windows has it cached
   * when Obscura is launched. Never throws and never starts Obscura; a read
   * that fails or takes too long is a warning, and Obscura starts as before.
   */
  readProgramOnce(): Promise<ObscuraBootRead> {
    if (!this.programRead) {
      this.programReadRunning = true;
      this.programRead = this.readProgram().then((r) => {
        this.programReadRunning = false;
        this.lastBootRead = r;
        return r;
      });
    }
    return this.programRead;
  }

  private async readProgram(): Promise<ObscuraBootRead> {
    let file: string;
    try { file = this.o.command().command; } catch (err) {
      const reason = withoutPrivatePaths(String((err as Error)?.message ?? err), obscuraPaths()).split('\n')[0]!.slice(0, 160);
      console.log(`[Obscura] Start-up read skipped: ${reason}`);
      return { outcome: 'skipped', ms: 0, reason };
    }
    const name = fileName(file);
    const started = this.o.now();
    const ac = new AbortController();
    let timedOut = false;
    const timer = setTimeout(() => { timedOut = true; ac.abort(); }, this.o.bootReadTimeoutMs);
    try {
      const bytes = await this.o.readProgram(file, ac.signal);
      const ms = this.o.now() - started;
      console.log(`[Obscura] Read ${name} (${Math.round(bytes / (1024 * 1024))} MB) in the background in ${ms} ms, so Windows has it cached for the next start (it may drop it from its cache later).`);
      return { outcome: 'read', ms, bytes };
    } catch (err) {
      const ms = this.o.now() - started;
      if (timedOut) {
        console.warn(`[Obscura] The start-up read of ${name} did not finish within ${seconds(this.o.bootReadTimeoutMs)} s, so JARVIS stopped it; Obscura starts as before.`);
        return { outcome: 'timeout', ms };
      }
      const reason = withoutPrivatePaths(String((err as Error)?.message ?? err), obscuraPaths(file)).split('\n')[0]!.slice(0, 160);
      console.warn(`[Obscura] The start-up read of ${name} failed (${reason}); Obscura starts as before.`);
      return { outcome: 'failed', ms, reason };
    } finally {
      clearTimeout(timer);
    }
  }

  /**
   * A start asked for while the start-up read runs waits for it, without
   * blocking: launching during the read would read the file again while
   * JARVIS is blocked. stop() ends the wait; nothing is counted.
   */
  private async waitForProgramRead(gen: number, requestedAt: number): Promise<number | undefined> {
    if (!this.programReadRunning || !this.programRead) return undefined;
    let endWait!: () => void;
    const stopped = new Promise<void>((r) => { endWait = r; });
    this.stopListeners.add(endWait);
    try {
      await Promise.race([this.programRead, stopped]);
    } finally {
      this.stopListeners.delete(endWait);
    }
    const waited = this.o.now() - requestedAt;
    if (gen !== this.generation) {
      this.lastStart = { outcome: 'stopped', requestedAt, totalMs: waited, bootReadWaitMs: waited };
      throw new ObscuraError('start', 'Obscura was stopped while it was starting.');
    }
    return waited;
  }

  // ── Start-up ───────────────────────────────────────────────────────────────

  private async ensure(): Promise<Live> {
    if (this.live && !this.live.closed) return this.live;
    if (this.starting) return this.starting.promise;
    const now = this.o.now();
    this.crashes = this.crashes.filter((t) => now - t < this.o.crashWindowMs);
    if (this.crashes.length >= this.o.crashLimit) {
      const minutes = Math.max(1, Math.ceil((this.crashes[0]! + this.o.crashWindowMs - now) / 60_000));
      const window = Math.round(this.o.crashWindowMs / 60_000);
      throw new ObscuraError('off', `Obscura stopped ${this.crashes.length} times in ${window} minute${window === 1 ? '' : 's'}, `
        + `so JARVIS keeps it off for about ${minutes} more minute${minutes === 1 ? '' : 's'}; it was not started again.`);
    }
    const gen = this.generation;
    const starting: { live?: Live; promise: Promise<Live> } = { promise: Promise.resolve() as unknown as Promise<Live> };
    starting.promise = this.start(gen, starting).finally(() => { if (this.starting === starting) this.starting = undefined; });
    this.starting = starting;
    return starting.promise;
  }

  private async start(gen: number, holder: { live?: Live }): Promise<Live> {
    const requestedAt = this.o.now();
    const bootReadWaitMs = await this.waitForProgramRead(gen, requestedAt);
    const launchAt = this.o.now();
    let spawnedAt: number | undefined;
    let handshakeAt: number | undefined;
    let cmd: ObscuraCommand;
    try { cmd = this.o.command(); } catch (err) {
      throw new ObscuraError('config', withoutPrivatePaths((err as Error).message, obscuraPaths()));
    }
    const known = obscuraPaths(cmd.command);
    this.stderrPaths = known;
    // No `env`: the SDK passes only its short list of safe variables (obscuraConfig.ts).
    const transport = new StdioClientTransport({ command: cmd.command, args: [...cmd.args], stderr: 'pipe', maxBufferSize: OBSCURA_LIMITS.messageBytes });
    this.stderrLines = 0;
    transport.stderr?.on('data', (chunk: Buffer) => this.logStderr(chunk));
    const client = new Client({ name: 'jarvis', version: '2' }, { supportedProtocolVersions: [OBSCURA_PROTOCOL_VERSION] });
    const live: Live = { client, transport, tools: [], closed: false, stopRequested: false, started: false };
    holder.live = live;
    client.onclose = () => this.onClosed(live);

    let timer: NodeJS.Timeout | undefined;
    const limit = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new ObscuraError('start', `Obscura did not start within ${seconds(this.o.startTimeoutMs)} s, so JARVIS stopped it.`)), this.o.startTimeoutMs);
    });
    try {
      const connecting = client.connect(transport);
      connecting.catch(() => undefined);
      // The SDK starts the process synchronously inside connect(): the exit
      // backstop knows it from now on, not only after the handshake (review issue 4).
      this.notePid(live, transport.pid);
      // Spawned only when the process has an id (a missing program has none).
      if (live.pid) spawnedAt = this.o.now();
      await Promise.race([connecting, limit]);
      this.notePid(live, transport.pid);
      handshakeAt = this.o.now();
      if (gen !== this.generation) throw new ObscuraError('start', 'Obscura was stopped while it was starting.');
      const listing = client.listTools();
      listing.catch(() => undefined);
      live.tools = ((await Promise.race([listing, limit])).tools ?? []) as ObscuraTool[];
      if (gen !== this.generation) throw new ObscuraError('start', 'Obscura was stopped while it was starting.');
    } catch (err) {
      const failedAt = this.o.now();
      await this.closeLive(live);
      this.logFailedStart(err, gen, known, { requestedAt, launchAt, bootReadWaitMs, spawnedAt, handshakeAt, failedAt, stopMs: this.o.now() - failedAt, pid: live.pid });
      // A start that failed counts toward the stop limit (review issue 3);
      // one JARVIS stopped itself (stop() during the start) does not.
      if (gen === this.generation) this.crashes.push(this.o.now());
      if (err instanceof ObscuraError) throw err;
      throw new ObscuraError('start', `Obscura could not start: ${withoutPrivatePaths((err as Error).message, known)}`);
    } finally {
      clearTimeout(timer);
    }
    live.started = true;
    this.live = live;
    const readyAt = this.o.now();
    const totalMs = readyAt - requestedAt;
    this.lastStart = { outcome: 'started', requestedAt, spawnedAt, handshakeAt, readyAt, totalMs, pid: live.pid, bootReadWaitMs };
    const spawnMs = (spawnedAt ?? launchAt) - launchAt;
    const handshakeMs = (handshakeAt ?? readyAt) - (spawnedAt ?? launchAt);
    const waited = bootReadWaitMs !== undefined ? `waited ${bootReadWaitMs} ms for the start-up read, ` : '';
    const listMs = readyAt - (handshakeAt ?? readyAt);
    console.log(`[Obscura] Started (pid ${live.pid ?? '?'}, protocol ${OBSCURA_PROTOCOL_VERSION}, ${live.tools.length} tools listed) in ${totalMs} ms: `
      + `${waited}spawn ${spawnMs} ms, handshake ${handshakeMs} ms, tool list ${listMs} ms${totalMs >= this.o.slowStartMs ? ' (slow start)' : ''}.`);
    return live;
  }

  // ── Calls ──────────────────────────────────────────────────────────────────

  private async callOn(live: Live, name: string, args: Record<string, unknown>, timeoutMs = this.o.callTimeoutMs): Promise<ObscuraCallResult> {
    if (typeof name !== 'string' || !OBSCURA_ALLOWED_NAMES.has(name)) {
      throw new ObscuraError('refused', `"${String(name).slice(0, 60)}" is not on JARVIS's Obscura allow-list, so it was not sent to Obscura.`);
    }
    if (live.closed) throw this.stoppedDuring(name);
    try {
      return await live.client.callTool({ name, arguments: args }, { timeout: timeoutMs }) as ObscuraCallResult;
    } catch (err) {
      if (err instanceof SdkError && err.code === SdkErrorCode.RequestTimeout) {
        // A stuck Obscura would hold every later call to the same time limit:
        // it is stopped, the next call starts a fresh one, and the stop counts
        // toward the limit, so a page that keeps hanging cannot loop (review issue 5).
        this.crashes.push(this.o.now());
        console.warn(`[Obscura] ${name} did not answer within ${seconds(timeoutMs)} s; stopping Obscura (pid ${live.pid ?? '?'}), the next call starts it again.`);
        await this.closeLive(live);
        throw new ObscuraError('timeout', `${OUTCOME_UNKNOWN_MARK}: Obscura did not answer ${name} within ${seconds(timeoutMs)} s, so JARVIS stopped it; whether it happened is not known. It was not tried again.`, true);
      }
      if (live.closed || (err instanceof SdkError && (err.code === SdkErrorCode.ConnectionClosed || err.code === SdkErrorCode.NotConnected))) {
        throw this.stoppedDuring(name);
      }
      // Obscura's own JSON-RPC error answer (an unknown tool, bad arguments), or
      // one the SDK raised before sending: the call did not run, so it failed.
      const notSent = err instanceof SdkError && (err.code === SdkErrorCode.CapabilityNotSupported || err.code === SdkErrorCode.MethodNotSupportedByProtocolVersion);
      if (err instanceof ProtocolError || notSent) {
        return { isError: true, content: [{ type: 'text', text: `Error: ${(err as Error).message}` }] };
      }
      // Anything else came after the call was sent (an answer JARVIS cannot
      // read, a write that failed part way): it may have happened (review issue 6).
      const why = String((err as Error)?.message ?? err).split('\n')[0]!.slice(0, 160);
      throw new ObscuraError('unclear', `${OUTCOME_UNKNOWN_MARK}: JARVIS could not read Obscura's answer to ${name} (${why}), so it does not know whether it happened; it was not tried again.`, true);
    }
  }

  /** The log line and record of a start that did not finish (start timing). */
  private logFailedStart(err: unknown, gen: number, known: readonly string[], t: { requestedAt: number; launchAt: number; bootReadWaitMs?: number; spawnedAt?: number; handshakeAt?: number; failedAt: number; stopMs: number; pid?: number }): void {
    const totalMs = t.failedAt - t.requestedAt;
    const stage: ObscuraStartRecord['stage'] = t.handshakeAt !== undefined ? 'tool list' : t.spawnedAt !== undefined ? 'handshake' : 'spawn';
    const base = { requestedAt: t.requestedAt, spawnedAt: t.spawnedAt, handshakeAt: t.handshakeAt, totalMs, stage, stopMs: t.stopMs, pid: t.pid, bootReadWaitMs: t.bootReadWaitMs };
    if (gen !== this.generation) {
      this.lastStart = { ...base, outcome: 'stopped' };
      return;
    }
    const message = err instanceof Error ? err.message : String(err);
    const reason = withoutPrivatePaths(err instanceof ObscuraError ? message : `Obscura could not start: ${message}`, known).split('\n')[0]!.slice(0, 160);
    const timedOut = err instanceof ObscuraError && /did not start within/.test(message);
    this.lastStart = { ...base, outcome: timedOut ? 'timeout' : 'failed', reason };
    const where = [t.pid ? `pid ${t.pid}` : undefined, t.spawnedAt !== undefined ? `spawned after ${t.spawnedAt - t.launchAt} ms` : undefined].filter(Boolean).join(', ');
    console.warn(`[Obscura] Start failed after ${totalMs} ms at the ${stage}${where ? ` (${where})` : ''}: ${reason.replace(/\.$/, '')}. Stopping took ${t.stopMs} ms.`);
  }

  private notePid(live: Live, pid: number | null | undefined): void {
    if (!pid || live.pid === pid) return;
    live.pid = pid;
    livePids.add(pid);
    setExitBackstop();
  }

  private stoppedDuring(name: string): ObscuraError {
    return new ObscuraError('stopped', `${OUTCOME_UNKNOWN_MARK}: Obscura stopped while it was doing ${name}, so JARVIS does not know whether it happened; it was not tried again.`, true);
  }

  // ── Stopping ───────────────────────────────────────────────────────────────

  private onClosed(live: Live): void {
    if (live.closed) return;
    live.closed = true;
    if (live.pid) livePids.delete(live.pid);
    if (this.live === live) this.live = undefined;
    if (live.started && !live.stopRequested) {
      this.crashes.push(this.o.now());
      console.warn(`[Obscura] Stopped unexpectedly (pid ${live.pid ?? '?'}).`);
    }
  }

  /** End its input (Obscura exits on EOF), then the SDK's terminate and kill steps; make sure the process is gone. */
  private async closeLive(live: Live): Promise<void> {
    live.stopRequested = true;
    const pid = live.pid ?? live.transport.pid ?? undefined;
    await live.client.close().catch(() => undefined);
    await live.transport.close().catch(() => undefined);
    for (let i = 0; i < 40 && alive(pid); i++) await sleep(50);
    if (alive(pid)) { try { process.kill(pid!, 'SIGKILL'); } catch { /* gone */ } }
    for (let i = 0; i < 40 && alive(pid); i++) await sleep(50);
    if (pid) livePids.delete(pid);
    this.onClosed(live);
  }

  private clearIdle(): void {
    if (this.idleTimer) clearTimeout(this.idleTimer);
    this.idleTimer = undefined;
  }

  private armIdle(): void {
    this.clearIdle();
    if (!this.running()) return;
    this.idleTimer = setTimeout(() => {
      // Through the queue, so a call that just started is not cut off.
      this.queue = this.queue.then(async () => {
        if (this.running()) {
          console.log(`[Obscura] Stopped after ${Math.round(this.o.idleMs / 1000)} s without a call.`);
          await this.stop();
        }
      });
    }, this.o.idleMs);
    this.idleTimer.unref();
  }

  private logStderr(chunk: Buffer): void {
    for (const raw of chunk.toString('utf8').split(/\r?\n/)) {
      const line = raw.replace(ANSI, '').trim();
      if (!line || this.stderrLines >= 200) continue;
      this.stderrLines++;
      console.warn(`[Obscura] ${withoutPrivatePaths(line, this.stderrPaths).slice(0, 300)}`);
    }
  }
}

/** JARVIS's Obscura (started on first use). */
export const obscuraSupervisor = new ObscuraSupervisor();

/**
 * Schedules the start-up read of Obscura's program file, once, about 15 s
 * after JARVIS starts (jarvis.ts). The timer does not keep JARVIS running.
 */
export function scheduleObscuraBootRead(
  sup: ObscuraSupervisor = obscuraSupervisor,
  delayMs: number = OBSCURA_LIMITS.bootReadDelayMs,
  schedule: (fn: () => void, ms: number) => { unref?: () => unknown } = (fn, ms) => setTimeout(fn, ms),
): { unref?: () => unknown } {
  const timer = schedule(() => { void sup.readProgramOnce(); }, delayMs);
  timer.unref?.();
  return timer;
}
