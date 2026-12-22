# 2026-12-22: A stop has one deadline, and a failed read has a name

> **Approved by the owner** (2026-12-22, "Start PR 2 locally"), as PR 2 of the process-containment design (v3).
> No protected file is changed and no dependency is added. Containment itself is PR 3.

## Why

Two findings from the owner's PC (Windows 10 build 19045, 2026-12-21):

- **A.** `tests/devServerOwnershipTest.ts` section 15 (budget 3 s, grace 2 s) gave "outcome unknown" after 5,025 ms,
  while both servers did end. After the call's time ran out, every remaining step had its own limit, about 6.3 s
  together. One PowerShell process list takes about 2.2 s on that PC.
- **B.** A start was "unverifiable: … could not tell which process holds it", and nothing said whether netstat or
  PowerShell had failed.

**Reproduced on Linux** before the change, with a stand-in PowerShell that takes 2.2 s: no answer within 5,005 ms.

## Change (`tools/devTools.ts`; not protected)

- **One deadline** (`clockOf`, `StopTime`), replacing the separate limits (`QUICK`, `stepSignal`):
  - fixed when the call's signal aborts, because the budget pauses while the owner answers: abort + grace − 300 ms;
  - shared by every server and step of a stop, less what the later steps still need;
  - the grace is read by the sandbox's own rule (`stopGraceMs`, copied: the sandbox does not export it).
- **What is never cut short for time:** the first process list, which says what to stop, and the forced stop. Each
  gets at least 1.5 s on Windows (0.5 s elsewhere), also with a grace of 0.
- **A later process list is not started** when one as slow as the last few could not end in time.
- **A step that never returns** is cut off, whatever it is.
- **Each stop reports** (`stops[]`) its `outcome` and the time of each step (`steps`):

| Outcome | When |
|---|---|
| `timeout` | The call's time ran out before every tracked process was confirmed ended and the port closed |
| `failed` | Something still runs or the port is open with time left, or JARVIS may not stop a process |
| `unverifiable` | Nothing known is left; only containment (PR 3) can show that nothing else is |

- **A start whose port owner is unknown** says which read failed, how, and after how long, for example
  `port list (netstat, TCP) timed out after 10.0 s`. Never the program's output or error text.

The status of a check (verified, failed, unverifiable) is decided as before.

## Not changed, and known

- This makes the answer come in time. It does not make a stop faster: on a slow PC a stop with a short grace ends as
  "timeout" more often, and says so.
- After such a timeout on Windows the npm wrapper may have ended while the server still runs. JARVIS then no longer
  lists it and cannot stop it again (as before this change). Containment removes this.
- `JARVIS_TOOL_STOP_GRACE_MS=` left blank, as in `.env.example`, means 0 ms to the sandbox (protected), not the
  documented 5,000. This change copies that rule and still ends the server; the sandbox itself is not changed.

## Tests

`tests/devStopDeadlineTest.ts`, written first: 30 of its first 41 checks failed before the change. Two more cases came
from reviewing the change, each failing first: a stop that begins after the time ran out must still read what to stop,
and a time-out while waiting for the port is a "timeout".

## Verification (2026-12-22)

- **Linux, full suite:** 338 passed, 0 failed, 1 blocked (needs Windows), 5 failed as expected on a host without
  Windows, Redis, the voice environment or an API key, 3 skipped.
- **Break checks:** four parts of the change undone one at a time; the new test failed each time.
- **CI on `cb582ee`:** Windows (Server 2025) 341 passed, 0 failed; Linux 339 passed, 0 failed.
- **CI on `83dd074`, Windows:** 2 failed.
  - `devStopDeadlineTest`: a fault in the test (CRLF checkout), fixed in `cb582ee`.
  - `errorRecoveryTest`: "DevTools: Cannot find context", in browser code this change does not touch. It did not come
    back on `cb582ee` and is **not fixed**: `evaluateFixed` (`perception/cdpClient.ts`) makes a world in the page and
    then runs a script in it, and the page can change in between. Likely, not proven. A separate change.
- **Owner's PC** (Windows 10 build 19045, `cb582ee`): `devServerOwnershipTest`, `devStopDeadlineTest` and
  `devStopPortLagTest` pass. Section 15 of the first is finding A. It took 380 s, with the runner's limit raised for
  that run: the normal limit (310 s) stopped it before section 15.
