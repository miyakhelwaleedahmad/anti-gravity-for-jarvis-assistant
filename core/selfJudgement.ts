/**
 * core/selfJudgement.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS says of a plan before it runs it: which of its own tools in it
 * fail now or have never worked, and why, as far as that is known. From
 * counted results (the self-aware layer's picture; without it, this run's
 * counts), not from a model's opinion.
 *
 * It only speaks. It stops, allows and changes nothing: a good record never
 * replaces an approval, and a bad one never forbids a try.
 */

import type { TaskGraph } from './taskGraphEngine.js';
import { toolRegistryV2 } from './toolRegistryV2.js';
import { selfPicture } from './selfPicture.js';

export interface FailingTool {
  name: string;
  /** It has never worked. */
  never: boolean;
  /** Failures in a row; null: not known. */
  inRow: number | null;
}

/** JARVIS's own tools that fail now. */
export function failingNow(): FailingTool[] {
  const p = selfPicture();
  if (p) return p.tools.filter((t) => t.standing === 'fails').map((t) => ({ name: t.name, never: t.ok === 0, inRow: t.failuresInRow }));
  return toolRegistryV2.getMetrics().filter((m) => m.consecutiveFailures >= 3)
    .map((m) => ({ name: m.tool, never: m.successCount === 0, inRow: m.consecutiveFailures }));
}

/** Why a tool failed last, in plain words; empty when it is not clear. Never the raw error. */
export function plainReason(error: string | undefined): string {
  const e = (error ?? '').toLowerCase();
  if (/api.?key|\b401\b|\b403\b|unauthori[sz]ed|invalid key|missing key/.test(e)) return 'its key is missing or was refused';
  if (/\b402\b|quota|credit|\b429\b|rate.?limit/.test(e)) return 'its service has no credit left or is busy';
  if (/enotfound|econnrefused|econnreset|fetch failed|network|dns/.test(e)) return 'its service could not be reached';
  if (/timed? ?out|etimedout|did not answer/.test(e)) return 'it did not answer in time';
  if (/enoent|not installed|is not recognized|cannot find the (?:file|path)/.test(e)) return 'a program or file it needs is missing';
  if (/^verification_failed/.test(e)) return 'it said "done" and nothing had happened';
  return '';
}

const SAY_AGAIN_MS = 10 * 60_000;
let lastSaid = { names: '', at: 0 };

/**
 * One or two sentences to say before the plan runs, or nothing. The same tools
 * are not named again within ten minutes. Never throws.
 */
export function doubtAbout(plan: Pick<TaskGraph, 'nodes'>, now = Date.now()): string | undefined {
  try {
    const wanted = new Set([...plan.nodes.values()].filter((n) => n.status === 'pending').map((n) => n.tool));
    const failing = failingNow().filter((t) => wanted.has(t.name));
    if (failing.length === 0) return undefined;
    const names = failing.map((t) => t.name).sort().join();
    if (names === lastSaid.names && now - lastSaid.at < SAY_AGAIN_MS) return undefined;
    lastSaid = { names, at: now };
    const said = failing.slice(0, 2).map((t) => {
      const why = plainReason(toolRegistryV2.getMetrics(t.name)[0]?.lastFailureReason);
      const record = t.never ? 'has never worked yet' : t.inRow && t.inRow > 1 ? `failed the last ${t.inRow} times` : 'fails at the moment';
      return `${t.name.replace(/_/g, ' ')} ${record}${why ? `, because ${why}` : ''}`;
    });
    if (failing.length > 2) said.push(`${failing.length - 2} more ${failing.length === 3 ? 'step fails' : 'steps fail'} too`);
    return `Before I start, sir: ${said.join('; ')}. I'll try anyway.`;
  } catch {
    return undefined;
  }
}

/** For the planner: what to avoid if there is another way. Names and counts only. */
export function failingForPlanner(): string {
  const list = failingNow().slice(0, 5);
  if (list.length === 0) return '';
  const one = (t: FailingTool) => `${t.name} (${t.never ? 'never worked' : t.inRow ? `failed ${t.inRow} times in a row` : 'fails'})`;
  return `own tools that fail now, use another way if there is one: ${list.map(one).join(', ')}`;
}

/** For tests. */
export function forgetWhatWasSaid(): void { lastSaid = { names: '', at: 0 }; }
