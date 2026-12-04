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
- Not yet run on Windows.
