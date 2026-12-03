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
import { memoryManager } from '../memory/memoryManager.js';

// ─── mood and situation (step 3 of the owner's story plan, 2026-12-01) ───────

/** How the owner says they are: "I'm (so|really|…) <word>", "I feel …", "feeling …". */
const SELF = String.raw`(?:i am|i'm|im|i feel|i'm feeling|i am feeling|feeling|i was|i've been|i have been)\s+(?:(?:so|really|very|a bit|kind of|pretty|quite|too|a little|super)\s+)*`;
const MOODS: { kind: string; cue: RegExp; guidance: string }[] = [
  { kind: 'low', cue: new RegExp(String.raw`\b${SELF}(?:sad|down|low|upset|lonely|blue|heartbroken|depressed|unhappy|miserable|hurt)\b|\b(?:i had|i've had|i have had|had)\s+(?:a\s+|such a\s+)?(?:(?:really|very|pretty|so)\s+)?(?:bad|rough|hard|terrible|awful|tough|horrible)\s+day\b|\bcheer me up\b`),
    guidance: 'they seem low: make it gentle and warm, with a hopeful, comforting ending, and nothing that deepens the sadness' },
  { kind: 'stressed', cue: new RegExp(String.raw`\b${SELF}(?:stressed|anxious|worried|nervous|overwhelmed|tense|under pressure)\b`),
    guidance: 'they seem stressed: make it calm and reassuring, at a slow pace, with a peaceful ending' },
  { kind: 'sleep', cue: new RegExp(String.raw`\b(?:cannot|can not|can't|cant)\s+sleep\b|\b${SELF}(?:tired|exhausted|sleepy|worn out)\b|\bbedtime\b|\bbefore (?:i go to )?(?:bed|sleep)\b|\bgoing to (?:bed|sleep)\b|\bhelp me (?:fall asleep|sleep)\b`),
    guidance: 'it is for sleep: make it soothing, quiet and slow, with no cliffhanger or excitement at the end' },
  { kind: 'bored', cue: new RegExp(String.raw`\b${SELF}bored\b`),
    guidance: 'they are bored: make it lively and surprising, with a twist' },
  { kind: 'happy', cue: new RegExp(String.raw`\b${SELF}(?:happy|great|excited|cheerful|in a good mood)\b|\b(?:had|having) (?:a )?(?:great|good|wonderful) day\b`),
    guidance: 'they are in a good mood: make it upbeat and fun' },
  { kind: 'frustrated', cue: new RegExp(String.raw`\b${SELF}(?:angry|annoyed|frustrated|mad|irritated|furious)\b`),
    guidance: 'they seem frustrated: make it light and funny, without heavy conflict' },
  { kind: 'children', cue: /\b(?:for|to) (?:my |the |our )?(?:kids|children|son|daughter|child|toddler|little ones?|baby)\b/,
    guidance: 'it is for children: simple words, kind characters, nothing frightening' },
  // The owner's own situation ("I'm driving", "I'm in the car"), not a subject ("a story about driving lessons").
  { kind: 'driving', cue: /\b(?:i'm|i am|im|while i'm|while i am|while)\s+(?:driving|in the car|on the road)\b|\bon my (?:commute|drive)\b/,
    guidance: 'they are driving: easy to follow by ear, simple and clear, nothing that needs close attention' },
];
/** "not sad", "don't feel tired": a cue just after a negation does not count. */
const NEGATED = /\b(?:not|never|no longer|n't|dont|do not)\s+(?:\w+\s+){0,2}$/;
/** How long something the owner said still sets the mood. */
const RECENT_MS = 20 * 60_000;

export interface StoryMood { kinds: string[]; guidance: string; said: string }

function cuesIn(text: string): string[] {
  const t = text.toLowerCase().replace(/[\u2018\u2019]/g, "'");
  return MOODS.filter((m) => {
    const re = new RegExp(m.cue.source, 'g');
    for (let hit = re.exec(t); hit; hit = re.exec(t)) if (!NEGATED.test(t.slice(0, hit.index))) return true;
    return false;
  }).map((m) => m.kind);
}

/**
 * The owner's mood or situation for a story: from the request itself, or else
 * from the latest thing they said in the last 20 minutes (their words only,
 * never JARVIS's). Temporary: nothing is saved.
 */
export function moodOf(input: string, recent: { role: string; content: string; timestamp: number }[] = recentTurns(), now = Date.now()): StoryMood | null {
  let kinds = cuesIn(input);
  let said = input;
  if (!kinds.length) {
    const latest = recent.filter((m) => m.role === 'user' && now - m.timestamp <= RECENT_MS && m.content.trim() !== input.trim()).reverse()
      .find((m) => cuesIn(m.content).length);
    if (latest) { kinds = cuesIn(latest.content); said = latest.content; }
  }
  if (!kinds.length) return null;
  const guidance = kinds.map((k) => MOODS.find((m) => m.kind === k)!.guidance).join('; ');
  return { kinds, guidance, said: said.trim().slice(0, 160) };
}

/** The last few conversation turns, when the memory is up (it is optional here). */
function recentTurns(): { role: string; content: string; timestamp: number }[] {
  try { return memoryManager.getShortTerm(8); } catch { return []; }
}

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
  let instruction =
    `The owner asked for a ${what}. Length: ${length}. It will be read aloud: write plain sentences only, ` +
    'with no title, headings, lists, separators or emphasis marks, and no offer of a sequel or a follow-up at the end.';
  const mood = moodOf(input);
  if (mood) instruction += ` The owner's mood or situation: ${mood.guidance} (they said "${mood.said.replace(/"/g, "'")}").`;
  let prefs = '';
  try { prefs = preferenceContext(preferenceSubject(what)); } catch { /* the notes are optional here */ }
  const withPrefs = prefs
    ? `${instruction} Follow the owner's saved preferences below where they fit; what was asked now comes first.\n${prefs}`
    : instruction;
  return { kind, ...(sentences ? { sentences } : {}), what, instruction: withPrefs, maxSpoken };
}
