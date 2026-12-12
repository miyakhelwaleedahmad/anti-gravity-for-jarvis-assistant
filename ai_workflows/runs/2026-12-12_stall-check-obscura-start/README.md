# 2026-12-12: A finished step counted as its own stall; Obscura start limit 30 s

> **Approved by the owner** (2026-12-12): both fixes, including the change to the protected
> `core/orchestrator.ts`.

## What the owner saw (first real Obscura request, owner's PC)

Typed: "use obscura to open github.com and tell me the page title".

1. The first Obscura start took over 15 s and was stopped ("Obscura did not start within 15 s"). The task graph
   tried again (safe: nothing had happened) and the second start worked: `Started (pid 10016, protocol
   2024-11-05, 38 tools listed)`.
2. Obscura loaded github.com and JARVIS's own check confirmed it: `✓ obscura_browse: checked — the page
   https://github.com/ loaded; some of its resources did not finish within 30 s.` The step took 46 s.
3. Right after that, `MID-CHECK: 1 stalled node(s): task_1_obscura_browse` and `Mid-execution abort`. The plan
   was interrupted, "I detected a critical failure mid-execution and stopped" was spoken, and the reply said the
   navigation had timed out because of a network error. It had not.

## Cause

The orchestrator runs the stall check right after a step returns its result, while that step is still marked
running. A step that took over 30 s therefore counted itself as stalled. Any step over 30 s was affected, not
only Obscura.

The first start was probably slow because JARVIS was still loading its speech and memory models (27% RAM
free); 3.0 s on the idle PC in Phase C. Not proven.

## Change

- `core/reflectionEngine.ts`: `midExecutionCheck` takes the id of the node that just finished and skips it.
  Other nodes running for over 30 s are still stalled.
- `core/orchestrator.ts` (protected, owner-approved): passes the finished node's id.
- `control/obscura/obscuraConfig.ts`: `startTimeoutMs` 15 s → 30 s. A timer only; no memory cost. The call limit
  (40 s) and page check (15 s) are unchanged.
- `core/tools/obscuraBrowserTools.ts`: comment updated (start 30 s).

## Verification

- `tests/stallCheckFinishedNodeTest.ts` (new): 7 of 12 checks failed before the change (the owner's log
  reproduced: plan interrupted, "critical failure" spoken, result kept). 12 of 12 pass after, including a step
  still running after 30 s beside a finished one, which still stops the plan.
- Full Linux suite: see the PR.

## Not verified

- Not run on the owner's PC.
- The stall threshold is still 30 s. One Obscura call can take up to 30 s start + 30 s navigation + 15 s page
  check. If another step finishes while an Obscura step has been running for over 30 s, the Obscura step is
  still treated as stalled.
- GitHub's scripts are too slow for Obscura v0.2.9 (`evaluation timed out`), so github.com takes its full 30 s
  navigation time. Obscura's limit, not changed here.

**Status:** IMPLEMENTED, LINUX-VERIFIED (no separate review)
