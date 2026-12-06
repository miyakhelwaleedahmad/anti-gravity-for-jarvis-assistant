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
