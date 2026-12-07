/**
 * monitoring/usageReport.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 7: a read-only summary of the model usage ledger
 * (data/usage/model_usage.jsonl and its rotated files, bridge/usageLedger.ts).
 * The records were saved but shown nowhere: on 2026-12-06 the owner pasted
 * long node commands to count Gemini's time-outs. Run with `pnpm usage`
 * (scripts/showUsage.ts).
 *
 * Only numbers and names are printed: never a record's error text (it can
 * quote a request or a provider's message), a prompt or a key.
 */

import { UsageLedger, usageLedgerFile } from '../bridge/usageLedger.js';
import { classifyLLMError } from '../bridge/llmStatus.js';
import type { UsageRecord } from '../bridge/modelCategories.js';

export interface ProviderSummary {
  provider: string;
  calls: number;
  ok: number;
  failed: number;
  timeouts: number;
  /** Answers given after another provider failed. */
  fallbackAnswers: number;
  /** Of the answered calls; null when none answered. */
  medianMs: number | null;
  p90Ms: number | null;
  promptTokens: number;
  completionTokens: number;
  costUsd: number;
  /** Whether any record had a cost (a price is configured). */
  costKnown: boolean;
}

export interface UsageSummary {
  days: number;
  from: number;
  to: number;
  total: number;
  providers: ProviderSummary[];
}

/** Every record in the ledger and its rotated files, oldest first; broken lines skipped. */
export function readUsageRecords(file: string = usageLedgerFile()): UsageRecord[] {
  return new UsageLedger(file).readRecent(Number.MAX_SAFE_INTEGER);
}

function percentile(sorted: number[], p: number): number | null {
  if (!sorted.length) return null;
  if (p === 0.5) {
    const mid = Math.floor(sorted.length / 2);
    return sorted.length % 2 ? sorted[mid]! : (sorted[mid - 1]! + sorted[mid]!) / 2;
  }
  return sorted[Math.min(sorted.length - 1, Math.ceil(p * sorted.length) - 1)]!;
}

function isTimeout(r: UsageRecord): boolean {
  return !r.ok && !!r.error && classifyLLMError(new Error(r.error)).kind === 'timeout';
}

export function summarizeUsage(records: UsageRecord[], opts: { days: number; now?: number }): UsageSummary {
  const to = opts.now ?? Date.now();
  const from = to - opts.days * 86_400_000;
  const inWindow = records.filter((r) => {
    const t = Date.parse(r.at);
    return Number.isFinite(t) && t >= from && t <= to;
  });
  const byProvider = new Map<string, UsageRecord[]>();
  for (const r of inWindow) byProvider.set(r.provider, [...(byProvider.get(r.provider) ?? []), r]);
  const providers = [...byProvider.entries()].map(([provider, rs]): ProviderSummary => {
    const answered = rs.filter((r) => r.ok).map((r) => r.latencyMs).filter((n) => Number.isFinite(n)).sort((a, b) => a - b);
    const costs = rs.map((r) => r.estimatedCostUsd).filter((c): c is number => typeof c === 'number' && Number.isFinite(c));
    return {
      provider,
      calls: rs.length,
      ok: rs.filter((r) => r.ok).length,
      failed: rs.filter((r) => !r.ok).length,
      timeouts: rs.filter(isTimeout).length,
      fallbackAnswers: rs.filter((r) => r.ok && r.fallbackUsed).length,
      medianMs: percentile(answered, 0.5),
      p90Ms: percentile(answered, 0.9),
      promptTokens: rs.reduce((n, r) => n + (r.promptTokens ?? 0), 0),
      completionTokens: rs.reduce((n, r) => n + (r.completionTokens ?? 0), 0),
      costUsd: costs.reduce((n, c) => n + c, 0),
      costKnown: costs.length > 0,
    };
  }).sort((a, b) => b.calls - a.calls);
  return { days: opts.days, from, to, total: inWindow.length, providers };
}

const secs = (ms: number | null) => (ms === null ? '-' : `${(ms / 1000).toFixed(1)} s`);
const when = (t: number) => new Date(t).toISOString().slice(0, 16).replace('T', ' ');

export function formatUsageReport(s: UsageSummary): string {
  const head = `Model usage, last ${s.days} day(s) (${when(s.from)} to ${when(s.to)} UTC)`;
  if (!s.total) return `${head}\nNo model calls recorded in this time.`;
  const rows: string[][] = [['provider', 'calls', 'answered', 'failed', 'timed out', 'median', '90%', 'backup answers', 'tokens in/out', 'cost']];
  for (const p of s.providers) {
    rows.push([p.provider, String(p.calls), String(p.ok), String(p.failed), String(p.timeouts), secs(p.medianMs), secs(p.p90Ms),
      String(p.fallbackAnswers), `${p.promptTokens}/${p.completionTokens}`, p.costKnown ? `$${p.costUsd.toFixed(4)}` : '-']);
  }
  const widths = rows[0]!.map((_, i) => Math.max(...rows.map((r) => r[i]!.length)));
  const table = rows.map((r) => r.map((c, i) => (i === 0 ? c.padEnd(widths[i]!) : c.padStart(widths[i]!))).join('  '));
  return [head, '', ...table, '',
    `${s.total} call(s) in total. Times are for answered calls. "backup answers": answered after another provider failed.`,
    'Cost is shown only where a price is configured, and is an estimate.'].join('\n');
}

/** `pnpm usage [--days N]`: the report as text (default 7 days, at most 365). */
export function runUsageReport(argv: string[], now: number = Date.now()): string {
  const i = argv.indexOf('--days');
  const asked = i >= 0 ? Number(argv[i + 1]) : 7;
  const days = Number.isFinite(asked) && asked > 0 ? Math.min(365, asked) : 7;
  return formatUsageReport(summarizeUsage(readUsageRecords(), { days, now }));
}
