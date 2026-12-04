# 2026-12-04 — A dev server stop that worked was reported as failed

> Windows CI, 2026-12-03 (`scenarioIntegrationTest`; passed on one re-run).
> Short-form record. `tools/devTools.ts` is not a protected file.

## 01 Intake (Windows CI log)

```
[TaskGraph] ❌ Node "task_1_dev" failed [fatal] (attempt 1/1): VERIFICATION_FAILED: dev reported success,
  but the check found that process 7676 (port 64528): stopped, port still open.
```

## 02 Diagnosis

- `stop_server` stops the process tree and waits for the process to end
  (`stopAndWait`). It then checked the port **once, at once**.
- On Windows the server runs as `cmd /c npm run …`. The process JARVIS
  watches can end a moment before the node process under it lets go of the
  port. So the check found the port still open, and a stop that worked was
  reported as failed.
- This is not only a test problem. The owner's "stop my web server" could get
  the same false failure on the PC.

## 03 Plan and implementation (`tools/devTools.ts`)

- After the process has stopped, the port gets up to
  `JARVIS_DEV_PORT_CLOSE_MS` (default 5 s) to close, checked every 0.1 s.
- A port that is still open then is reported as before: `port still open`,
  failed.
- If the process itself did not stop, the port is checked once, as before.
- `.env.example`: the new setting.

## 04 Verification

- `tests/devStopPortLagTest.ts`: 5 checks.
  - A stand-in server hands its port to a helper outside its process group.
    The helper keeps the port for a set time after the server has gone, like
    the Windows lag.
  - With the old code, 2 fail: the 0.8 s lag gave "stopped, port still open",
    and a port that never closed was reported after 0.1 s.
  - With the fix, all 5 pass. A port that never closes is reported after the
    limit (2.6 s with a 2.5 s limit).
- Existing tests:
  - `filesAndDevToolsTest` 52/52
  - `diagnosisRulesTest` 18/18
  - `scenarioIntegrationTest` 36/36
  - `errorRecoveryTest` 18/18
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`, with the
  vector-delete-queue fix): 290 passed, 0 failed, 9 skipped.
- Correction to the test, found in a later full CI run on Linux. Check 1
  failed once under load, with the fix in place: "stopped, port still open".
  - The stand-in helper noticed the server's exit by polling its pid. A dead
    process can stay a zombie for seconds, and `kill(pid, 0)` still succeeds
    on it, so the helper held the port past the limit.
  - It now notices the exit when the pipe the server holds open closes.
  - After the correction:
    - 3 runs pass;
    - 4 runs at the same time pass;
    - with the old `tools/devTools.ts`, 2 checks still fail.
  - No check was changed.
- Second correction to the test, from Windows CI on PR #31. Check 2 ("the
  port never closes") failed there: "stopped, port closed" after 62 ms.
  - On Windows JARVIS stops a server with `taskkill /T`, which also killed
    the helper the server had started. The lag never happened.
  - The helper is now started by the test itself, outside the server's
    process tree.
  - The server keeps a control connection to it, and the helper notices the
    server's death when that connection closes.
  - On Linux after this correction:
    - 3 runs pass;
    - 4 runs at the same time pass;
    - with the old `tools/devTools.ts`, 2 checks still fail;
    - no helper is left running.
  - No check was changed.
- Windows: the fix's check 1 passed on Windows CI. The corrected test is
  checked there by this PR's next CI run.

## 05 Owner's PC (2026-12-04, after PR #31)

- Run directly (`pnpm exec tsx tests/devStopPortLagTest.ts`), every check was
  refused. On the owner's PC the temp folder is under `AppData`, which JARVIS
  treats as a system folder on purpose.
  - The test runner (`tests/runAll.ts`) moves the tests' temp folder to
    `%USERPROFILE%\.jarvis-test-tmp` for exactly this. Run through it
    (`--only=…`):
    - `vectorDeleteQueueTest` passed;
    - `forgetReachesVaultTest` passed;
    - `devStopPortLagTest` passed section 2 (the port never closes: reported
      after 2.9 s).
- Section 1 failed: "the server stopped at once (exit code 1)".
  - The stand-in server connected to its helper at once.
  - The test waited at most 5 s for the helper to start, and a cold `node`
    start on the owner's PC took longer.
  - Third correction to the test:
    - the stand-in server retries the connection every 0.2 s;
    - the test waits up to 30 s for the helper.
  - Linux after it:
    - 3 runs pass;
    - a copy whose helper starts 6 s late passes 5/5;
    - with the old `tools/devTools.ts`, 2 checks still fail.
  - No check was changed.

