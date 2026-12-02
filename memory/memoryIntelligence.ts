/**
 * memory/memoryIntelligence.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS's memory lifecycle on top of the second brain (memory/secondBrain.ts,
 * memory/vault.ts). The owner's Obsidian vault is the only store: this module
 * keeps no database of its own and writes nothing to jarvis_memory.json or the
 * vector index.
 *
 *   DETECT    detectMemory(): an owner's sentence → save / recall / forget /
 *             ask / none. Pure, no vault. Requests ("I'd like a story"),
 *             feedback on one story ("I liked that story"), questions and
 *             other subjects are not memories.
 *   EVALUATE  each candidate has a confidence; unsure or mixed words ("kind of",
 *             "like and dislike") → a question to the owner, nothing saved.
 *   CLASSIFY  a domain (the extension point, DOMAINS below) names its subjects
 *             and the existing second-brain space its notes go to.
 *   STORE     one readable note per preference in that space, with structured
 *             frontmatter (memory_domain, subject, stance, topic, status),
 *             written through the vault's rules (JARVIS-managed notes only),
 *             then read back: nothing is reported saved unless it is there.
 *   UPDATE    the same preference again → a "said again" line; the opposite
 *             stance → a new note, and the earlier one is marked superseded
 *             (kept, linked both ways). Unrelated notes are not touched.
 *   RETRIEVE  preferences() / preferenceContext(): active notes for a subject,
 *             the domain's general ones included, wrapped as data; superseded
 *             and forgotten notes never count (the second brain's search skips
 *             them too).
 *   MAINTAIN  maintain(): a duplicate is superseded by the newest; two active
 *             notes that disagree are reported and used by neither.
 *   FORGET    the note is marked forgotten (kept, nothing deleted): deleting
 *             a memory for good is the owner's decision, in Obsidian.
 *
 * Manual edits are honoured: every read goes back to the notes, so a deleted
 * note, a changed status or stance counts at once. The owner's own notes are
 * read but never changed.
 */

import { secondBrain as defaultBrain, type SecondBrain } from './secondBrain.js';
import { BRAIN_ROOT, contentId, safeName, type Note, type NoteMeta } from './vault.js';
import { untrusted } from '../security/untrustedText.js';
import { hasSecret } from '../security/redactor.js';

// ─── domains: the extension point ─────────────────────────────────────────────

export type Stance = 'like' | 'dislike';

export interface MemoryDomain {
  id: string;
  /** The second-brain space its notes go to (an existing category id). */
  space: string;
  /** Subjects and the words that name them; `plural` is used in readable text. */
  subjects: Record<string, { words: RegExp; plural: string }>;
  /** The subject that holds what applies to all the others ("I love science fiction"). */
  general: string;
  generalLabel: string;
  /** Topics that name the domain without one of its nouns. */
  generalTopics: RegExp;
  aliases: Record<string, string>;
}

/** Story, poem and joke preferences. Later domains (communication, work, …) add an entry here. */
export const CREATIVE: MemoryDomain = {
  id: 'creative',
  space: 'preferences',
  subjects: {
    story: { words: /\b(?:stor(?:y|ies)|tales?|fables?)\b/, plural: 'stories' },
    poem: { words: /\b(?:poems?|poetry|verses?|haikus?|limericks?|rhymes?)\b/, plural: 'poems' },
    joke: { words: /\b(?:jokes?|puns?|riddles?)\b/, plural: 'jokes' },
  },
  general: 'creative',
  generalLabel: 'stories, poems and jokes',
  generalTopics: /^(?:science fiction|fantasy|mystery|horror|romance|adventure|comedy|fairy tales|thriller|myth|legend|historical fiction|western|detective fiction)$/,
  aliases: { 'sci-fi': 'science fiction', 'scifi': 'science fiction', 'sci fi': 'science fiction', mysteries: 'mystery', thrillers: 'thriller', myths: 'myth', legends: 'legend', westerns: 'western' },
};

export const DOMAINS: readonly MemoryDomain[] = [CREATIVE];

// ─── DETECT and EVALUATE ──────────────────────────────────────────────────────

export interface MemoryCandidate {
  domain: string;
  subject: string;
  stance: Stance;
  /** Matching key words ("funny", "science fiction"); '' for the subject in general. */
  topic: string;
  /** Readable form ("funny stories", "stories about dragons"). */
  phrase: string;
  explicit: boolean;
  /** "anymore", "no longer", "now": the owner says this changed. */
  changed: boolean;
  confidence: number;
  /** The owner's words. */
  words: string;
}

export type MemoryIntent =
  | { op: 'save'; candidates: MemoryCandidate[] }
  | { op: 'recall'; domain: string; subject: string }
  | { op: 'forget'; domain: string; subject: string; topic?: string }
  | { op: 'ask'; question: string }
  | { op: 'none'; reason: string };

const MIN_CONFIDENCE = 0.7;

const LIKE_VERBS = ['like', 'love', 'enjoy', 'prefer', 'adore', 'fancy', 'am into', 'am a fan of', 'am a big fan of', 'am fond of'];
const DISLIKE_VERBS = ['dislike', 'hate', 'detest', 'loathe', 'cannot stand', 'do not like', 'do not love', 'do not enjoy', 'do not want',
  'no longer like', 'no longer enjoy', 'no longer love', 'no longer want', 'am not into', 'am not a fan of', 'am tired of', 'am sick of'];
const VERB_RE = new RegExp(`^i (?:really |also |still |actually |now |truly |do )*(${[...DISLIKE_VERBS, ...LIKE_VERBS].sort((a, b) => b.length - a.length).join('|')}) (.+)$`);
const REQUEST = /^i (?:would|will|want|wanna|need|feel like|could)\b/;
const HEDGES = /\b(?:kind of|sort of|maybe|perhaps|probably|i think|i guess|sometimes)\s+|,?\s*(?:i am )?not (?:really )?sure\b/g;
const SPECIFIC = /^(?:this|that|these|those|your|it|them|the)\b/;
/** Something the owner does with stories ("writing stories", "reading stories to my kids"), not the kind they want told. */
const ACTIVITY = /^(?:writing|reading|telling|listening to|hearing|making|making up|creating|sharing|collecting)\b/;
const CHANGED_TAIL = /\s+(?:any ?more|now|these days|nowadays|from now on|any longer)$/;
/** Words that start an action ("… and open notepad"): the preference ends before them (review finding on PR #23). */
const ACTION_START = 'open|close|play|tell|write|start|launch|search|show|set|turn|send|make|give|read|run|stop|check|find|look|put|create|delete|remind|call|email|take|go|pause|mute|minimi[sz]e|maximi[sz]e';
const CLAUSES = new RegExp(`\\s*(?:[,;]|\\.\\s|\\band then\\b|\\bthen\\b|\\band (?=(?:${ACTION_START})\\b))\\s*`);

/** The parts of one request: a comma, "then", or "and" before an action. */
export function splitClauses(text: string): string[] {
  return String(text).split(CLAUSES).map((p) => p.trim()).filter(Boolean);
}

/** Lowercase, contractions spelled out, the wake word and end punctuation dropped. */
function normalize(text: string): string {
  return String(text).toLowerCase().replace(/[‘’]/g, "'")
    .replace(/^(?:(?:hey|ok|okay)\s+)?jarvis[\s,.:!-]*/, '')
    .replace(/\b(?:do not|don'?t)\b/g, 'do not').replace(/\bdoesn'?t\b/g, 'does not')
    .replace(/\b(?:can'?t|can not)\b/g, 'cannot').replace(/\bwon'?t\b/g, 'will not')
    .replace(/^i'?m\b/, 'i am').replace(/^i'?d\b/, 'i would').replace(/^id like\b/, 'i would like')
    .replace(/[.!?]+\s*$/, '').replace(/\s+/g, ' ').trim();
}

function subjectWords(domain: MemoryDomain): string {
  return Object.values(domain.subjects).map((s) => s.words.source.replace(/^\\b\(\?:|\)\\b$/g, '')).join('|');
}

/** The subject named by a word ("story", "poems"), or the domain's general one for "creative" / nothing. */
export function subjectFrom(text: string, domain: MemoryDomain = CREATIVE): string | undefined {
  const t = normalize(text);
  for (const [id, s] of Object.entries(domain.subjects)) if (s.words.test(t)) return id;
  return /\b(?:creative|all|everything)\b/.test(t) ? domain.general : undefined;
}

/** What the owner likes or dislikes, from the words after the verb. */
function parseObject(raw: string, stance: Stance, words: string, explicit: boolean, changedVerb: boolean, domain: MemoryDomain): MemoryCandidate[] | 'specific' | undefined {
  let obj = raw.replace(/\s+(?:please|very much|a lot|so much)$/, '').trim();
  let changed = changedVerb;
  while (CHANGED_TAIL.test(obj)) { obj = obj.replace(CHANGED_TAIL, ''); changed = true; }
  obj = obj.replace(/\s+(?:please|very much|a lot|so much)$/, '').trim();
  if (!obj || SPECIFIC.test(obj) || ACTIVITY.test(obj)) return 'specific';
  const make = (subject: string, topic: string, phrase: string, confidence: number): MemoryCandidate =>
    ({ domain: domain.id, subject, stance, topic, phrase, explicit, changed, confidence: explicit ? 1 : confidence, words });
  let best: { id: string; index: number; length: number } | undefined;
  for (const [id, s] of Object.entries(domain.subjects)) {
    const m = new RegExp(s.words.source).exec(obj);
    if (m && (!best || m.index < best.index)) best = { id, index: m.index, length: m[0].length };
  }
  if (best) {
    const plural = domain.subjects[best.id]!.plural;
    const before = obj.slice(0, best.index).trim().replace(/^(?:(?:a lot of|lots of|any more|no more|more|all|any|some|most|good|great|nice|a|an)\s+)+/, '');
    const afterRaw = obj.slice(best.index + best.length).trim();
    const afterTopic = afterRaw.replace(/^(?:about|with|of|that have|that are|where|set in|featuring|on)\s+/, '').trim();
    const parts = before ? before.split(/\s*(?:,|\band\b|\bor\b)\s*/).map((p) => p.trim()).filter(Boolean) : [''];
    const out = parts.map((p) => make(best!.id, [p, afterTopic].filter(Boolean).join(' '), [p, plural, afterRaw].filter(Boolean).join(' '), 0.9));
    return out.every((c) => c.topic.length <= 60) ? out : undefined;
  }
  const genre = domain.aliases[obj] ?? obj;
  return domain.generalTopics.test(genre) ? [make(domain.general, genre, genre, 0.75)] : undefined;
}

function detectOne(clause: string, domain: MemoryDomain, explicitIn: boolean, unsure: boolean): MemoryIntent {
  let t = clause.trim();
  let explicit = explicitIn;
  // "remember (this preference) that I …": the owner asks for it explicitly.
  const rem = /^(?:please )?(?:remember|note|keep in mind|never forget)(?: (?:this|my|the) preference)?(?: that| is)? (i .+)$/.exec(t);
  if (rem) { t = rem[1]!; explicit = true; }
  const nouns = subjectWords(domain);
  const recall = new RegExp(`^(?:what|which)(?: kinds? of| sorts? of| types? of)? (${nouns}) do i (?:like|love|enjoy|prefer)$`).exec(t)
    ?? new RegExp(`^(?:what (?:are|is)|list|show(?: me)?|tell me) my (?:(${nouns}|creative) )?(?:preferences?|likes and dislikes|likes|tastes?)(?: for (${nouns}))?$`).exec(t)
    ?? new RegExp(`^what do i (?:like|prefer|enjoy) in (${nouns})$`).exec(t)
    ?? new RegExp(`^(?:do you (?:remember|know)|what do you know about) my (?:(${nouns}|creative) )?(?:preferences?|likes and dislikes|likes|tastes?)$`).exec(t);
  if (recall) return { op: 'recall', domain: domain.id, subject: subjectFrom(recall[1] ?? recall[2] ?? '', domain) ?? domain.general };
  const forgetAll = new RegExp(`^(?:please )?(?:forget|clear|erase|delete|remove|reset|wipe)(?: all)?(?: of)? (?:my|the) (?:(${nouns}|creative) )?(?:preferences|likes and dislikes|likes|dislikes|tastes?)(?: for (${nouns}))?$`).exec(t);
  if (forgetAll) return { op: 'forget', domain: domain.id, subject: subjectFrom(forgetAll[1] ?? forgetAll[2] ?? '', domain) ?? domain.general };
  const forgetOne = /^(?:please )?forget (?:that )?(i .+)$/.exec(t) ?? /^(?:please )?forget (?:about )?my (?:preference|like|dislike) for (.+)$/.exec(t);
  if (forgetOne) {
    const inner = /^i /.test(forgetOne[1]!) ? detectOne(forgetOne[1]!, domain, false, false) : undefined;
    const c = inner?.op === 'save' ? inner.candidates[0] : (() => { const p = parseObject(forgetOne[1]!, 'like', clause, false, false, domain); return Array.isArray(p) ? p[0] : undefined; })();
    if (c) return { op: 'forget', domain: domain.id, subject: c.subject, ...(c.topic ? { topic: c.topic } : {}) };
    return { op: 'none', reason: 'nothing to forget in this domain' };
  }
  if (REQUEST.test(t)) return { op: 'none', reason: 'a request, not a preference' };
  if (/^i (?:like|love|enjoy) and (?:dislike|hate|do not like)\b|^i (?:dislike|hate) and (?:like|love|enjoy)\b/.test(t)) {
    const obj = t.replace(/^i \w+ and (?:do not )?\w+ /, '');
    return { op: 'ask', question: `You said you both like and dislike ${obj}, sir. Which should I remember?` };
  }
  let stance: Stance | undefined;
  let object = '';
  let changedVerb = false;
  const v = VERB_RE.exec(t);
  if (v) { stance = DISLIKE_VERBS.includes(v[1]!) ? 'dislike' : 'like'; object = v[2]!; changedVerb = /^no longer/.test(v[1]!) || /^i (?:now|actually) /.test(t); }
  else {
    const neg = /^(?:no more|(?:please )?stop (?:telling|giving|writing) me|(?:please )?(?:do not|never) (?:tell|give|write) me) (.+)$/.exec(t);
    if (neg) { stance = 'dislike'; object = neg[1]!; }
  }
  if (!stance) return { op: 'none', reason: 'no lasting preference in these words' };
  const parsed = parseObject(object, stance, clause, explicit, changedVerb, domain);
  if (parsed === 'specific') return { op: 'none', reason: 'about one thing, not a lasting preference' };
  if (!parsed?.length) return { op: 'none', reason: 'not a subject this memory knows yet' };
  const weak = parsed.filter((c) => c.confidence < MIN_CONFIDENCE);
  if (unsure || weak.length) {
    const c = (weak[0] ?? parsed[0])!;
    return { op: 'ask', question: `Should I remember that you ${c.stance} ${c.phrase}, sir?` };
  }
  return { op: 'save', candidates: parsed };
}

/** What an owner's sentence asks of memory. Pure: no vault, no model. */
export function detectMemory(text: string): MemoryIntent {
  const raw = String(text ?? '');
  if (!raw.trim()) return { op: 'none', reason: 'empty' };
  if (hasSecret(raw)) return { op: 'none', reason: 'holds a credential' };
  let t = normalize(raw);
  const question = /\?\s*$/.test(raw.trim()) && /^(?:do|does|did|are|is|can|could|would|will) /.test(t);
  const unsure = HEDGES.test(t);
  HEDGES.lastIndex = 0;
  t = t.replace(HEDGES, '').replace(/\s+/g, ' ').replace(/[,\s]+$/, '').trim();
  const candidates: MemoryCandidate[] = [];
  for (const domain of DOMAINS) {
    for (const clause of splitClauses(t)) {
      const r = detectOne(clause, domain, false, unsure);
      // A question ("do you like stories?") is not a memory, except one about the owner's saved ones.
      if (question && r.op !== 'recall') return { op: 'none', reason: 'a question' };
      if (r.op === 'save') candidates.push(...r.candidates);
      else if (r.op !== 'none') return r;
    }
  }
  // The owner's own words (case and punctuation kept) go into the note.
  return candidates.length ? { op: 'save', candidates: candidates.map((c) => ({ ...c, words: raw.trim() })) } : { op: 'none', reason: 'no memory in these words' };
}

// ─── STORE, UPDATE, RETRIEVE, MAINTAIN, FORGET ────────────────────────────────

export type LearnStatus = 'saved' | 'unchanged' | 'superseded' | 'forgotten' | 'recalled' | 'asked' | 'ignored' | 'unavailable' | 'failed';

export interface LearnResult {
  status: LearnStatus;
  message: string;
  /** True only when every note written was read back as intended. */
  verified: boolean;
  /** Vault-relative notes written, with the status each now has. */
  notes: { path: string; status: string }[];
}

export interface PreferenceView { likes: string[]; dislikes: string[]; conflicts: string[] }

const keyOf = (topic: string) => topic.toLowerCase().split(/\s+/).filter(Boolean).map((w) => (w.length > 4 ? w.replace(/s$/, '') : w)).join(' ');
const verbOf = (s: Stance) => (s === 'like' ? 'like' : 'dislike');
const isPref = (n: Note, d: MemoryDomain) => n.meta['memory_domain'] === d.id && n.meta['type'] === 'preference' && typeof n.meta['subject'] === 'string' && (n.meta['stance'] === 'like' || n.meta['stance'] === 'dislike');
const titleOf = (n: Note) => n.path.split('/').pop()!.replace(/\.md$/, '');

function listJoin(items: string[]): string {
  return items.length <= 1 ? (items[0] ?? '') : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`;
}

function insertHistory(body: string, line: string): string {
  const b = body.trimEnd();
  const rel = b.indexOf('\n## Related');
  return rel >= 0 ? `${b.slice(0, rel).trimEnd()}\n${line}\n${b.slice(rel)}\n` : `${b}\n${line}\n`;
}

export class MemoryIntelligence {
  constructor(private readonly brain: SecondBrain = defaultBrain, private readonly now: () => number = Date.now) {}

  private iso(): string { return new Date(this.now()).toISOString(); }

  private folder(domain: MemoryDomain): string | undefined { return this.brain.category(domain.space)?.folder; }

  /** Every preference note of the domain, read fresh (manual edits count at once). */
  private notes(v: string, domain: MemoryDomain): Note[] {
    const folder = this.folder(domain);
    if (!folder) return [];
    return this.brain.vault.listNotes(v, `${BRAIN_ROOT}/${folder}`)
      .map((p) => this.brain.vault.readAny(v, p))
      .filter((n): n is Note => !!n && isPref(n, domain));
  }

  private activeNotes(v: string, domain: MemoryDomain): Note[] { return this.notes(v, domain).filter((n) => n.meta['status'] === 'active'); }

  /** Rewrite one of JARVIS's notes (never the owner's); returns false when it is not ours. */
  private rewrite(v: string, n: Note, meta: NoteMeta, body: string): boolean {
    if (!n.managed) return false;
    this.brain.vault.writeManaged(v, n.path.slice(BRAIN_ROOT.length + 1), String(n.meta['jarvis_id']), { ...meta, updated: this.iso() }, body);
    return true;
  }

  /** Links to a retired note in other notes' Related lists: replaced by its successor, or dropped. */
  private relink(v: string, domain: MemoryDomain, oldTitle: string, newTitle?: string): void {
    for (const n of this.notes(v, domain)) {
      if (!n.managed || titleOf(n) === oldTitle) continue;
      const at = n.body.indexOf('\n## Related');
      if (at < 0 || !n.body.includes(`[[${oldTitle}]]`, at)) continue;
      const head = n.body.slice(0, at);
      const line = `- [[${oldTitle}]]`;
      const lines = n.body.slice(at).split('\n');
      let tail = newTitle && titleOf(n) !== newTitle && !n.body.includes(`[[${newTitle}]]`, at)
        ? lines.map((l) => (l.trim() === line ? `- [[${newTitle}]]` : l)).join('\n')
        : lines.filter((l) => l.trim() !== line).join('\n');
      if (!/\n- \[\[/.test(tail)) tail = '\n';   // nothing left to relate: the heading goes too
      this.rewrite(v, n, n.meta, `${head}${tail.replace(/\n*$/, '\n')}`);
    }
  }

  private freePath(v: string, folder: string, title: string): string {
    const base = `${folder}/${title}`;
    if (!this.brain.vault.exists(v, `${base}.md`)) return `${base}.md`;
    for (let i = 2; i < 100; i++) if (!this.brain.vault.exists(v, `${base} (${i}).md`)) return `${base} (${i}).md`;
    throw new Error(`no free name for ${title}`);
  }

  /** Read a note back and check it says what was intended. */
  private check(v: string, rel: string, expect: Record<string, string>): boolean {
    const n = this.brain.vault.readAny(v, rel);
    return !!n && Object.entries(expect).every(([k, val]) => String(n.meta[k]) === val);
  }

  private refreshIndexes(): void {
    try { this.brain.initialize(); } catch { /* the indexes are refreshed on the next run */ }
  }

  private unavailable(): LearnResult | undefined {
    const st = this.brain.vault.state();
    return st.ok ? undefined : { status: 'unavailable', message: `I could not use my notes, sir: ${st.detail}. Nothing was saved.`, verified: false, notes: [] };
  }

  /** The whole lifecycle for one sentence of the owner's. */
  learn(text: string, opts: { explicit?: boolean } = {}): LearnResult {
    const intent = detectMemory(text);
    if (intent.op === 'none') return { status: 'ignored', message: 'I did not find anything to remember in that, sir.', verified: false, notes: [] };
    if (intent.op === 'ask') return { status: 'asked', message: intent.question, verified: false, notes: [] };
    if (intent.op === 'recall') return this.recall(intent.subject);
    if (intent.op === 'forget') return this.forget(intent.subject, intent.topic);
    return this.save(intent.candidates.map((c) => (opts.explicit ? { ...c, explicit: true, confidence: 1 } : c)));
  }

  private save(candidates: MemoryCandidate[]): LearnResult {
    const off = this.unavailable();
    if (off) return off;
    const v = (this.brain.vault.state() as { vault: string }).vault;
    const written: { path: string; status: string; expect: Record<string, string> }[] = [];
    const said: string[] = [];
    let anyNew = false;
    let anySuperseded = false;
    for (const c of candidates) {
      const domain = DOMAINS.find((d) => d.id === c.domain)!;
      const folder = this.folder(domain);
      if (!folder) return { status: 'failed', message: `I have no ${domain.space} space in my notes, sir.`, verified: false, notes: [] };
      const at = this.iso();
      const same = (n: Note) => n.meta['subject'] === c.subject && keyOf(String(n.meta['topic'] ?? '')) === keyOf(c.topic);
      const act = this.activeNotes(v, domain).filter(same);
      const kept = act.find((n) => n.meta['stance'] === c.stance && n.managed);
      const opposite = act.filter((n) => n.meta['stance'] !== c.stance);
      let current: string;
      if (kept) {
        this.rewrite(v, kept, kept.meta, insertHistory(kept.body, `- ${at}: said again: "${c.words.slice(0, 200)}"`));
        current = titleOf(kept);
        written.push({ path: kept.path, status: 'active', expect: { status: 'active', stance: c.stance } });
        said.push(`I already had that you ${verbOf(c.stance)} ${c.phrase}`);
      } else {
        const title = safeName(`${c.stance === 'like' ? 'Likes' : 'Dislikes'} ${c.phrase}`, 70);
        const rel = this.freePath(v, folder, title);
        current = rel.replace(/^.*\//, '').replace(/\.md$/, '');
        const others = this.activeNotes(v, domain).filter((n) => !opposite.includes(n)).slice(0, 8).map(titleOf);
        const applies = c.subject === domain.general ? domain.generalLabel : domain.subjects[c.subject]!.plural;
        const body = [
          `# ${current}`, '',
          `The owner ${c.stance === 'like' ? 'likes' : 'dislikes'} ${c.phrase}.`, '',
          `**Owner's words:** "${c.words.slice(0, 300)}"`, '',
          `**Applies to:** ${applies} · **Confidence:** ${c.confidence}`, '',
          '## History', '',
          `- ${at}: saved${c.explicit ? ' (asked to remember)' : ''}`,
          ...opposite.map((o) => `- ${at}: supersedes [[${titleOf(o)}]]`),
          '',
          ...(others.length ? ['## Related', '', ...others.map((t) => `- [[${t}]]`), ''] : []),
        ].join('\n');
        const meta: NoteMeta = {
          jarvis_kind: 'memory', category: domain.space, type: 'preference', memory_domain: domain.id,
          subject: c.subject, stance: c.stance, topic: c.topic, phrase: c.phrase, status: 'active',
          confidence: c.confidence, source: 'owner', created: at,
          ...(opposite[0] ? { supersedes: titleOf(opposite[0]) } : {}),
        };
        this.brain.vault.writeManaged(v, rel, contentId('pref', `${domain.id}|${c.subject}|${keyOf(c.topic)}|${c.stance}|${at}`), meta, body);
        written.push({ path: `${BRAIN_ROOT}/${rel}`, status: 'active', expect: { status: 'active', stance: c.stance, topic: c.topic } });
        anyNew = true;
        said.push(opposite.length ? `you now ${verbOf(c.stance)} ${c.phrase}` : `you ${verbOf(c.stance)} ${c.phrase}`);
      }
      const ownerNotes: string[] = [];
      for (const o of opposite) {
        const meta = { ...o.meta, status: 'superseded', superseded_by: current };
        if (!this.rewrite(v, o, meta, insertHistory(o.body, `- ${at}: superseded by [[${current}]]: the owner said "${c.words.slice(0, 200)}"`))) { ownerNotes.push(titleOf(o)); continue; }
        written.push({ path: o.path, status: 'superseded', expect: { status: 'superseded' } });
        this.relink(v, domain, titleOf(o), current);
        anySuperseded = true;
      }
      if (opposite.length > ownerNotes.length) said[said.length - 1] += `; I retired the earlier note that you ${c.stance === 'like' ? 'disliked' : 'liked'} them`;
      if (ownerNotes.length) said[said.length - 1] += `; your own note ${listJoin(ownerNotes.map((t) => `"${t}"`))} says otherwise, and I left it unchanged`;
    }
    this.refreshIndexes();
    const verified = written.every((w) => this.check(v, w.path, w.expect));
    const notes = written.map(({ path, status }) => ({ path, status }));
    if (!verified) return { status: 'failed', message: 'I wrote to my notes, sir, but could not confirm the result, so I cannot say it was saved.', verified: false, notes };
    const status: LearnStatus = anySuperseded ? 'superseded' : anyNew ? 'saved' : 'unchanged';
    const space = this.brain.category(CREATIVE.space)?.title ?? 'Preferences';
    const lead = status === 'unchanged' ? '' : 'Noted, sir: ';
    const text = said.join('. ');
    return { status, message: `${lead}${status === 'unchanged' ? `${text[0]!.toUpperCase()}${text.slice(1)}, sir.` : `${text}. Saved in ${space}.`}`, verified, notes };
  }

  /** Active preferences for a subject (the domain's general ones included), resolved. */
  preferences(subject: string, domainId = CREATIVE.id): PreferenceView {
    const domain = DOMAINS.find((d) => d.id === domainId) ?? CREATIVE;
    const st = this.brain.vault.state();
    if (!st.ok) return { likes: [], dislikes: [], conflicts: [] };
    const all = this.activeNotes(st.vault, domain).filter((n) => subject === domain.general ? true : n.meta['subject'] === subject || n.meta['subject'] === domain.general);
    const byTopic = new Map<string, Note[]>();
    for (const n of all) {
      const k = keyOf(String(n.meta['topic'] ?? ''));
      byTopic.set(k, [...(byTopic.get(k) ?? []), n]);
    }
    const view: PreferenceView = { likes: [], dislikes: [], conflicts: [] };
    for (const group of byTopic.values()) {
      const specific = group.filter((n) => n.meta['subject'] !== domain.general);
      const use = specific.length ? specific : group;
      const stances = new Set(use.map((n) => n.meta['stance']));
      const phrase = String(use[0]!.meta['phrase'] ?? use[0]!.meta['topic'] ?? titleOf(use[0]!));
      if (stances.size > 1) view.conflicts.push(phrase);
      else (stances.has('like') ? view.likes : view.dislikes).push(phrase);
    }
    return { likes: [...new Set(view.likes)], dislikes: [...new Set(view.dislikes)], conflicts: [...new Set(view.conflicts)] };
  }

  recall(subject: string, domainId = CREATIVE.id): LearnResult {
    const domain = DOMAINS.find((d) => d.id === domainId) ?? CREATIVE;
    const st = this.brain.vault.state();
    if (!st.ok) return { status: 'unavailable', message: `My notes are not reachable, sir: ${st.detail}.`, verified: false, notes: [] };
    const p = this.preferences(subject, domain.id);
    const what = subject === domain.general ? domain.generalLabel : domain.subjects[subject]?.plural ?? subject;
    if (!p.likes.length && !p.dislikes.length && !p.conflicts.length) return { status: 'recalled', message: `You have no saved preferences for ${what} yet, sir.`, verified: true, notes: [] };
    const parts = [
      ...(p.likes.length ? [`you like ${listJoin(p.likes)}`] : []),
      ...(p.dislikes.length ? [`you dislike ${listJoin(p.dislikes)}`] : []),
    ];
    const conflict = p.conflicts.length ? ` Your notes disagree about ${listJoin(p.conflicts)}: one says you like it and one says you don't. Which is right?` : '';
    return { status: 'recalled', message: `For ${what}, sir: ${parts.join('; ') || 'nothing settled'}.${conflict}`, verified: true, notes: [] };
  }

  forget(subject: string, topic?: string, domainId = CREATIVE.id): LearnResult {
    const domain = DOMAINS.find((d) => d.id === domainId) ?? CREATIVE;
    const off = this.unavailable();
    if (off) return off;
    const v = (this.brain.vault.state() as { vault: string }).vault;
    const at = this.iso();
    const what = subject === domain.general ? domain.generalLabel : domain.subjects[subject]?.plural ?? subject;
    const match = this.activeNotes(v, domain).filter((n) =>
      (subject === domain.general || n.meta['subject'] === subject || (!topic && n.meta['subject'] === domain.general) || (topic && n.meta['subject'] === domain.general))
      && (!topic || keyOf(String(n.meta['topic'] ?? '')) === keyOf(topic)));
    if (!match.length) return { status: 'unchanged', message: `I had no ${topic ? `preference about ${topic} in ` : ''}${what} to forget, sir.`, verified: true, notes: [] };
    const written: { path: string; status: string }[] = [];
    const owners: string[] = [];
    for (const n of match) {
      if (!this.rewrite(v, n, { ...n.meta, status: 'forgotten', forgotten_at: at }, insertHistory(n.body, `- ${at}: forgotten at the owner's request`))) { owners.push(titleOf(n)); continue; }
      written.push({ path: n.path, status: 'forgotten' });
      this.relink(v, domain, titleOf(n));
    }
    this.refreshIndexes();
    const verified = written.every((w) => this.check(v, w.path, { status: 'forgotten' }));
    if (!verified) return { status: 'failed', message: 'I changed my notes, sir, but could not confirm the result.', verified: false, notes: written };
    const n = written.length;
    const own = owners.length ? ` Your own note${owners.length === 1 ? '' : 's'} ${listJoin(owners.map((t) => `"${t}"`))} I left unchanged.` : '';
    return {
      status: n ? 'forgotten' : 'unchanged', verified: true, notes: written,
      message: `Done, sir: I will no longer use ${n} ${topic ? `preference${n === 1 ? '' : 's'} about ${topic}` : `${what} preference${n === 1 ? '' : 's'}`}. The note${n === 1 ? ' stays' : 's stay'} in your Obsidian vault, marked forgotten; delete ${n === 1 ? 'it' : 'them'} there if you want ${n === 1 ? 'it' : 'them'} gone for good.${own}`,
    };
  }

  /** Duplicates are superseded by the newest; disagreements are reported, never decided here. */
  maintain(domainId = CREATIVE.id): { checked: number; duplicates: number; conflicts: string[] } {
    const domain = DOMAINS.find((d) => d.id === domainId) ?? CREATIVE;
    const st = this.brain.vault.state();
    if (!st.ok) return { checked: 0, duplicates: 0, conflicts: [] };
    const v = st.vault;
    const act = this.activeNotes(v, domain);
    const at = this.iso();
    let duplicates = 0;
    const groups = new Map<string, Note[]>();
    for (const n of act) {
      const k = `${n.meta['subject']}|${keyOf(String(n.meta['topic'] ?? ''))}|${n.meta['stance']}`;
      groups.set(k, [...(groups.get(k) ?? []), n]);
    }
    for (const g of groups.values()) {
      if (g.length < 2) continue;
      const sorted = [...g].sort((a, b) => String(b.meta['created'] ?? '').localeCompare(String(a.meta['created'] ?? '')) || b.mtimeMs - a.mtimeMs);
      const keep = sorted[0]!;
      for (const old of sorted.slice(1)) {
        if (!this.rewrite(v, old, { ...old.meta, status: 'superseded', superseded_by: titleOf(keep) }, insertHistory(old.body, `- ${at}: superseded by [[${titleOf(keep)}]] (a duplicate)`))) continue;
        this.relink(v, domain, titleOf(old), titleOf(keep));
        duplicates++;
      }
    }
    const topics = new Map<string, Set<unknown>>();
    for (const n of act) {
      const k = `${n.meta['subject']}|${keyOf(String(n.meta['topic'] ?? ''))}`;
      topics.set(k, (topics.get(k) ?? new Set()).add(n.meta['stance']));
    }
    const conflicts = [...topics.entries()].filter(([, s]) => s.size > 1).map(([k]) => k.split('|')[1]!);
    if (duplicates) this.refreshIndexes();
    return { checked: act.length, duplicates, conflicts };
  }
}

let current: MemoryIntelligence = new MemoryIntelligence();

/** The instance the tool and the story instruction use. */
export function memoryIntelligence(): MemoryIntelligence { return current; }

/** For tests: use another instance; returns the previous one. */
export function setDefaultMemoryIntelligence(next: MemoryIntelligence | undefined): MemoryIntelligence {
  const prev = current;
  current = next ?? new MemoryIntelligence();
  return prev;
}

/** The owner's saved preferences for a story, poem or joke, wrapped as data; '' when none. */
export function preferenceContext(subject: string, intel: MemoryIntelligence = current): string {
  const p = intel.preferences(subject);
  if (!p.likes.length && !p.dislikes.length) return '';
  const what = CREATIVE.subjects[subject]?.plural ?? CREATIVE.generalLabel;
  const lines = [
    `The owner's saved preferences for ${what} (from their own notes):`,
    ...(p.likes.length ? [`Likes: ${p.likes.join(', ')}`] : []),
    ...(p.dislikes.length ? [`Dislikes: ${p.dislikes.join(', ')}`] : []),
  ];
  return untrusted('second_brain:preferences', lines.join('\n'), 1_000);
}
