/**
 * config/jevConfig.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Settings of the Jev decision client (core/decisions/jevClient.ts), Phase 2
 * step 1. Read on each call, so a change in the environment applies at once.
 *
 *   JARVIS_JEV_ENABLED              "true" to use Jev (default: off)
 *   JARVIS_JEV_API_KEY              an OpenRouter API key (never logged)
 *   JARVIS_JEV_MODEL                default typesafe/jev-1.13 (pinned, never a "latest" alias)
 *   JARVIS_JEV_BASE_URL             default https://openrouter.ai/api
 *   JARVIS_JEV_TIMEOUT_MS           one call's time limit (default 4000)
 *   JARVIS_JEV_ZDR                  ask for Zero Data Retention endpoints only (default true)
 *   JARVIS_JEV_MAX_CALLS_PER_HOUR   at most this many calls an hour (default 120)
 */

export const JEV_DEFAULT_MODEL = 'typesafe/jev-1.13';
export const JEV_DEFAULT_BASE_URL = 'https://openrouter.ai/api';

export interface JevConfig {
  enabled: boolean;
  apiKey: string;
  model: string;
  baseURL: string;
  timeoutMs: number;
  zdr: boolean;
  maxCallsPerHour: number;
}

function intSetting(raw: string | undefined, fallback: number, min: number, max: number): number {
  const n = Number((raw ?? '').trim());
  return raw?.trim() && Number.isFinite(n) && n >= min && n <= max ? Math.floor(n) : fallback;
}

export function jevConfig(env: Record<string, string | undefined> = process.env): JevConfig {
  return {
    enabled: (env['JARVIS_JEV_ENABLED'] ?? '').trim().toLowerCase() === 'true',
    apiKey: (env['JARVIS_JEV_API_KEY'] ?? '').trim(),
    model: (env['JARVIS_JEV_MODEL'] ?? '').trim() || JEV_DEFAULT_MODEL,
    baseURL: ((env['JARVIS_JEV_BASE_URL'] ?? '').trim() || JEV_DEFAULT_BASE_URL).replace(/\/+$/, ''),
    timeoutMs: intSetting(env['JARVIS_JEV_TIMEOUT_MS'], 4_000, 100, 60_000),
    zdr: (env['JARVIS_JEV_ZDR'] ?? '').trim().toLowerCase() !== 'false',
    maxCallsPerHour: intSetting(env['JARVIS_JEV_MAX_CALLS_PER_HOUR'], 120, 1, 100_000),
  };
}
