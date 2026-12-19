/**
 * system/startupGuard.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS does not start a second copy of itself (owner-approved, 2026-12-17).
 *
 * JARVIS's dev tool gives every server it starts (start_server) the variable
 * JARVIS_DEV_SERVER_ID (tools/devTools.ts, DEV_SERVER_MARKER), and everything
 * that server starts inherits it. A JARVIS that starts with it set was started
 * by a running JARVIS, directly or through other scripts or a program that
 * imports jarvis.ts: a second copy, which would compete with the first for its
 * bridge port, the microphone, the browser and the memory files. It stops
 * here, with exit code 78.
 *
 * jarvis.ts imports this module first. ES modules are evaluated in the order
 * of their imports, each one's own imports before it, so a first import that
 * imports nothing runs before any other module of JARVIS: before dotenv/config
 * reads the .env (an entry there cannot stop a manual start), and before
 * modules that create folders or open files as they load (control/actionAuditLog.ts
 * did, in the test without this guard). This module must keep importing nothing.
 *
 * Not a security check: the variable is not secret, and a program can remove
 * it from its environment. It stops an accidental second copy.
 */

export const STARTUP_MARKER = 'JARVIS_DEV_SERVER_ID';
/** EX_CONFIG: the start was refused because of how JARVIS was started. */
export const STARTUP_REFUSED_EXIT_CODE = 78;

/** Why this JARVIS must not start, or undefined (the marker absent or empty: a manual start). */
export function startupRefusal(env: Record<string, string | undefined>): string | undefined {
  return env[STARTUP_MARKER]
    ? `JARVIS was started by a server that JARVIS's dev tool started (${STARTUP_MARKER} is set): not starting a second copy of JARVIS.`
    : undefined;
}

const refusal = startupRefusal(process.env);
if (refusal) {
  process.stderr.write(`${refusal}\n`);
  process.exit(STARTUP_REFUSED_EXIT_CODE);
}
