# 2026-11-30 — The first PowerShell window query times out at start

> Owner request 2026-11-30: "if it is don so move to next problem". Short-form
> record, filled in stage by stage. `perception/windowsState.ts`: check the
> protected list before any change.

## 01 Intake

Owner's PC, 2026-11-30, `pnpm start` runs:

```
[windowsState] OPT-PS-1: Persistent PowerShell session started.
...
[windowsState] Poll failed (non-fatal): PS query timed out after 15000ms
[windowsState] PowerShell has not finished a query in 30s — restarting the session.   (08:37 run)
[windowsState] PS session restarting (attempt 1/5)...
```

The timeout was logged in the 08:37, 08:39 and 09:40 runs.

## 02 Diagnosis (so far)

- `perception/windowsState.ts`: one PowerShell process is started when the
  module loads (`psSession.start()`), and the first poll's query must answer
  within `firstQueryTimeoutMs` (15 s); later queries within 4 s.
- The first query also compiles the C# helper (`Add-Type` for
  `FastWinAPI`), and on Windows PowerShell 5.1 that runs the C# compiler.
  It then reads `MainWindowTitle` for every process.
- It runs while the speech services and the vector model are loading.
- When it is still unfinished 30 s later, the session is killed and restarted,
  so the new session compiles the helper again.
- Open question, to be measured on the owner's PC with JARVIS closed: how long
  the first window query takes there (`tests/windowsStateSessionTest.ts`
  prints it).
- Measured on the owner's PC with JARVIS closed
  (`tests/windowsStateSessionTest.ts`, real PowerShell section): first query,
  helper compiled, **1378 ms**; again on the running session **74 ms**. At
  start the same first query took over 15 s, so the cause is everything
  loading at once, not PowerShell on this PC.
- `perception/systemStateObserver.ts` starts the background window poll at
  once (`setImmediate`) and then every 8 s; the window list is not needed in
  the first seconds. Requests that need the current list read it themselves
  (`getWindowsState` / `queryWhenFree`). Neither file is on the protected list.

## 02b Reproduction

`tests/windowsFirstPollDelayTest.ts`, written before the change, with
stand-in poll functions. On the old code: 2 passed, 2 failed (no delay
setting; 5 window polls in the first 250 ms).

## 03 Patch plan

- The background window poll (first run and interval) starts
  `JARVIS_WINDOWS_FIRST_POLL_DELAY_MS` (default 30 s, 0 = at once) after
  `start()`; log line `First window poll in 30s (speech services load first).`
- The Chrome, services and system polls start at once, as before.
- Until the first poll the state keeps its existing "the window list has not
  been read yet", so `get_active_window` and friends say so instead of
  guessing (A5a).

## 04 Implementation

`perception/systemStateObserver.ts`: `windowsFirstPollDelayMs` in the config
(`envMsOrZero`), the interval task skips until then, and the first poll is a
`setTimeout` (unref'd, cleared by `stop()`). `tests/windowsFirstPollDelayTest.ts`
added (found by `tests/runAll.ts`).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 2 passed, 2 failed |
| Pass-after | 4 passed, 0 failed |
| Related tests | systemStateSmokeTest 18/18, worldStateTest 20/20, honestReadToolsA5aTest 36/36, parallelizationTimeoutAuditTest and resourceUsageAuditTest passed |
| Typecheck | clean |
| Full CI (Linux) | 272 passed, 0 failed, 9 skipped (273 with the repair-id test) |

On the PC: `pnpm start` should log `First window poll in 30s` and no
`PS query timed out after 15000ms` at start.

## 07 Closure

Status: implemented and Linux-verified; PC check pending. 05b review: no
separate review session.
