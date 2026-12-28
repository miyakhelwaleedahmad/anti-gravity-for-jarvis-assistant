/**
 * core/voiceApprovalListen.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Answering an approval by voice through the microphone (owner's PC,
 * 2026-12-05 and 2026-12-06).
 *
 * The wake-word listener forwards speech without "Jarvis" only in a follow-up
 * window, which JARVIS opened only when idle. While a request waits for its
 * approval JARVIS is not idle, so "approve" was heard and dropped, and the
 * request timed out. A wake word while JARVIS is busy interrupts it, so
 * "Jarvis, approve" stopped the task and cancelled the approval.
 *
 * jarvis.ts uses these two once the gate (security/approvalGate.ts) is
 * listening for a spoken answer: the wake-word listener forwards speech for
 * the rest of the answer time, and a wake word starts the answer instead of
 * interrupting.
 */

import { classifyVoiceAnswer, type ApprovalDecision } from '../security/approvalRequest.js';

export interface AnswerWindow {
  /** Spoken answers count from here (JARVIS has finished asking). */
  from: number;
  /** …until here. */
  until: number;
}

/** Seconds to forward speech without the wake word: to the end of the answer window, rounded up. */
export function answerListenSeconds(w: AnswerWindow, now = Date.now()): number {
  return Math.max(1, Math.ceil((w.until - Math.max(now, w.from)) / 1000));
}

export interface WakeDuringApprovalDeps {
  /** The open answer window, if an approval is waiting for a spoken answer. */
  window: () => AnswerWindow | undefined;
  /** STT listens for the answer (the wake word came alone). */
  startListening: () => void;
  log: (message: string) => void;
  now?: () => number;
}

/**
 * A wake word heard while an approval waits for a spoken answer is the start
 * of the answer, not an interruption. True when it was taken so: with words
 * after it, wakeWords.py sends them next and the gate reads them; alone, STT
 * listens for the answer. False (no window open): the caller handles it as
 * before.
 */
export function wakeWordDuringApproval(hasCommand: boolean, deps: WakeDuringApprovalDeps): boolean {
  const w = deps.window();
  const now = deps.now?.() ?? Date.now();
  if (!w || now > w.until) return false;
  if (hasCommand) {
    deps.log('[JARVIS] Wake word during an approval: the words after it are the answer, not an interruption.');
    return true;
  }
  deps.log('[JARVIS] Wake word during an approval: listening for the answer, not an interruption.');
  deps.startListening();
  return true;
}

/** The words after a wake word follow it at once (wakeWords.py); later ones are not its words. */
export const HELD_WAKE_MS = 5_000;

/**
 * "Jarvis …" heard while JARVIS is still asking for an approval (`asking`:
 * approvalGate.stillAsking()). It used to interrupt at once, which stopped the
 * task and cancelled the approval: on the owner's PC (2026-12-24) the words
 * were "approved approved". True: wait for the words, which come next; an
 * early "approve" is left out (earlyApproval), any others interrupt then.
 * "Jarvis" alone interrupts as before.
 */
export function wakeWordWhileAsking(hasCommand: boolean, asking: boolean, log: (message: string) => void): boolean {
  if (!asking || !hasCommand) return false;
  log('[JARVIS] Wake word while asking for an approval: its words decide whether it is an interruption.');
  return true;
}

/** So long after a yes, "Jarvis" is probably that yes once more. */
const ONCE_MORE_MS = 10_000;

/**
 * The owner has just said yes (`last`: approvalGate.recentDecisions(1)). Said
 * once more with "Jarvis", the yes used to interrupt what it had started: the
 * camera stopped after three seconds (owner's PC, 2026-12-28). The words are
 * waited for, as while JARVIS asks: "approve" stops nothing, any others interrupt.
 */
export function justApproved(last: readonly ApprovalDecision[], now = Date.now()): boolean {
  const d = last.at(-1);
  const ago = d ? now - d.at : -1;
  return !!d?.approved && ago >= 0 && ago <= ONCE_MORE_MS;
}

/** Only approval words. Said before JARVIS has finished asking, or once more after the yes, they approve nothing and stop nothing. */
export function earlyApproval(text: string): boolean {
  return classifyVoiceAnswer(text) === 'approve';
}
