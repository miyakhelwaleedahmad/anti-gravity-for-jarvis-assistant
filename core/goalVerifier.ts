/**
 * core/goalVerifier.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Decides whether a goal (or a milestone) met its success criteria, from the
 * evidence its tasks produced — never from "the tool said success" alone.
 *
 * Always required: every task in scope completed with a non-empty result.
 * Then each criterion (core/goalLifecycle.ts GoalCriterion):
 *   tasks_completed  covered by the rule above
 *   min_confidence   average result confidence ≥ value
 *   verified         at least one result was checked by the Verification
 *                    agent, and none was found to have issues
 *   sources          at least `value` distinct sources cited
 *   judge            the model reads the criterion and the results and says
 *                    met or not met, with a reason; without a model the goal
 *                    waits for the user to review it (needs_review), it is
 *                    not marked completed
 */

import type { GoalCriterion, GoalTask } from './goalLifecycle.js';
import { redact } from '../security/redactor.js';

export interface JudgeInput {
  objective: string;
  criterion: string;
  evidence: string;
  /** Told why no verdict could be reached, when the judge knows (MM-1A-P2). */
  onFailure?: (reason: string) => void;
}

/** Undefined: no verdict could be reached (model down). */
export type Judge = (input: JudgeInput) => Promise<{ met: boolean; reason: string } | undefined>;

export interface CriterionCheck {
  id: string;
  description: string;
  met?: boolean;
  evidence: string;
}

export interface Verdict {
  status: 'met' | 'unmet' | 'needs_review';
  checks: CriterionCheck[];
  /** One paragraph: what was achieved, from the results. */
  summary: string;
}

/** The results as evidence text for the judge and the outcome. */
export function evidenceOf(tasks: GoalTask[], max = 4000): string {
  const parts = tasks.filter((t) => t.result).map((t) => {
    const r = t.result!;
    const src = r.sources.slice(0, 5).map((s) => s.url ?? s.title).join('; ');
    return `## ${t.title} (by ${r.agent}, confidence ${r.confidence.toFixed(2)}${r.verification ? `, verification: ${r.verification.verdict}` : ''})\n`
      + `${r.summary}\n${r.findings.slice(0, 5).map((f) => `- ${f}`).join('\n')}${src ? `\nSources: ${src}` : ''}`;
  });
  return parts.join('\n\n').slice(0, max);
}

function summaryOf(tasks: GoalTask[]): string {
  return tasks.filter((t) => t.result?.summary).map((t) => t.result!.summary.trim()).join(' ').slice(0, 600);
}

export async function verifyCriteria(input: {
  objective: string;
  tasks: GoalTask[];
  criteria: GoalCriterion[];
  judge?: Judge;
}): Promise<Verdict> {
  const { tasks } = input;
  const checks: CriterionCheck[] = [];
  const unfinished = tasks.filter((t) => t.status !== 'completed');
  const empty = tasks.filter((t) => t.status === 'completed' && !t.result?.summary?.trim());
  checks.push({
    id: 'all_tasks', description: 'every task completed with a result',
    met: tasks.length > 0 && !unfinished.length && !empty.length,
    evidence: !tasks.length ? 'no tasks ran'
      : unfinished.length ? `${unfinished.length} task(s) not completed: ${unfinished.map((t) => `${t.title} (${t.status})`).join(', ')}`
        : empty.length ? `${empty.length} task(s) completed without a result` : `${tasks.length} task(s) completed`,
  });
  const results = tasks.map((t) => t.result).filter((r): r is NonNullable<GoalTask['result']> => !!r);
  const evidence = evidenceOf(tasks);

  for (const c of input.criteria) {
    let check: CriterionCheck;
    switch (c.kind) {
      case 'tasks_completed':
        check = { id: c.id, description: c.description, met: checks[0]!.met, evidence: checks[0]!.evidence };
        break;
      case 'min_confidence': {
        const avg = results.length ? results.reduce((s, r) => s + r.confidence, 0) / results.length : 0;
        const want = c.value ?? 0.6;
        check = { id: c.id, description: c.description, met: avg >= want, evidence: `average confidence ${avg.toFixed(2)} (needs ${want})` };
        break;
      }
      case 'verified': {
        const checked = results.filter((r) => r.verification);
        const issues = checked.filter((r) => r.verification!.verdict === 'issues');
        // Anything but "verified" or "issues" (inconclusive, unverified, not verified) is not a pass: it waits for review (owner, 2026-11-16).
        const open = checked.filter((r) => r.verification!.verdict !== 'verified' && r.verification!.verdict !== 'issues');
        check = {
          id: c.id, description: c.description,
          ...(!checked.length || issues.length ? { met: false } : open.length ? {} : { met: true }),
          evidence: !checked.length ? 'no result was checked by the Verification agent'
            : issues.length ? `the Verification agent found issues in ${issues.length} result(s)`
            : open.length ? `${open.length} result(s) not fully verified (${[...new Set(open.map((r) => r.verification!.verdict))].join(', ')}); waiting for your review`
            : `${checked.length} result(s) verified`,
        };
        break;
      }
      case 'sources': {
        const urls = new Set(results.flatMap((r) => r.sources.map((s) => s.url ?? s.title)));
        const want = c.value ?? 2;
        check = { id: c.id, description: c.description, met: urls.size >= want, evidence: `${urls.size} distinct source(s) (needs ${want})` };
        break;
      }
      case 'judge':
      default: {
        if (!input.judge) {
          check = { id: c.id, description: c.description, evidence: 'no model to check this; waiting for your review' };
          break;
        }
        // Why no verdict was reached is kept in the check's evidence (MM-1A-P2).
        let why: string | undefined;
        const verdict = await input.judge({ objective: input.objective, criterion: c.description, evidence, onFailure: (reason) => { why = reason; } })
          .catch((err: unknown) => { why = err instanceof Error ? err.message : String(err); return undefined; });
        check = verdict
          ? { id: c.id, description: c.description, met: verdict.met, evidence: verdict.reason.slice(0, 300) }
          : { id: c.id, description: c.description, evidence: `the check could not run (${why ? failureReason(why) : 'model unavailable'}); waiting for your review` };
      }
    }
    checks.push(check);
  }

  const unmet = checks.some((c) => c.met === false);
  const unknown = checks.some((c) => c.met === undefined);
  return {
    status: unmet ? 'unmet' : unknown ? 'needs_review' : 'met',
    checks,
    summary: summaryOf(tasks),
  };
}

/** A judge's failure reason as one short line, secrets removed: it is shown to the owner (MM-1A-P2). */
function failureReason(reason: string): string {
  return redact(reason).replace(/\s+/g, ' ').trim().slice(0, 240) || 'model unavailable';
}

/**
 * Jev first, then the review model (Phase 2 step 2, owner-approved option A,
 * 2026-12-05). Jev 1.13 (core/decisions/jevClient.ts) is a yes/no decision
 * model: one call took 0.6–1.4 s and cost about $0.00002 on the owner's PC
 * (scripts/jevProbe.ts), where the review model is a full model call.
 *
 *   - Jev off (JARVIS_JEV_ENABLED, the default), or a review model the owner
 *     configured (JARVIS_MODEL_REVIEW): the fallback judges, as before.
 *   - Jev sure (≥ `sure` met, or ≤ 1 − `sure`; default 0.8): its verdict, with
 *     a reason that says it was Jev and how sure (Jev writes no reason).
 *   - Jev unsure, refusing, failing or throwing: the fallback judges, as
 *     before, with its own reason and failure reason.
 */
export function jevFirstJudge(
  fallback: Judge,
  opts: {
    decide?: (input: import('./decisions/jevClient.js').JevInput) => Promise<import('./decisions/jevClient.js').JevResult>;
    env?: Record<string, string | undefined>;
    sure?: number;
  } = {},
): Judge {
  const sure = opts.sure ?? 0.8;
  return async (input) => {
    const env = opts.env ?? process.env;
    const { jevConfig } = await import('../config/jevConfig.js');
    if (!jevConfig(env).enabled) return fallback(input);
    const { routeFor } = await import('../bridge/modelCategories.js');
    if (routeFor('review', env).source === 'config') return fallback(input);
    let note: string;
    try {
      let decide = opts.decide;
      if (!decide) {
        const { jevClient } = await import('./decisions/jevClient.js');
        decide = (i) => jevClient.decide(i);
      }
      const r = await decide({
        state: { objective: input.objective, criterion: input.criterion, evidence: input.evidence || '(none)' },
        questions: {
          met: {
            type: 'noul',
            instructions: 'Using only the evidence given, was the criterion met for the objective? If the evidence does not show it, it was not met.',
            criteria: { true: 'The evidence shows the criterion was met.', false: 'The evidence does not show the criterion was met, or shows it was not.' },
          },
        },
      });
      const a = r.ok ? r.answers['met'] : undefined;
      const pct = (p: number) => `${Math.round(p * 100)}%`;
      if (a?.type === 'noul' && a.noul >= sure) return { met: true, reason: `Jev judged it met, ${pct(a.noul)} sure (a yes/no decision; Jev writes no reason).` };
      if (a?.type === 'noul' && 1 - a.noul >= sure) return { met: false, reason: `Jev judged it not met, ${pct(1 - a.noul)} sure (a yes/no decision; Jev writes no reason).` };
      note = a?.type === 'noul' ? `was unsure (${pct(a.noul)} met)` : r.ok ? 'refused' : `failed (${r.reason})`;
    } catch (err) {
      note = `failed (${failureReason(err instanceof Error ? err.message : String(err)).slice(0, 80)})`;
    }
    console.log(`[GoalJudge] Jev ${note}; asking the review model.`);
    return fallback(input);
  };
}

/** A judge that asks the model; undefined when the model fails or answers out of form (the reason goes to onFailure). */
export function modelJudge(chat?: (req: { messages: { role: 'system' | 'user'; content: string }[]; temperature?: number; max_tokens?: number }) => Promise<{ content: string }>): Judge {
  return async ({ objective, criterion, evidence, onFailure }) => {
    try {
      const send: NonNullable<typeof chat> = chat ?? (async (req) => {
        const { modelRouter } = await import('../bridge/modelRouter.js');
        return modelRouter.chat({ ...(req as object), category: 'review' } as never);
      });
      const res = await send({
        messages: [
          { role: 'system', content: 'You check whether work met a success criterion, using only the evidence given. Reply with JSON only.' },
          { role: 'user', content: `Objective: ${objective}\nCriterion: ${criterion}\n\nEvidence:\n${evidence || '(none)'}\n\nReply {"met": true|false, "reason": "one sentence citing the evidence"}. If the evidence does not show it, met is false.` },
        ],
        temperature: 0,
        max_tokens: 200,
      });
      const m = /\{[\s\S]*\}/.exec(res.content);
      const o = m ? JSON.parse(m[0]) as { met?: unknown; reason?: unknown } : undefined;
      if (!o || typeof o.met !== 'boolean') {
        onFailure?.('the review model\'s answer was not in the expected form');
        return undefined;
      }
      return { met: o.met, reason: String(o.reason ?? '') };
    } catch (err) {
      onFailure?.(err instanceof Error ? err.message : String(err));
      return undefined;
    }
  };
}
