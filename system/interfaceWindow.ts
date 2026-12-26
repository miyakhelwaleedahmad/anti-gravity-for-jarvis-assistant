/**
 * system/interfaceWindow.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Opens the native window (interface/) when JARVIS starts, once its Control
 * Center is listening (system/ownProgram.ts: no shell, no key, no token).
 *
 * The program makes sure itself that only one window is open: when one is,
 * the new one ends at once and the open one connects again by itself. It
 * reads the Control Center's token from JARVIS's file, as when it is opened
 * by hand, and stays open when JARVIS stops.
 */

import { placesOf, startOwnProgram, switchedOn, type StartOptions } from './ownProgram.js';

export const INTERFACE_PROGRAMS = placesOf('jarvis-interface.exe');

export type WindowOptions = StartOptions;

/** JARVIS_INTERFACE=off keeps the window closed. On by default. */
export function interfaceWanted(env: NodeJS.ProcessEnv = process.env): boolean {
  return switchedOn('JARVIS_INTERFACE', env);
}

/** Whether the window was started. Never throws. */
export function openInterfaceWindow(o: WindowOptions): boolean {
  return startOwnProgram({
    places: INTERFACE_PROGRAMS,
    args: ['--with-jarvis'],
    offSwitch: 'JARVIS_INTERFACE',
    missing: '[Interface] No window to open: interface\\dist\\jarvis-interface.exe is not there (see interface/README.md).',
    failed: '[Interface] The window did not open',
    started: '[Interface] Opening the JARVIS window. JARVIS_INTERFACE=off in .env keeps it closed.',
  }, o);
}
