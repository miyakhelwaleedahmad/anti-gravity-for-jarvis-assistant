/**
 * system/ownProgram.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Starts a program that belongs to JARVIS (its window, its self-aware layer)
 * from JARVIS's own folder: without a shell, on its own, and with the filtered
 * environment (system/childEnv.ts), so with no key and no token. JARVIS does
 * not depend on it: whatever goes wrong is one line in the log.
 */

import { spawn } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { childEnv } from './childEnv.js';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export interface StartOptions {
  /** The Control Center's port. */
  port: number;
  log: (message: string) => void;
  env?: NodeJS.ProcessEnv;
  platform?: NodeJS.Platform;
  repo?: string;
  start?: typeof spawn;
}

export interface OwnProgram {
  /** Where it can be in JARVIS's folder, the one put there for the owner first. */
  places: readonly string[];
  args: string[];
  /** The setting that keeps it closed. */
  offSwitch: string;
  /** Lines for the log. */
  missing: string;
  failed: string;
  started: string;
}

/** Where the Rust programs are put, and where they are when built here. */
export const placesOf = (program: string) => [
  path.join('interface', 'dist', program),
  path.join('interface', 'dist', 'release', program),
] as const;

export function switchedOn(offSwitch: string, env: NodeJS.ProcessEnv = process.env): boolean {
  return !['off', '0', 'false', 'no'].includes(String(env[offSwitch] ?? '').trim().toLowerCase());
}

/** Whether it was started. Never throws. */
export function startOwnProgram(p: OwnProgram, o: StartOptions): boolean {
  const env = o.env ?? process.env;
  if ((o.platform ?? process.platform) !== 'win32' || !switchedOn(p.offSwitch, env)) return false;
  const failed = (err: unknown) => o.log(`${p.failed}: ${err instanceof Error ? err.message : String(err)}. JARVIS is not affected.`);
  try {
    const repo = o.repo ?? REPO;
    const program = p.places.map((place) => path.join(repo, place)).find((file) => fs.existsSync(file));
    if (!program) {
      o.log(p.missing);
      return false;
    }
    const child = (o.start ?? spawn)(program, p.args, {
      cwd: repo,
      detached: true,
      stdio: 'ignore',
      shell: false,
      env: childEnv({ JARVIS_DATA_ROOT: env['JARVIS_DATA_ROOT'], JARVIS_CONTROL_CENTER_PORT: String(o.port) }, env),
    });
    child.on('error', failed);
    child.unref();
    o.log(p.started);
    return true;
  } catch (err) {
    failed(err);
    return false;
  }
}
