/**
 * core/creativeRequest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The length of a story, poem, joke … the owner asked for, and how much of it
 * is spoken.
 *
 * On the owner's PC (2026-12-01) every reply was spoken for at most three
 * sentences (SPOKEN_MAX_SENTENCES), so "tell me a story about the moon" was
 * cut off with "I have printed the full details to the console". The owner
 * wants the length to follow the request: a full story, a small story, "in
 * ten sentences". Other replies keep the 3-sentence limit.
 *
 * The owner's saved likes and dislikes for that kind of piece (their Obsidian
 * notes, memory/memoryIntelligence.ts) go with the instruction, as data.
 */

import { normalizeVoiceInput } from './voiceInput.js';
import { CREATIVE_REQUEST } from './planningToolSelection.js';
import { preferenceContext } from '../memory/memoryIntelligence.js';

/** Which saved preferences a piece uses: stories, poems or jokes. */
function preferenceSubject(what: string): string {
  if (/^(?:joke|riddle)$/.test(what)) return 'joke';
  if (/^(?:poem|limerick|haiku|rhyme|song)$/.test(what)) return 'poem';
  return 'story';
}

export interface CreativeLength {
  kind: 'short' | 'medium' | 'full' | 'sentences';
  /** For kind "sentences": how many were asked for. */
  sentences?: number;
  /** What was asked for: story, poem, joke … */
  what: string;
  /** A system message for the model: the length, and plain spoken sentences. */
  instruction: string;
  /** How many sentences of the reply are spoken; the rest goes to the console. */
  maxSpoken: number;
}

/**
 * Number words up to forty: "thirteen", "twenty five", and "twenty-five",
 * which normalizeVoiceInput turns into "twentyfive" (review finding on PR #22).
 */
const UNITS = ['one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine'];
const TEENS = ['ten', 'eleven', 'twelve', 'thirteen', 'fourteen', 'fifteen', 'sixteen', 'seventeen', 'eighteen', 'nineteen'];
const TENS: Record<string, number> = { twenty: 20, thirty: 30, forty: 40 };
function numberWord(words: string): number {
  const tens = /^(twenty|thirty|forty)[\s-]*(\w*)$/.exec(words);
  if (tens) return TENS[tens[1]!]! + (tens[2] ? UNITS.indexOf(tens[2]) + 1 : 0);
  const teen = TEENS.indexOf(words);
  return teen >= 0 ? 10 + teen : UNITS.indexOf(words) + 1;
}
const NUMBER = `(?:twenty|thirty|forty)(?:[\\s-]*(?:${UNITS.join('|')}))?|${TEENS.join('|')}|${UNITS.join('|')}`;
const COUNT = new RegExp(`\\b(\\d{1,2}|${NUMBER})\\s+(?:short\\s+|long\\s+)?(?:sentences?|lines?)\\b`);
const NOUN = "(?:stor(?:y|ies)|poems?|jokes?|riddles?|songs?|limericks?|haikus?|tales?|fables?|rhymes?)";
/**
 * A length word counts only when it is said of the story: next to it ("a short
 * funny story"), "a long one", or "keep it short". In the subject it is not a
 * length: "a story about a little girl" is a medium story (review finding on PR #22).
 */
const saidOfTheStory = (words: string): RegExp => new RegExp(
  `\\b(?:${words})\\s+(?:[\\w'-]+\\s+){0,2}?${NOUN}\\b` +
  `|\\b(?:${words})\\s+one\\b` +
  `|\\b(?:keep|make)\\s+(?:it|this|that)\\s+(?:(?:really|very|quite|nice and)\\s+)?(?:${words})\\b`,
);
const SHORT = saidOfTheStory('short|shorter|quick|little|tiny|brief|small|mini');
const FULL = saidOfTheStory('full|long|longer|complete|whole|entire|detailed|big');
const SHORT_BY_NATURE = /^(joke|riddle|limerick|haiku|rhyme)$/;

/** The length asked for, or null when the request is not a story, poem, joke …. */
export function creativeLength(input: string): CreativeLength | null {
  const clean = normalizeVoiceInput(input).toLowerCase();
  const match = CREATIVE_REQUEST.exec(clean);
  if (!match) return null;
  const noun = match[2] ?? 'story';
  const what = /^stor/.test(noun) ? 'story' : noun.replace(/s$/, '');

  const count = COUNT.exec(clean);
  const asked = !count ? NaN : /^\d/.test(count[1]!) ? Number(count[1]) : numberWord(count[1]!);
  let kind: CreativeLength['kind'];
  let length: string;
  let maxSpoken: number;
  let sentences: number | undefined;
  if (Number.isFinite(asked) && asked >= 1 && asked <= 40) {
    kind = 'sentences'; sentences = asked;
    length = `exactly ${asked} sentence${asked === 1 ? '' : 's'}`;
    // + 2: the spoken count splits at every ". ", so "Mr. Moon" counts as two;
    // at exactly `asked`, such a story loses its end to the console note.
    maxSpoken = asked + 2;
  } else if (SHORT.test(clean) || SHORT_BY_NATURE.test(what)) {
    kind = 'short'; length = 'short, about 2 to 4 sentences'; maxSpoken = 6;
  } else if (FULL.test(clean)) {
    kind = 'full'; length = 'a complete one with a beginning, a middle and an end, up to about 25 sentences'; maxSpoken = 30;
  } else {
    kind = 'medium'; length = 'medium, about 5 to 8 sentences'; maxSpoken = 10;
  }
  const instruction =
    `The owner asked for a ${what}. Length: ${length}. It will be read aloud: write plain sentences only, ` +
    'with no title, headings, lists, separators or emphasis marks, and no offer of a sequel or a follow-up at the end.';
  let prefs = '';
  try { prefs = preferenceContext(preferenceSubject(what)); } catch { /* the notes are optional here */ }
  const withPrefs = prefs
    ? `${instruction} Follow the owner's saved preferences below where they fit; what was asked now comes first.\n${prefs}`
    : instruction;
  return { kind, ...(sentences ? { sentences } : {}), what, instruction: withPrefs, maxSpoken };
}
