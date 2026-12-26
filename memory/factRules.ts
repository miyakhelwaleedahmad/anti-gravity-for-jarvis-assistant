/**
 * memory/factRules.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Rules about remembered facts, without a model (phase 7 of the self-aware
 * plan). memory/memoryManager.ts keeps and searches the facts; here is decided
 *
 *   changesFact   whether a new fact takes the place of an older one: the same
 *                 thing said the other way round, or a new value of something
 *                 a person has only one of (home, name, birthday, …)
 *   fits          how well a fact answers a question, from its words
 *   rankFacts     what comes first, and what does not fit at all, so that
 *                 JARVIS can say "I don't know" instead of the nearest guess
 */

import { sameSubjectOpposite } from './factPolarity.js';

// ─── A new value ──────────────────────────────────────────────────────────────

/** Things one has only one of at a time, as save_relation or a sentence says them. */
const ONE_AT_A_TIME: ReadonlyArray<readonly [slot: string, relation: RegExp]> = [
  ['home', /^(?:lives?|living|resides?|moved|stays?)(?: now)? (?:in|at|to)$/],
  ['name', /^(?:is (?:named|called)|name is|is my name|has name)$/],
  ['born in', /^(?:was |is )?born in$/],
  ['birthday', /^(?:(?:was |is )?born on|birthday is|has birthday(?: on)?|date of birth is)$/],
  ['age', /^(?:age is|has age|is aged)$/],
  ['study', /^(?:studies|studying|study) at$/],
  ['favourite', /^(?:favou?rite [a-z ]{2,30} is|has favou?rite [a-z ]{2,30})$/],
];
const RELATION = /\b((?:lives?|living|resides?|moved|stays?)(?: now)? (?:in|at|to)|is (?:named|called)|name is|has name|(?:was |is )?born (?:on|in)|birthday is|has birthday(?: on)?|date of birth is|age is|has age|is aged|(?:studies|studying|study) at|favou?rite [a-z ]{2,30} is|has favou?rite [a-z]{2,20})\b/;

const plain = (text: string) => String(text).replace(/_/g, ' ').replace(/['’]s\b/g, '').replace(/[^\p{L}\p{N}\s-]/gu, ' ').replace(/\s+/g, ' ').trim().toLowerCase();
const OWNER = /^(?:the )?(?:user|owner|i|my|me|sir)?$/;

/** The same things as save_relation writes them, in capitals: "User FAVORITE_COLOR blue", "User HOME_CITY Lahore". */
const STORED = /^(\S.*?) ([A-Z]{2,}(?:_[A-Z]+)*) (\S.*)$/;
const STORED_SLOTS: ReadonlyArray<readonly [slot: string, relation: RegExp]> = [
  ['home', /^(?:(?:lives?|living|resides?|moved|stays?|located|home) (?:in|at|to)|home|home city|city|current city)$/],
  ['name', /^(?:name|named|called|full name)$/],
  ['born in', /^born in$/],
  ['birthday', /^(?:birthday|birthday on|born on|date of birth|birth date)$/],
  ['age', /^(?:age|aged)$/],
  ['study', /^(?:(?:studies|study|studying) at|university)$/],
];
/** "favourite colour" and "favorite color" are one thing. */
const spelled = (s: string): string => s.replace(/favourite/g, 'favorite').replace(/colour/g, 'color').trim();
/** Born in a place or in a year are two things, and neither is the birthday; living in a city and at an address too. */
const slotOf = (slot: string, relation: string, value: string): string => (slot === 'born in' ? (/\d/.test(value) ? 'birth year' : 'birthplace')
  : slot === 'home' && / at$/.test(relation) ? 'address' : slot);

function storedValue(fact: string): { who: string; slot: string; value: string } | undefined {
  const [, who, rel, what] = STORED.exec(fact.trim()) ?? [];
  if (!who || !rel || !what) return undefined;
  const relation = spelled(rel.toLowerCase().replace(/_/g, ' ')).replace(/^(?:has|is|was) (?:an? |the )?/, '').replace(/ is$/, '');
  const value = plain(what);
  const slot = /^favorite [a-z ]{2,30}$/.test(relation) ? relation : STORED_SLOTS.find(([, r]) => r.test(relation))?.[0];
  if (!slot || !value) return undefined;
  return { who: OWNER.test(plain(who)) ? 'owner' : plain(who), slot: slotOf(slot, relation, value), value };
}

/** "User LIVES_IN Lahore" → the owner's home is lahore. Undefined: not something one has only one of. */
export function oneValue(fact: string): { who: string; slot: string; value: string } | undefined {
  const text = plain(fact);
  if (/\b(?:not|never|used to|no longer|want|wants|would|will|before|formerly)\b/.test(text)) return undefined;
  const stored = storedValue(fact);
  if (stored) return stored;
  const m = RELATION.exec(text);
  if (!m) return undefined;
  const relation = m[1]!;
  const before = text.slice(0, m.index).trim();
  const value = text.slice(m.index + relation.length).trim();
  const found = ONE_AT_A_TIME.find(([, r]) => r.test(relation));
  if (!found || !value) return undefined;
  const what = found[0] === 'favourite' ? relation.replace(/^has |favou?rite| is$/g, '').trim() : '';
  return { who: OWNER.test(before) ? 'owner' : before, slot: what ? spelled(`favorite ${what}`) : slotOf(found[0], relation, value), value };
}

/** Why `newer` takes the place of `older`, or undefined when both can be true. */
export function changesFact(newer: string, older: string): string | undefined {
  if (sameSubjectOpposite(newer, older)) return 'opposite of a newer fact about the same subject';
  const a = oneValue(newer);
  const b = a && oneValue(older);
  if (!a || !b || a.who !== b.who || a.slot !== b.slot || a.value === b.value) return undefined;
  // "Lahore" and "Lahore, Pakistan" are the same place, said more exactly.
  if (` ${a.value} `.includes(` ${b.value} `) || ` ${b.value} `.includes(` ${a.value} `)) return undefined;
  return `a newer ${a.slot}`;
}

// ─── A question ───────────────────────────────────────────────────────────────

/** Words of a question that do not say what it is about. */
const ASKING = new Set(('a an the and or of to in on at by for with from is are was were be been am do does did have has had can could will would shall should may might must i me my mine you your yours he she it we they his her its our their this that these those what which who whom whose where when why how much many please jarvis sir tell know remember about say said again now today really just also there here user owner any some').split(' '));

/** Words that ask for the same thing. */
const SAME: readonly string[][] = [
  ['like', 'love', 'enjoy', 'prefer', 'favourite', 'favorite', 'fan'], ['dislike', 'hate'], ['live', 'home', 'reside', 'city', 'town', 'address', 'stay', 'move'],
  ['work', 'job', 'employ', 'company', 'employer', 'profession'], ['study', 'university', 'college', 'school', 'student'], ['born', 'birthday', 'birth'], ['age', 'old', 'year'],
  ['name', 'call'], ['wife', 'husband', 'spouse', 'married', 'marry'], ['brother', 'sister', 'sibling'], ['car', 'vehicle', 'drive'], ['eat', 'food', 'diet', 'vegetarian', 'vegan', 'meal', 'dish'],
  ['colour', 'color'], ['phone', 'mobile'], ['project', 'build', 'develop'], ['allergy', 'allergic'],
];
const GROUP = new Map(SAME.flatMap((group, i) => group.map((w) => [w, `#${i}`] as const)));

function stem(w: string): string {
  if (GROUP.has(w)) return w;
  for (const [end, put] of [['ies', 'y'], ['ying', 'y'], ['ing', ''], ['ing', 'e'], ['ied', 'y'], ['ed', ''], ['ed', 'e'], ['es', ''], ['s', '']] as const) {
    if (w.length - end.length < 2 || !w.endsWith(end)) continue;
    const s = w.slice(0, -end.length) + put;
    if (GROUP.has(s)) return s;
  }
  return w.length > 4 ? w.replace(/(?:ing|ed|es|s)$/, '') : w.replace(/s$/, '');
}

/** What a text is about: its words, each once, and for each the group of words that ask for the same thing. */
export function subjects(text: string): Map<string, string | undefined> {
  const out = new Map<string, string | undefined>();
  for (const w of plain(text).split(' ')) {
    if (w.length < 2 || ASKING.has(w)) continue;
    const s = stem(w);
    out.set(s, GROUP.get(s));
  }
  return out;
}

/** Other people: a question about one of them is not answered by a fact about someone else. */
const PEOPLE = new Set(['father', 'dad', 'mother', 'mom', 'mum', 'parent', 'brother', 'sister', 'sibling', 'wife', 'husband', 'spouse', 'son', 'daughter', 'child', 'children', 'kid',
  'uncle', 'aunt', 'cousin', 'friend', 'boss', 'teacher', 'neighbour', 'neighbor', 'doctor', 'dentist']);
/** A word that only asks for the same thing counts a little less than the word itself. */
const SAME_THING = 0.9;

/** How much of what is asked for is in the fact: 0 (nothing) to 1. A question about nothing in particular fits all. */
export function fits(question: string, fact: string): number {
  const asked = subjects(question);
  if (asked.size === 0) return 0.5;
  const has = subjects(fact);
  const groups = new Set(has.values());
  let n = 0;
  for (const [w, group] of asked) {
    const there = has.has(w) ? 1 : group && groups.has(group) ? SAME_THING : 0;
    if (!there && PEOPLE.has(w)) return 0;
    n += there;
  }
  return n / asked.size;
}

// ─── What comes first ─────────────────────────────────────────────────────────

/** Below this the search index found only the nearest text, not an answer. */
export const LEAST_SIMILAR = 0.35;
/** Below this too few of the asked-for words are in the fact. */
export const LEAST_FIT = 0.34;

/**
 * How much must fit. A list of search words ("vegetarian research cricket")
 * asks for several things: a fact with one of the words themselves answers a
 * part of it. In a question the words belong together.
 */
export function leastFit(question: string): number {
  const isList = !plain(question).split(' ').some((w) => ASKING.has(w));
  return isList ? Math.min(LEAST_FIT, 1 / Math.max(1, subjects(question).size)) : LEAST_FIT;
}

export interface Found<F> { fact: F; score: number }

/**
 * The facts that fit a question, the best first: by meaning and words first,
 * then the owner's own word, then importance and use, which only decide
 * between equals. Before, the order was importance and use alone, so a fact
 * used often came before the one that was asked for.
 */
export function rankFacts<F extends { fact: string; importance?: number; lastAccessed?: number; timestamp: number }>(
  question: string, found: ReadonlyArray<Found<F>>, fromOwner: (f: F) => boolean, now = Date.now(),
): Found<F>[] {
  const least = leastFit(question);
  return found
    .map(({ fact, score }) => ({ fact, meaning: score, words: fits(question, fact.fact) }))
    .filter((x) => x.meaning >= LEAST_SIMILAR || x.words >= least)
    .map((x) => {
      const days = (now - (x.fact.lastAccessed ?? x.fact.timestamp)) / 86_400_000;
      const small = 0.02 * Math.min(1, (x.fact.importance ?? 5) / 10) + 0.02 * Math.max(0, 1 - days / 30) + (fromOwner(x.fact) ? 0.05 : 0);
      return { fact: x.fact, score: Math.max(x.meaning, x.words) + small };
    })
    .sort((a, b) => b.score - a.score);
}
