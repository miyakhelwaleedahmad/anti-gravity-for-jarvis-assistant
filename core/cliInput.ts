/**
 * core/cliInput.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Typed input with no words is not a request (owner's PC, 2026-12-07): a stray
 * "\" went to the model, which answered with a guess from an earlier
 * conversation. A letter or digit in any language counts as a word, so Urdu
 * text and "2+2" pass. Used by jarvis.ts's typed-input loop only.
 */

/** True when the text has no letter or digit in any language (only symbols or spaces). */
export function hasNoWords(text: string): boolean {
  return !/[\p{L}\p{N}]/u.test(String(text ?? ''));
}
