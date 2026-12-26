/**
 * core/scene.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What is going on at the PC, as the self-aware layer sees it (interface/mind,
 * eyes.rs): the name of the program in front, whether the owner is there, and
 * whether something fills the screen. No title, no text, no picture. Kept for
 * as long as it is fresh, and nowhere else.
 *
 * Without the layer there is no scene, and nothing waits for one.
 */

export interface Scene {
  /** The program in front, or null: none, or one whose name is not told. */
  app: string | null;
  /** A program whose name is not told (a password manager). */
  private: boolean;
  owner: 'here' | 'away' | 'locked';
  fullScreen: boolean;
  /** Since when this program is in front, and the owner here, away or locked out; null: not told. */
  appSince: number | null;
  ownerSince: number | null;
  at: number;
}

let source: (() => Scene | undefined) | undefined;

/** Set by the Control Center while it serves the layer. */
export function knowScene(from: (() => Scene | undefined) | undefined): void { source = from; }
export function scene(): Scene | undefined { return source?.(); }

/**
 * Whether JARVIS may start to speak by itself now. Only for what the owner did
 * not ask for: an answer is never held back.
 */
export function goodMoment(s = scene()): boolean {
  return !s || (s.owner === 'here' && !s.fullScreen);
}

/**
 * Calls `then` at the next good moment: now, or when the owner is back or the
 * film is over. After an hour it is not called any more (false).
 */
export async function atAGoodMoment(then: () => void, waitMs = 60 * 60_000, lookMs = 5_000): Promise<boolean> {
  const until = Date.now() + waitMs;
  while (!goodMoment()) {
    if (Date.now() >= until) return false;
    await new Promise<void>((resolve) => { setTimeout(resolve, lookMs).unref(); });
  }
  then();
  return true;
}
