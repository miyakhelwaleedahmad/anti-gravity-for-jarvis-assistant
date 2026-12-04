# 2026-12-04 — The window session was restarted while it was still starting

> Owner's PC, 2026-12-04 09:32–09:34, a cold start. Short-form record.
> `perception/windowsState.ts` is not a protected file.

## 01 Intake (owner's log)

```
[windowsState] OPT-PS-1: Persistent PowerShell session started.          (09:32:33, at start-up)
[windowsState] Poll failed (non-fatal): PS query timed out after 15000ms  (the first window query)
[windowsState] PowerShell has not finished a query in 30s — restarting the session.
[windowsState] PS session restarting (attempt 1/5)...
[windowsState] OPT-PS-1: Persistent PowerShell session started.
[windowsState] Poll failed (non-fatal): PS query timed out after 15000ms
```

At the same time Whisper took 61 s to import, the offline voice 23.7 s to
start, and the memory model was loading.

## 02 Diagnosis

- The persistent PowerShell session's first query starts PowerShell and
  compiles a C# helper (`Add-Type`). It may take 15 s before it times out.
- A query that timed out is left to finish. But when it is still running 30 s
  later, the session counts as stuck and is killed and restarted.
- At a cold start the first query took longer than that. The restart threw
  the half-done work away. The new session had to start and compile again,
  under the same load, and timed out too.
- After 5 restarts the session is given up for the whole run, and every
  window reading then uses a one-shot PowerShell with a 2 s limit.
- On warm starts (10:38 and 12:20 the same day) the problem did not appear.

## 03 Plan and implementation

- The session's first query (the warm-up) gets its own limit before the
  session counts as stuck: `warmupStaleLimitMs`, default 120 s. A later
  query that is stuck restarts the session after 30 s, as before.
- While the warm-up runs, nothing waits on it:
  - background polls keep the last result;
  - actions read a fresh window list, as they already did while the session
    was busy.
- When a warm-up finishes after its timeout, the log says how long it took:
  `PowerShell finished its first window query after 42.0s …`. This gives the
  real figure on the owner's PC.
- The warm-up's timeout message says it is left to finish.
- File: `perception/windowsState.ts` (`PersistentPSSession`).
- Test: `tests/windowsStateWarmupTest.ts`.

## 04 Verification

- `tests/windowsStateWarmupTest.ts`: 10 checks with a stand-in PowerShell.
  - With the old code, 4 fail: the warming session was killed after the
    normal limit, and no time was logged.
  - With the fix, all 10 pass.
  - While writing it, two of the test's own waits were too short to reach
    the limit they test (the age counts from the timeout, not from the
    query). They were lengthened; no check was changed.
- Existing tests: `windowsStateSessionTest` 11/11, `windowsStateFreshnessTest`
  17/17.
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`): 287 passed,
  0 failed, 9 skipped (Windows, Redis or a live API). The new test is counted.
- Not yet tested on the owner's PC (needs a cold start).
