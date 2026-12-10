/**
 * memory/factPolarity.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What a remembered fact is about, and which way round it is said, for both
 * memory stores: the second brain (memory/secondBrain.ts) and the long-term
 * fact list (memory/memoryManager.ts).
 *
 * Content words alone cannot tell "I am not vegetarian" from "I am
 * vegetarian": "not", "no" and "like" are stop words, and "don't" has no
 * content word at all. So a changed fact looked like the old one said again,
 * and the change was lost (owner's PC, 2026-12-05/06). negative() tells them
 * apart; sameSubjectOpposite() says when a new fact replaces an old one.
 */

const STOP = new Set(('the a an and or but if then than that this these those with without for from into onto over under about after before when while where what which who whom whose why how is are was were be been being have has had do does did can could should would will shall may might must not no yes you your yours i me my mine we our ours they them their it its he she his her him on in at by of to as so very just also more most less least some any each every all both either neither such only own same other another much many few lot lots really thing things there here again once note notes remember please jarvis sir okay today yesterday tomorrow time make made get got use used using want need like').split(' '));

/** Content words of a text, lowercased (≥ 4 letters, no stop words). */
export function terms(text: string): string[] {
  return (String(text).toLowerCase().match(/[a-z][a-z0-9-]{3,}/g) ?? []).filter((w) => !STOP.has(w));
}

/**
 * Whether a fact is said the other way round: an odd number of "not", "no",
 * "never", "nor", "cannot", "without", "n't", "dislike(s/d)", "hate(s/d)".
 * Underscores count as spaces, so save_relation's IS_NOT and DOES_NOT_LIKE
 * are read too.
 */
const NEGATION = /\b(?:not|no|never|nor|cannot|without|dislikes?|disliked|hates?|hated)\b|n['’]t\b/gi;
export function negative(text: string): boolean {
  return ((String(text).replace(/_/g, ' ').match(NEGATION) ?? []).length % 2) === 1;
}

/** Words about how the owner feels or that it changed, not what the fact is about. */
const STANCE_WORDS = new Set(['anymore', 'longer', 'nowadays', 'actually', 'still', 'stopped', 'started',
  'likes', 'liked', 'dislike', 'dislikes', 'disliked', 'hate', 'hates', 'hated', 'love', 'loves', 'loved', 'enjoy', 'enjoys', 'prefer', 'prefers']);

/**
 * What a fact is about: its content words without the stance words and the
 * words that say which way round it is ("never", "doesn't" → "does").
 */
export function topicSet(text: string): Set<string> {
  return new Set(terms(String(text).replace(/_/g, ' ').replace(NEGATION, ' ')).filter((w) => !STANCE_WORDS.has(w)));
}

export function jaccard(a: Set<string>, b: Set<string>): number {
  if (!a.size || !b.size) return 0;
  let inter = 0;
  for (const x of a) if (b.has(x)) inter++;
  return inter / (a.size + b.size - inter);
}

/**
 * The same subject said the other way round ("not vegetarian" /
 * "vegetarian", IS_NOT / IS, "dislike tea" / "like tea"): the newer one
 * replaces the older. Different subjects never do.
 */
export function sameSubjectOpposite(a: string, b: string): boolean {
  if (negative(a) === negative(b)) return false;
  const ta = topicSet(a);
  return ta.size > 0 && jaccard(ta, topicSet(b)) >= 0.8;
}
