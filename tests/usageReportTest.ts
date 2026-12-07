/**
 * tests/usageReportTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 7: model usage was saved (data/usage/model_usage.jsonl,
 * bridge/usageLedger.ts) but shown nowhere; on 2026-12-06 the owner had to
 * paste long node commands to see Gemini's time-outs. Owner-approved
 * (2026-12-07): a read-only report, `pnpm usage` (scripts/showUsage.ts,
 * monitoring/usageReport.ts).
 *
 *   1. Per provider over the last 7 days (--days N): calls, answered, failed,
 *      timed out, median and 90 % answer time, backup answers, tokens, cost.
 *   2. Older records are left out; --days changes the window.
 *   3. It reads the ledger and its rotated files, skips broken lines, and
 *      says so when there is nothing to show.
 *   4. It prints no error text, prompt or key: only numbers and names.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-usage-report-')));
fs.mkdirSync(path.join(workspace, 'data', 'usage'), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
delete process.env['JARVIS_USAGE_LEDGER'];

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== The model usage report ===\n');

let mod: typeof import('../monitoring/usageReport.js') | undefined;
try {
  mod = await import('../monitoring/usageReport.js');
} catch (err) {
  ok('(setup) monitoring/usageReport.ts exists', false, (err as Error).message.slice(0, 80));
}

const NOW = Date.parse('2026-12-07T12:00:00Z');
const at = (daysAgo: number, min = 0) => new Date(NOW - daysAgo * 86_400_000 - min * 60_000).toISOString();
const SECRET = 'sk-or-v1-THIS-IS-NOT-A-REAL-KEY my private note about the bank';
type Rec = Record<string, unknown>;
const rec = (o: Rec): Rec => ({ category: 'planning', model: 'gemini-3.5-flash', streamed: false, fallbackUsed: false, promptTokens: 100, completionTokens: 20, ok: true, latencyMs: 1000, ...o });
const records: Rec[] = [
  // gemini: 6 answered (1,2,3,4,5,9 s), 2 timed out, 1 other failure; one is 10 days old.
  ...[1000, 2000, 3000, 4000, 5000, 9000].map((ms, i) => rec({ at: at(1, i), provider: 'gemini', latencyMs: ms })),
  rec({ at: at(2), provider: 'gemini', ok: false, latencyMs: 10000, error: `[LLM:gemini] Timed out (attempt 1 of 3). Last error: LLM_TIMEOUT after 10000ms ${SECRET}`, promptTokens: null, completionTokens: null }),
  rec({ at: at(3), provider: 'gemini', ok: false, latencyMs: 10000, error: 'LLM_TIMEOUT after 10000ms', promptTokens: null, completionTokens: null }),
  rec({ at: at(3, 5), provider: 'gemini', ok: false, latencyMs: 300, error: `HTTP 500 ${SECRET}`, promptTokens: null, completionTokens: null }),
  rec({ at: at(10), provider: 'gemini', latencyMs: 50000 }),
  // the backup: 2 answers after a failure, with a cost.
  rec({ at: at(2), provider: 'openai', model: 'qwen', fallbackUsed: true, latencyMs: 3000, estimatedCostUsd: 0.0012 }),
  rec({ at: at(3), provider: 'openai', model: 'qwen', fallbackUsed: true, latencyMs: 5000, estimatedCostUsd: 0.0008 }),
];

if (mod) {
  const { summarizeUsage, formatUsageReport, runUsageReport } = mod;
  const s = summarizeUsage(records as never, { days: 7, now: NOW });
  const g = s.providers.find((p) => p.provider === 'gemini');
  const o = s.providers.find((p) => p.provider === 'openai');
  ok('1. gemini: 9 calls in 7 days, 6 answered, 3 failed, 2 of them time-outs',
    !!g && g.calls === 9 && g.ok === 6 && g.failed === 3 && g.timeouts === 2, JSON.stringify(g));
  ok('1. gemini: median 3.5 s and 90 % 9 s of the answered calls', !!g && g.medianMs === 3500 && g.p90Ms === 9000, `${g?.medianMs} / ${g?.p90Ms}`);
  ok('1. the backup: 2 answers after a failure, cost $0.0020', !!o && o.fallbackAnswers === 2 && Math.abs(o.costUsd - 0.002) < 1e-9, JSON.stringify(o));
  ok('1. tokens are added up (gemini: 600 in, 120 out)', !!g && g.promptTokens === 600 && g.completionTokens === 120, `${g?.promptTokens} / ${g?.completionTokens}`);
  const s30 = summarizeUsage(records as never, { days: 30, now: NOW });
  ok('2. --days 30 includes the 10-day-old call', s30.providers.find((p) => p.provider === 'gemini')?.calls === 10);

  const text = formatUsageReport(s);
  ok('1. the report names each provider and its numbers', /gemini/.test(text) && /openai/.test(text) && /9 calls|calls\s+9|\b9\b/.test(text) && /3\.5 s/.test(text), text.split('\n').slice(0, 8).join(' | '));
  ok('4. the report shows no error text, prompt or key', !text.includes('sk-or-') && !/bank|private note|HTTP 500/.test(text));

  // 3. Reading the ledger: the current file, a rotated one, a broken line.
  const dir = path.join(workspace, 'data', 'usage');
  const lines = (rs: Rec[]) => rs.map((r) => JSON.stringify(r)).join('\n') + '\n';
  fs.writeFileSync(path.join(dir, 'model_usage-1796000000000-0000.jsonl'), lines(records.slice(0, 5)));
  fs.writeFileSync(path.join(dir, 'model_usage.jsonl'), lines(records.slice(5)) + '{"torn line\n');
  const out = runUsageReport(['--days', '7'], NOW);
  ok('3. the report reads the ledger and its rotated file (gemini 9 calls)', /gemini/.test(out) && summarizeUsage(mod.readUsageRecords() as never, { days: 7, now: NOW }).providers.find((p) => p.provider === 'gemini')?.calls === 9, out.split('\n').slice(0, 4).join(' | '));
  ok('4. …and prints no error text or key from the file', !out.includes('sk-or-') && !/bank|private note/.test(out));
  const out2 = runUsageReport(['--days', '1'], NOW + 30 * 86_400_000);
  ok('3. nothing in the window: says so', /no model calls/i.test(out2), out2.slice(0, 120));
  fs.rmSync(dir, { recursive: true, force: true });
  const out3 = runUsageReport([], NOW);
  ok('3. no ledger file: says so, no crash', /no model calls|no usage/i.test(out3), out3.slice(0, 120));
}

// The script and the package.json entry.
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const pkg = JSON.parse(fs.readFileSync(path.join(repo, 'package.json'), 'utf8')) as { scripts: Record<string, string> };
ok('5. `pnpm usage` runs scripts/showUsage.ts', /scripts\/showUsage\.ts/.test(pkg.scripts['usage'] ?? '') && fs.existsSync(path.join(repo, 'scripts', 'showUsage.ts')), pkg.scripts['usage']);

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
