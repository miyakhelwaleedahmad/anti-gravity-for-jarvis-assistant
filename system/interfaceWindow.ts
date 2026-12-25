/**
 * system/interfaceWindow.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Opens the native window (interface/) when JARVIS starts, once its Control
 * Center is listening. JARVIS does not depend on it: whatever goes wrong here
 * is one line in the log.
 *
 * The program makes sure itself that only one window is open: when one is,
 * the new one ends at once and the open one connects again by itself.
 *
 * It is started from JARVIS's own folder only, without a shell, with the
 * filtered environment (system/childEnv.ts): no key and no token. It reads
 * the Control Center's token from JARVIS's file, as when it is opened by hand.
 * It stays open when JARVIS stops.
 */

import { spawn } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { childEnv } from './childEnv.js';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** Where the program can be, the one put there for the owner first. */
export const INTERFACE_PROGRAMS = [
  path.join('interface', 'dist', 'jarvis-interface.exe'),
  path.join('interface', 'dist', 'release', 'jarvis-interface.exe'),
] as const;

export interface WindowOptions {
  port: number;
  log: (message: string) => void;
  env?: NodeJS.ProcessEnv;
  platform?: NodeJS.Platform;
  repo?: string;
  start?: typeof spawn;
}

/** JARVIS_INTERFACE=off keeps the window closed. On by default. */
export function interfaceWanted(env: NodeJS.ProcessEnv = process.env): boolean {
  return !['off', '0', 'false', 'no'].includes(String(env['JARVIS_INTERFACE'] ?? '').trim().toLowerCase());
}

/** Whether the window was started. Never throws. */
export function openInterfaceWindow(o: WindowOptions): boolean {
  const env = o.env ?? process.env;
  if ((o.platform ?? process.platform) !== 'win32' || !interfaceWanted(env)) return false;
  const failed = (err: unknown) => o.log(`[Interface] The window did not open: ${err instanceof Error ? err.message : String(err)}. JARVIS is not affected.`);
  try {
    const repo = o.repo ?? REPO;
    const program = INTERFACE_PROGRAMS.map((p) => path.join(repo, p)).find((p) => fs.existsSync(p));
    if (!program) {
      o.log('[Interface] No window to open: interface\\dist\\jarvis-interface.exe is not there (see interface/README.md).');
      return false;
    }
    const child = (o.start ?? spawn)(program, ['--with-jarvis'], {
      cwd: repo,
      detached: true,
      stdio: 'ignore',
      shell: false,
      env: childEnv({ JARVIS_DATA_ROOT: env['JARVIS_DATA_ROOT'], JARVIS_CONTROL_CENTER_PORT: String(o.port) }, env),
    });
    child.on('error', failed);
    child.unref();
    o.log('[Interface] Opening the JARVIS window. JARVIS_INTERFACE=off in .env keeps it closed.');
    return true;
  } catch (err) {
    failed(err);
    return false;
  }
}
