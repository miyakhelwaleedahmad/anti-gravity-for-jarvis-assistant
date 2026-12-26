/**
 * system/mindProgram.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Starts the self-aware layer (interface/mind, a Rust program without a
 * window) when JARVIS starts, once its Control Center is listening
 * (system/ownProgram.ts: no shell, no key, no token).
 *
 * It reads its own key from JARVIS's file (system/mindFeed.ts), runs once at a
 * time, and ends by itself a minute after JARVIS is gone.
 */

import { placesOf, startOwnProgram, type StartOptions } from './ownProgram.js';

export const MIND_PROGRAMS = placesOf('jarvis-mind.exe');

/** Whether the layer was started. Never throws. JARVIS_MIND=off keeps it off. */
export function startMind(o: StartOptions): boolean {
  return startOwnProgram({
    places: MIND_PROGRAMS,
    args: [],
    offSwitch: 'JARVIS_MIND',
    missing: '[Mind] No self-aware layer: interface\\dist\\jarvis-mind.exe is not there (see interface/README.md).',
    failed: '[Mind] The self-aware layer did not start',
    started: '[Mind] The self-aware layer is starting. JARVIS_MIND=off in .env keeps it off.',
  }, o);
}
