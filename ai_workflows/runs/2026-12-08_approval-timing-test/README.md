# 2026-12-08 — The approval timing test measures the time that passed

> **Approved by the owner** (2026-12-08): fix only the timing problem in
> `tests/approvalBudgetR31Test.ts`; measure the real elapsed time instead of a
> fixed 400 ms allowance; weaken no approval, timeout or security check; add
> checks for a slow or busy Windows machine. A separate PR from PR #52.
> Only the test file changed (no protected file).

## 01 The failure

GitHub's `windows` job failed twice on the same check, `T2` (a question asked
just after another was withdrawn):

| Run | Commit | Measured | Allowed |
|---|---|---|---|
| 2026-12-07 `main` (`dbd9db9`) | before PR #52 | typed answers count in 803.8 ms | 1100–1500 ms |
| 2026-12-08 PR #52 (`12de149`) | — | 59598.7 ms | 59600–60000 ms |

The same commit `12de149` passed the job in its other run and on PR #52's
re-run. The approval code was not involved: the check allowed a fixed 400 ms
(300 ms in the similar S1 check) between the moment the grace starts and the
measurement, and the test runs ten child processes at once. On a loaded
Windows runner more than 400 ms passed.

## 02 The change (test only)

- The child process records `performance.now()` just before and after the
  withdrawal, just before and after the next question is asked, and at the
  measurement. The allowed range is computed from these times, with 2 ms for
  `Date.now()`'s whole milliseconds, using the gate's own rule (the rest of the
  grace held to 0..grace). The old upper limits (the grace; 30 s + the grace)
  are kept.
- The same for S1: the plain question's deadline and the goal question's
  grace and deadline (it had a fixed 300 ms).
- New: the same cases on a busy machine. The child blocks itself 350 ms
  before each measurement (and before the question after a withdrawal). 350 ms
  is over the old allowance and inside the 1.5 s grace, so "a yes typed at
  once is not taken" still applies.
- Unchanged: every other scenario and every safety check (open, a stale "yes"
  not taken, still open, nothing decided, a yes approves, the 30 s deadline).

On a normal run about 104 ms pass between the withdrawal and the measurement,
so the allowed range is a few milliseconds wide instead of 400 ms: stricter.

## 03 Verification (Linux)

- Before: 78 passed, 0 failed (71 s).
- Step A, the busy cases with the old fixed allowance: 78 passed, 4 failed
  (the Windows failure reproduced).
- Step B, measured bounds: 82 passed, 0 failed.
- Defects put into `security/approvalGate.ts` for the check only, then
  restored (the file is unchanged): the grace after a withdrawal ignored
  (18 fail); the deadline not moved by the grace (9 fail); the grace counted
  from the new question (10 fail; the test's own 300 s guard ended it).
- Typecheck clean; full CI suite: 308 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 04 What is left

- The Windows CI job on this PR is the real check of the fix.
