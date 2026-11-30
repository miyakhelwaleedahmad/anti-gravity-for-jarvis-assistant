# 2026-11-30 — The dashboard said "System: OFFLINE" while Gemini was only busy

> Owner request 2026-11-30: "okay solve new problem that are next". Short-form
> record, filled in stage by stage.

## 01 Intake

Owner's PC, 2026-11-30 14:47, after Gemini answered `503 high demand`:

```
│  System: OFFLINE                                         │
│    ● Redis Cache        9ms  round-trip OK                          │
│    ● Vector Memory      17ms  41 vectors stored                      │
│    ◐ LLM API                  Gemini · gemini-3.5-fl│
│    ● Tool Registry            79 tools registered                    │
│    ● STT (Google STT)         connected via bridge; │
│    ● TTS (edge-tts)           connected via bridge; │
│    ● Wake Word                connected via bridge; │
```

Every service was working; the LLM was degraded (◐), not offline. The probe
round a second later reported the LLM OK.

## 02 Diagnosis

- `bridge/llmStatus.ts` `health()` already tells the two cases apart: no key,
  a refused key (401/403) or a missing model is `offline`; a server error,
  rate limit, time-out, network error or an answer from the fallback provider
  is `degraded`.
- `monitoring/healthManager.ts` `probe()` drops that difference: the overall
  rule was "core online → online or degraded; otherwise → offline", so a
  degraded LLM gave `System: OFFLINE`.

## 02b Reproduction

`tests/overallStatusDegradedTest.ts`, written before the change: 2 passed,
3 failed (503, fallback answered, time-out: each "offline" with the LLM
"degraded").

## 03 Patch plan

Overall `offline` only when a core service (LLM, tool registry) is missing,
`offline` or `unknown`. Core services degraded or loading: `degraded`.
Everything online: unchanged. Nothing else changes.

## 04 Implementation

`monitoring/healthManager.ts` `probe()`: `isCoreDown` decides `offline`;
otherwise a core service that is not online gives `degraded`.
`tests/overallStatusDegradedTest.ts` added (found by `tests/runAll.ts`).
`monitoring/healthManager.ts` is not in `_config/RUNTIME_PROTECTED_FILES.md`.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 2 passed, 3 failed (503, fallback answered, time-out: "offline") |
| Pass-after | 5 passed, 0 failed |
| Related tests | healthStatusTest 10/10; dashboardAccuracyTest and dashboardHealthSystemTest need a real LLM key (skipped in CI; same result before and after here) |
| Typecheck | clean |
| Full CI (Linux) | 276 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified. PC check: the dashboard says
DEGRADED, not OFFLINE, the next time Gemini is busy. 05b review: no separate
review session.
