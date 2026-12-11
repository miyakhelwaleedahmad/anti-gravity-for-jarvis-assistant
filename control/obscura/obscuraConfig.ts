/**
 * control/obscura/obscuraConfig.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * How JARVIS starts Obscura (Phase D, owner-approved 2026-12-11): only as
 * `<JARVIS_OBSCURA_PATH> mcp`, the MCP server over stdio. Never `serve` (a CDP
 * server on 127.0.0.1:9222, the port JARVIS falls back to for Chrome), never
 * `--http`, `--port`, `--allow-private-network`, `--storage-dir`, `--identity`
 * or `--stealth`.
 *
 * The environment Obscura gets is the SDK's short list of safe variables
 * (PATH, TEMP, USERPROFILE, …; @modelcontextprotocol/client/stdio) and nothing
 * from here, so it never gets JARVIS's keys or OBSCURA_ALLOW_PRIVATE_NETWORK,
 * OBSCURA_STORAGE_DIR, OBSCURA_WEB_SEARCH, KEENABLE_API_KEY, OBSCURA_MCP_TOKEN.
 */

import * as fs from 'fs';
import * as path from 'path';

/** The protocol version Obscura v0.2.9 answers; the only one offered (legacy initialize handshake). */
export const OBSCURA_PROTOCOL_VERSION = '2024-11-05';

export const OBSCURA_LIMITS = Object.freeze({
  /** Spawn and handshake (the first run on the owner's PC took 3.0 s). */
  startTimeoutMs: 15_000,
  /** Stopped after this long without a call (owner: 5 minutes). */
  idleMs: 5 * 60_000,
  /** A call; above Obscura's own 30 s navigation limit, so its answer comes first. */
  callTimeoutMs: 40_000,
  /** Crashes in `crashWindowMs` after which Obscura stays off until the window has passed. */
  crashLimit: 3,
  crashWindowMs: 5 * 60_000,
});

export interface ObscuraCommand {
  readonly command: string;
  readonly args: readonly string[];
}

/** Why Obscura cannot be started as configured. */
export class ObscuraConfigError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'ObscuraConfigError';
  }
}

const NAMES = new Set(['obscura.exe', 'obscura']);

/** `<JARVIS_OBSCURA_PATH> mcp`, checked; frozen so nothing can add arguments. */
export function obscuraCommand(env: NodeJS.ProcessEnv = process.env): ObscuraCommand {
  const raw = env['JARVIS_OBSCURA_PATH']?.trim().replace(/^"(.*)"$/, '$1');
  if (!raw) {
    throw new ObscuraConfigError('Obscura is not set up: set JARVIS_OBSCURA_PATH in .env to the full path of obscura.exe.');
  }
  const file = path.resolve(raw);
  if (!NAMES.has(path.basename(file).toLowerCase())) {
    throw new ObscuraConfigError(`JARVIS_OBSCURA_PATH must point to obscura.exe, not ${path.basename(file)}.`);
  }
  let stat: fs.Stats;
  try { stat = fs.statSync(file); } catch {
    throw new ObscuraConfigError(`Obscura was not found at ${file} (JARVIS_OBSCURA_PATH).`);
  }
  if (!stat.isFile()) throw new ObscuraConfigError(`JARVIS_OBSCURA_PATH is a folder, not obscura.exe: ${file}.`);
  return Object.freeze({ command: file, args: Object.freeze(['mcp']) });
}
