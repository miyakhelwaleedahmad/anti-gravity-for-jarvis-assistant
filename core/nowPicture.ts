/**
 * core/nowPicture.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * One picture of now, for the window: what is so, since when, when it was seen
 * and by what, and whether it was seen or is only a guess; and beside it the
 * owner's open goals, the most urgent first. It reads what JARVIS already has
 * and asks, starts and stores nothing (core/worldState.ts keeps the readings).
 */

import { scene } from './scene.js';
import { MAX_AGE_MS, worldState, type ObservedSection } from './worldState.js';

export interface NowFact {
  what: string;
  value: string;
  since: number | null;
  /** When it was observed. */
  at: number;
  source: string;
  /** Not observed itself, but concluded from something else. */
  guessed: boolean;
  /** Older than JARVIS would use without reading it again. */
  old: boolean;
}

export interface OpenGoal {
  title: string;
  status: string;
  /** Must be done by. */
  due: number | null;
  nextRun: number | null;
  waitingFor: string | null;
}

const OVER = new Set(['completed', 'failed', 'cancelled', 'expired']);

/** The background goals that are not over: first what is due or runs next. */
export async function openGoals(): Promise<OpenGoal[]> {
  const { goalManager } = await import('./goalManager.js');
  let all: ReturnType<typeof goalManager.listGoals>;
  try { all = goalManager.listGoals(); } catch { return []; } // still loading
  const soonest = (g: OpenGoal) => Math.min(g.due ?? Infinity, g.nextRun ?? Infinity);
  return all.filter((g) => g.kind && g.kind !== 'request' && !OVER.has(g.status))
    .map((g) => ({
      title: g.description, status: g.status, due: g.policy?.deadline ?? null, nextRun: g.nextRunAt ?? null,
      // Waiting for its next run is what `nextRun` says.
      waitingFor: g.blockedReason ?? (g.waitingFor === 'schedule' ? null : g.waitingFor ?? null),
    }))
    .sort((a, b) => soonest(a) - soonest(b) || a.title.localeCompare(b.title));
}

/** The part, its name, and what it was seen by, in plain words. */
const PARTS: ReadonlyArray<readonly [ObservedSection, string, string]> = [
  ['system', 'This PC', 'a check of this PC'],
  ['apps', 'Windows', 'a look at the open windows'],
  ['browser', 'JARVIS\'s Chrome', 'a look at its tabs'],
  ['development', 'Development', 'a check of servers and projects'],
];

export async function nowPicture(now = Date.now()): Promise<{ facts: NowFact[]; goals: OpenGoal[] }> {
  const facts: NowFact[] = [];
  const s = scene();
  if (s) {
    const seen = { at: s.at, source: 'JARVIS\'s eyes', old: false };
    facts.push({
      ...seen, what: 'You', since: s.ownerSince, guessed: s.owner === 'away',
      value: s.owner === 'locked' ? 'The PC is locked' : s.owner === 'away' ? 'Away: no key or mouse' : 'At the PC',
    });
    if (s.owner !== 'locked') {
      facts.push({ ...seen, what: 'In front', since: s.appSince, guessed: false, value: `${s.private ? 'A private program' : s.app ?? 'Nothing'}${s.fullScreen ? ', full screen' : ''}` });
    }
  }
  const task = worldState.taskState();
  if (task.goal) {
    facts.push({
      what: 'JARVIS', value: `Working on "${task.goal}"${task.currentStep ? `, now ${task.currentStep}` : ''}`,
      since: null, at: now, source: 'JARVIS itself', guessed: false, old: false,
    });
  }
  for (const [name, what, source] of PARTS) {
    const section = worldState.get(name);
    const value = section && worldState.body(name, section, now);
    if (section && value) {
      facts.push({ what, value, since: null, at: section.observedAt, source, guessed: false, old: now - section.observedAt > MAX_AGE_MS[name] });
    }
  }
  return { facts, goals: await openGoals() };
}
