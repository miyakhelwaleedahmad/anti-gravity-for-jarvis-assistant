# 2026-12-22: On Windows a dev server ends with JARVIS

> **Approved by the owner** (2026-12-22, "Approve PR 3 plan"), as PR 3 of the process-containment design (v3).
> No protected file is changed. One new dependency: koffi 3.4.1 (MIT, published 2026-12-06), pinned.

## Why

When JARVIS crashed, a dev server it had started kept running and kept its port. PR 1 showed that a Windows job
ends the whole tree (60 of 60 crash runs, Windows 10 build 19045 and Server 2025), and that without one it stays.

## The owner's three choices

1. koffi may be added, to call Windows from JARVIS.
2. When a job cannot be made, the server starts all the same and JARVIS says it is not protected.
   (The design refused the start when koffi loads but the job fails. The owner's choice covers every case.)
3. Dev servers also end when JARVIS is closed normally. Before, they kept running.

## Change

- `system/windowsJob.ts`: the Windows calls (ten, 64-bit Windows only). The job has no name, its handle is not
  inheritable, it ends its processes when the handle closes, and nothing may break away from it.
- `system/devLauncher.mjs`: Node cannot start a process inside a job, so this small program starts first and does
  nothing until told.
- `system/processContainer.ts`: starts the launcher, puts it in the job, checks that, and only then sends the command,
  all in one turn of the event loop. A failure before that ends the launcher, which has started nothing.
- `tools/devTools.ts`:
  - **start:** the port's owner is looked up in the job, not in a PowerShell process list;
  - **stop:** a handle on each process, one call that ends them all, then success only when Windows counts no process
    **and** every handle shows the end (PR 1: the count alone came up to 34 ms early). No PowerShell. New outcome
    `forced`, the only one that is verified;
  - **a server that ends by itself:** what it left running is ended;
  - without a job everything works as before.
- `JARVIS_DEV_CONTAINMENT`: `auto` (default), `require`, `off`.

## Differences from the design

- No separate `pending_verification` outcome: an end not seen in time is `timeout`.
- No note in the shutdown log that servers were ended (T24): that is in `jarvis.ts`, which is protected.

## Limits

- Not in the job: a process made for the server by a Windows service, a scheduled task or WMI.
- Only servers (`start_server`), not `run` scripts. Not Linux or macOS (PR 4 of the design).
- On Windows a stop is always forced; the server gets no chance to finish its work. That was so before.
- koffi is native code inside JARVIS: a wrong call could crash it. `off` avoids it.

## Verification

| Check | Result |
|---|---|
| `tests/serverContainmentTest.ts` on Linux: launcher, no-job cases, stops, a server that ends by itself, another program on the port (a process group stands in for the job) | pass |
| Full suite on Linux | 340 pass, 1 unexpected failure, then fixed (that test and every dev-server test were run again and pass; the whole suite was not): `childEnvCoverageTest` could not see that the server's environment was filtered (it was). The filter is now applied where each program is started, and the new test starts a server with fake keys set |
| The same test with the code broken in eight ways | fails each time, in the section meant for it |
| `devServerOwnershipTest`, `devStopDeadlineTest`, `devStopPortLagTest`, unchanged | pass; they now set `off`, to keep testing servers without a job on Windows too |
| Real jobs (section 5: T1, T2, T4, T5, T5b, T6, T18, T24, T25) on Windows CI, commit `c39d7f9` | pass (59 s); the whole suite there: 344 pass, 0 fail |
| The same test on the owner's PC (Windows 10), `c39d7f9` | pass (169 s) |
| The first start after a reboot (T21), and with JARVIS itself instead of a stand-in, on the owner's PC | **not run** |

The runner prints only pass or fail for a passing test, so two details are not known: whether T4's outer job refused
ours or allowed it (both are accepted), and whether T25 saw a console host before the stop or crash.

`filesAndDevToolsTest` now expects a verified stop on Windows.
