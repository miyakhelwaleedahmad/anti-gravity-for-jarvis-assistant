# 2026-11-30 — The health summary counted a loading model as failed

> Owner request 2026-11-30: "if this problem is fixed so then move to next
> problem and solve it". Short-form record, filled in stage by stage.

## 01 Intake

Owner's PC, 2026-11-30, every `pnpm start`:

```
[HealthChecker]   ◌ Vector Memory: embedding model loading (10 s)
...
[HealthChecker] ✅ Probes complete: 5 OK, 1 failed.
```

Nothing had failed: the vector model was still loading.

## 02 Diagnosis

- `self_healing/healthChecker.ts` `_runProbeRound()`: the summary counts
  `ok` results as OK and every other result as failed.
- A loading probe (`loading: true`, `ok: false`) is handled correctly by
  `_handleProbeResult()`: `recordLoading`, no failure, no alert. Only the
  summary line calls it a failure.
- The same summary counts an inactive probe (`inactive: true`, `ok: true`,
  "not running (lexical search fallback)") as OK, though the code's own
  comment says it is "not healthy".

## 02b Reproduction

`tests/probeSummaryTest.ts`, written before the change.

## 03 Patch plan

The summary counts four kinds: OK (ok, not inactive, not loading), failed
(not ok, not loading), still loading, not running. Loading and not running
are named only when present, e.g. `5 OK, 0 failed, 1 still loading.`
Nothing else changes.

## 04 Implementation

`self_healing/healthChecker.ts` `_runProbeRound()`: the summary counts
loading and not-running probes apart; e.g. `Probes complete: 5 OK, 0 failed,
1 still loading.` The returned results and `_handleProbeResult()` are
unchanged. `tests/probeSummaryTest.ts` added (found by `tests/runAll.ts`).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 1 passed, 2 failed ("5 OK, 1 failed" while loading; "6 OK" with one not running) |
| Pass-after | 3 passed, 0 failed |
| Related tests | providerHealthTest 55/55, healthStatusTest 10/10, selfHealingHonestyTest 4/4, healthLedgerTest 31/31 |
| Typecheck | clean |
| Full CI (Linux) | 274 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified. 05b review: no separate review session.
