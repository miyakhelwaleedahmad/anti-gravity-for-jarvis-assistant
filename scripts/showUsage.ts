/**
 * scripts/showUsage.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 7: model usage per provider (monitoring/usageReport.ts). Read-only;
 * prints numbers and names only, never prompts, error texts or keys.
 * JARVIS does not need to run.
 *
 *   pnpm usage              the last 7 days
 *   pnpm usage --days 30    the last 30 days (at most 365)
 */

import 'dotenv/config';
import { runUsageReport } from '../monitoring/usageReport.js';

console.log(runUsageReport(process.argv.slice(2)));
