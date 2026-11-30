# 2026-11-30 — A failure in the same millisecond as a success was not shown

> Owner request 2026-11-30: "make the provider health test and then push it"
> (`providerHealthTest` failed on GitHub's `windows` check of PR #16).
> Short-form record, filled in stage by stage. Protected file:
> `bridge/llmStatus.ts` (`_config/RUNTIME_PROTECTED_FILES.md`); the owner's
> request is the approval, and the diagnosis and plan are written here before
> the change.

## 01 Intake

GitHub `windows` check, run 46358131088, head `d24c2d8`:
`providerHealthTest` 54 passed, 1 failed:
`FAIL: … and shown as a model problem` (section 5). The other `windows` run
of the same commit passed, and the test passes on Linux.

## 02 Diagnosis

- Section 5 pings twice in a row. The first ping succeeds
  (`recordSuccess('probe')`, `lastOkAt = Date.now()`). The second fails with a
  model the provider does not offer (`recordFailure`, `lastError.at = Date.now()`).
- `LLMStatusTracker.health()` counts a failure only when
  `lastError.at > lastOkAt`. When both land in the same millisecond, the
  failure is dropped and the status reads "online".
- Two pings to the local stub server can finish within one millisecond, more
  often on some machines than others; that is why the check failed on one
  Windows run and passed on the others. My first guess on the PR (a late stub
  reply) was wrong: the late replies in section 3 are timed out and aborted,
  so they record nothing.
- The same tie affects the fallback notice: `lastFallback.at >= lastOkAt`
  shows "answered by …" over a success recorded in the same millisecond, after
  the fallback.
- This is a defect in JARVIS, not only in the test: a provider that fails
  right after a success within the same millisecond is shown as online.

## 02b Reproduction

`tests/llmStatusOrderTest.ts`, written before the change, with `Date.now()`
held at one value.

## 03 Patch plan

- `llmStatus.ts` numbers each record (success, failure, fallback) in the
  order it happens and compares those numbers instead of the timestamps. The
  timestamps stay for the "N s ago" text and the snapshot.
- Nothing else changes: the provider filter, the abort rule and the text.

## 04 Implementation

`bridge/llmStatus.ts`: `LLMStatusTracker` keeps a counter; `recordSuccess`,
`recordFailure` and `recordFallback` each take the next number (`okSeq`,
`errorSeq`, `fallbackSeq`), and `health()` compares those numbers where it
compared `lastOkAt`, `lastError.at` and `lastFallback.at`. Snapshot and text
unchanged. `tests/llmStatusOrderTest.ts` added (found by `tests/runAll.ts`).
`tests/providerHealthTest.ts` itself is unchanged: with the cause fixed, its
section 5 no longer depends on the clock.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before (`llmStatusOrderTest`) | 2 passed, 2 failed: success then failure read "online"; fallback then success still showed "answered by Groq" |
| Pass-after | 4 passed, 0 failed |
| Related tests | providerHealthTest 55/55, providerFailoverTest 13/13, providerIsolationTest 26/26, healthStatusTest 10/10, dashboardLabelTest 14/14, strictModelIdentityTest 23/23, modelRouteCorrectionsTest 48/48 |
| Typecheck | clean |
| Full CI (Linux) | 271 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified; the GitHub windows check runs on the
push. 05b review: no separate review session.
