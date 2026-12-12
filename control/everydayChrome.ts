/**
 * control/everydayChrome.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Shows a page JARVIS built (a site's search results) in the owner's everyday
 * Chrome (Phase F, owner's decision 3a of 2026-12-12).
 *
 * Like open_app's everyday Chrome (skills/automation/skill.ts, protected, not
 * changed): Chrome's own program with the address only, which hands it to the
 * running Chrome as a new tab. No JARVIS profile, no debugging port, nothing in
 * the owner's profile read, Chrome's window not hidden, and JARVIS's keys not
 * passed on (system/childEnv.ts).
 *
 * Only addresses the caller built: https, one of the hosts the caller names,
 * no user name or password, no port. open_app's allow-list
 * (security/openAppPolicy.ts) is unchanged, and an address the owner or a page
 * supplies is never opened here.
 */

import { spawn } from 'child_process';
import { findChrome } from './jarvisChrome.js';
import { childEnv } from '../system/childEnv.js';

/** Waiting for Chrome's launcher to hand the address over (as open_app does). */
const LAUNCHER_WAIT_MS = 1_500;

/** Seams for the tests. */
export const everydayChromeDeps = {
  findBinary: (): string | undefined => findChrome(process.env, process.platform),
  spawn: spawn as unknown as (cmd: string, args: string[], opts: Record<string, unknown>) => {
    on(event: string, fn: (...a: any[]) => void): unknown;
    unref(): void;
  },
  platform: (): NodeJS.Platform => process.platform,
};

export interface ShownPage { ok: boolean; error?: string }

/** Why `url` may not be shown here, or undefined when it may. */
export function shownPageProblem(url: string, hosts: readonly string[]): string | undefined {
  let u: URL;
  try { u = new URL(url); } catch { return 'not a web address'; }
  if (u.protocol !== 'https:') return 'only https addresses are opened';
  if (u.username || u.password) return 'an address with a user name or password is not opened';
  if (u.port) return 'an address with a port is not opened';
  if (!hosts.includes(u.hostname.toLowerCase())) return `${u.hostname} is not one of the sites JARVIS builds addresses for`;
  return undefined;
}

/** Opens `url` in the everyday Chrome; ok once Chrome's launcher took it. */
export function openShownPage(url: string, hosts: readonly string[]): Promise<ShownPage> {
  const problem = shownPageProblem(url, hosts);
  if (problem) return Promise.resolve({ ok: false, error: `Not opened: ${problem}.` });
  const binary = everydayChromeDeps.findBinary();
  if (!binary) return Promise.resolve({ ok: false, error: 'Your everyday Chrome was not found on this PC. Set JARVIS_CHROME_PATH in .env to the full path of chrome.exe.' });
  console.log(`[EverydayChrome] Showing ${url} in the everyday Chrome`);
  return new Promise((resolve) => {
    let settled = false;
    const answer = (r: ShownPage) => { if (!settled) { settled = true; clearTimeout(timer); resolve(r); } };
    const timer = setTimeout(() => answer({ ok: true }), LAUNCHER_WAIT_MS);
    try {
      const proc = everydayChromeDeps.spawn(binary, [url], { detached: true, stdio: 'ignore', shell: false, env: childEnv() });
      proc.on('error', (err: Error) => answer({ ok: false, error: `Chrome could not be started: ${err.message}` }));
      proc.on('exit', (code: number | null) => answer(code === 0 || code === null
        ? { ok: true }
        : { ok: false, error: `Chrome's launcher exited with code ${code}, so the page may not have opened.` }));
      proc.unref();
    } catch (err) {
      answer({ ok: false, error: `Chrome could not be started: ${err instanceof Error ? err.message : String(err)}` });
    }
  });
}
