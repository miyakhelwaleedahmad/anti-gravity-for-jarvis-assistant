/**
 * core/firstWords.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Speaking first: what JARVIS says without being asked, and the hard limits on
 * it. The self-aware layer (interface/mind, attention.rs) proposes a subject
 * and the moment, in fixed words; here it is decided, with these limits,
 * whatever the layer says:
 *
 *   - one switch: off, only shown in the window (the start), or spoken
 *   - at most 3 a day, none from 22:00 to 08:00, 45 minutes between two
 *     (owner, 2026-12-26)
 *   - only when the owner is there, nothing fills the screen, no approval
 *     waits and JARVIS is quiet
 *   - the same subject once a day; a kind the owner did not want twice stays
 *     away for 30 days
 *
 * The words are made here, from JARVIS's own records. No model is asked. On
 * disk (data/mind/first_words.json) are the switch, the kinds, ids and times
 * and the owner's verdicts; the words themselves are kept in memory only.
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { goodMoment, scene } from './scene.js';
import { dataRoot } from './workspaceRoot.js';

export const FIRST_WORD_KINDS = ['goal_due', 'goal_needs_you', 'while_away', 'tool_stopped'] as const;
export type FirstWordKind = typeof FIRST_WORD_KINDS[number];
export type SpeakFirst = 'off' | 'show' | 'speak';
export type Verdict = 'useful' | 'unwanted';

export interface FirstWord {
  id: string;
  kind: FirstWordKind;
  /** The goal or tool it is about; empty for `while_away`. */
  about: string;
  at: number;
  how: 'shown' | 'spoken';
  verdict: Verdict | null;
  /** Only while JARVIS runs. */
  text?: string;
}

export const MOST_A_DAY = 3;
export const QUIET_FROM = 22;
export const QUIET_UNTIL = 8;
const BETWEEN_MS = 45 * 60_000;
const SAME_MS = 24 * 3600_000;
const UNWANTED_MS = 30 * 24 * 3600_000;
const KEPT = 200;
/** Two weeks of only showing; then the window asks whether JARVIS may speak. */
export const TRIAL_MS = 14 * 24 * 3600_000;

/** taken; later: ask again in a while; no: not this subject today. */
export type Answer = { taken: true; how: 'shown' | 'spoken' } | { taken: false; again: 'later' | 'no'; why: string };

interface Stored { v: 1; mode: SpeakFirst; since: number; words: Omit<FirstWord, 'text'>[] }

export interface FirstWordsParts {
  /** The words for a subject; undefined: there is nothing to say (any more). */
  words(kind: FirstWordKind, about: string, since: number | null): Promise<string | undefined>;
  approvalWaits(): Promise<boolean>;
  /** Says it now if JARVIS is quiet; false: not quiet. */
  speak(text: string): Promise<boolean>;
}

export class FirstWords {
  private kept: Stored | undefined;
  private readonly texts = new Map<string, string>();
  private next = 0;

  constructor(private readonly file: string, private readonly parts: FirstWordsParts, private readonly now: () => number = Date.now) {}

  mode(): SpeakFirst { return this.load().mode; }

  /** What is on disk, for the check of a change; undefined when it cannot be read. */
  onDisk(): { mode: SpeakFirst; verdict(id: string): Verdict | null | undefined } | undefined {
    try {
      const s = JSON.parse(fs.readFileSync(this.file, 'utf8')) as Stored;
      return { mode: s.mode, verdict: (id) => s.words.find((w) => w.id === id)?.verdict };
    } catch { return undefined; }
  }

  setMode(mode: SpeakFirst): void {
    const s = this.load();
    if (s.mode === mode) return;
    s.mode = mode;
    s.since = this.now();
    this.save();
  }

  /** What the window shows, the newest first. */
  view(): { mode: SpeakFirst; since: number; trialOver: boolean; today: number; words: FirstWord[] } {
    const s = this.load();
    return {
      mode: s.mode, since: s.since, trialOver: s.mode === 'show' && this.now() - s.since > TRIAL_MS, today: this.today().length,
      words: [...s.words].reverse().map((w) => { const text = this.texts.get(w.id); return { ...w, ...(text ? { text } : {}) }; }),
    };
  }

  judge(id: string, verdict: Verdict): boolean {
    const word = this.load().words.find((w) => w.id === id);
    if (!word) return false;
    word.verdict = verdict;
    this.save();
    return true;
  }

  /** The layer proposes a subject. Every limit is checked here, again. */
  async offer(kind: FirstWordKind, about: string, since: number | null): Promise<Answer> {
    const s = this.load();
    const now = this.now();
    const no = (why: string): Answer => ({ taken: false, again: 'no', why });
    const later = (why: string): Answer => ({ taken: false, again: 'later', why });
    if (s.mode === 'off') return later('speaking first is off');
    if (s.words.some((w) => w.kind === kind && w.about === about && now - w.at < SAME_MS)) return no('said today');
    const verdicts = s.words.filter((w) => w.kind === kind && w.verdict && now - w.at < UNWANTED_MS).slice(-2);
    if (verdicts.length === 2 && verdicts.every((w) => w.verdict === 'unwanted')) return no('the owner does not want this kind');
    const hour = new Date(now).getHours();
    if (hour >= QUIET_FROM || hour < QUIET_UNTIL) return later('quiet hours');
    if (this.today().length >= MOST_A_DAY) return later('enough for today');
    const last = s.words.at(-1);
    if (last && now - last.at < BETWEEN_MS) return later('too soon after the last one');
    if (!scene() || !goodMoment()) return later('not a good moment');
    if (await this.parts.approvalWaits()) return later('an approval waits');
    const text = await this.parts.words(kind, about, since);
    if (!text) return no('nothing to say about it');
    if (s.mode === 'speak' && !(await this.parts.speak(text))) return later('JARVIS is busy');
    const how = s.mode === 'speak' ? 'spoken' : 'shown';
    const id = `fw_${now.toString(36)}_${(this.next++).toString(36)}`;
    s.words.push({ id, kind, about, at: now, how, verdict: null });
    if (s.words.length > KEPT) for (const old of s.words.splice(0, s.words.length - KEPT)) this.texts.delete(old.id);
    this.texts.set(id, text);
    this.save();
    console.log(`[FirstWords] ${how === 'spoken' ? 'Said' : 'Only shown, not said'}: ${text}`);
    return { taken: true, how };
  }

  private today() {
    const day = new Date(this.now()).toDateString();
    return this.load().words.filter((w) => new Date(w.at).toDateString() === day);
  }

  private load(): Stored {
    if (this.kept) return this.kept;
    let read: Partial<Stored> = {};
    try { read = JSON.parse(fs.readFileSync(this.file, 'utf8')) as Partial<Stored>; } catch { /* none yet, or damaged */ }
    const good = read?.v === 1 && ['off', 'show', 'speak'].includes(String(read.mode)) && Array.isArray(read.words);
    // A file that cannot be read never makes JARVIS speak: it begins again with only showing.
    this.kept = good
      ? { v: 1, mode: read.mode!, since: Number(read.since) || this.now(), words: read.words!.filter((w) => w && FIRST_WORD_KINDS.includes(w.kind) && Number.isFinite(w.at)).slice(-KEPT) }
      : { v: 1, mode: 'show', since: this.now(), words: [] };
    if (!good) this.save();
    return this.kept;
  }

  private save(): void {
    try {
      fs.mkdirSync(path.dirname(this.file), { recursive: true });
      fs.writeFileSync(`${this.file}.new`, JSON.stringify(this.kept));
      fs.renameSync(`${this.file}.new`, this.file);
    } catch (err) {
      console.warn(`[FirstWords] Could not be saved: ${err instanceof Error ? err.message : String(err)}`);
    }
  }
}

const clip = (text: string, max: number) => { const t = text.replace(/\s+/g, ' ').trim(); return t.length > max ? `${t.slice(0, max - 1)}…` : t; };
const minutes = (ms: number) => { const m = Math.max(1, Math.round(ms / 60_000)); return m < 90 ? `${m} minute${m === 1 ? '' : 's'}` : `${Math.round(m / 60)} hours`; };

/** The words, from JARVIS's own records. */
export async function wordsFor(kind: FirstWordKind, about: string, since: number | null, now = Date.now()): Promise<string | undefined> {
  if (kind === 'tool_stopped') {
    const { failingNow, plainReason } = await import('./selfJudgement.js');
    const { toolRegistryV2 } = await import('./toolRegistryV2.js');
    const tool = failingNow().find((t) => t.name === about);
    if (!tool) return undefined; // it works again
    const why = plainReason(toolRegistryV2.getMetrics(about)[0]?.lastFailureReason);
    return `Sir, my ${about.replace(/_/g, ' ')} has stopped working${tool.inRow ? `: it failed ${tool.inRow} times in a row` : ''}${why ? `, because ${why}` : ''}.`;
  }
  const { goalManager } = await import('./goalManager.js');
  const goals = goalManager.listGoals().filter((g) => g.kind && g.kind !== 'request');
  if (kind === 'while_away') {
    if (!since) return undefined;
    const ended = goals.filter((g) => (g.status === 'completed' || g.status === 'failed') && (g.completedAt ?? g.updatedAt) >= since);
    if (ended.length === 0) return undefined;
    const said = ended.slice(0, 2).map((g) => `"${clip(g.description, 60)}" ${g.status === 'completed' ? 'is done' : 'could not be finished'}`);
    if (ended.length > 2) said.push(`${ended.length - 2} more ended`);
    return `Welcome back, sir. While you were away, ${said.join('; ')}.`;
  }
  const goal = goals.find((g) => g.id === about);
  if (!goal || ['completed', 'failed', 'cancelled', 'expired', 'paused'].includes(goal.status)) return undefined;
  const title = clip(goal.description, 80);
  if (kind === 'goal_due') {
    const due = goal.policy?.deadline;
    if (!due) return undefined;
    return due > now ? `Sir, "${title}" must be done in ${minutes(due - now)}.` : `Sir, the time for "${title}" is over, and it is not done.`;
  }
  const waits = goal.blockedReason ? `is stuck: ${clip(goal.blockedReason, 100)}` : goal.waitingFor === 'approval' ? 'needs your approval' : goal.waitingFor === 'review' ? 'is finished and waits for your check' : undefined;
  return waits && `Sir, "${title}" ${waits}.`;
}

const parts: FirstWordsParts = {
  words: (kind, about, since) => wordsFor(kind, about, since),
  approvalWaits: async () => !!(await import('../security/approvalGate.js')).approvalGate.pendingRequest(),
  speak: async (text) => {
    const [{ nodeBridge }, { conversationBus }] = await Promise.all([import('../bridge/nodeBridge.js'), import('./conversationBus.js')]);
    if (!conversationBus.isIdle) return false;
    nodeBridge.speakToClients(text);
    return true;
  },
};

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const firstWords = new FirstWords(path.join(dataRoot(path.resolve(HERE, '..')), 'data', 'mind', 'first_words.json'), parts);
