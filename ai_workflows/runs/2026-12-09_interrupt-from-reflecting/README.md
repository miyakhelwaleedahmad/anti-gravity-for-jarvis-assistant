# 2026-12-09 — interrupt() threw from REFLECTING and REPAIRING (fix C, problem 1)

> **Approved by the owner** (2026-12-09): "okay the bugs and defects that you
> captured fix it step by step not at once". The approval came after the exact
> change was shown. Protected file changed: `core/agentStateMachine.ts`.
> Not changed: `core/orchestrator.ts`, the transition table.

## Root cause

- On the owner's PC: `ILLEGAL TRANSITION REJECTED: REFLECTING -> INTERRUPTED`
  (issue `iss-c30217c50b6d`). It happened when the owner spoke while JARVIS
  was still finishing a request: the `speech_detected` barge-in in `jarvis.ts`
  calls `interrupt()`.
- `interrupt()` first checks `INTERRUPTIBLE_STATES`, which says an emergency
  interrupt is legal from these states "regardless of the normal transition
  table". It lists REFLECTING and REPAIRING.
- It then went through `transition()`, which checks the table. The table does
  not list INTERRUPTED for those two states, so it threw.
- Reproduced:
  - `interrupt()` from REFLECTING threw;
  - from REPAIRING it threw;
  - from OBSERVING it worked.

## Change

- `transition()` and `interrupt()` now share one private path, `_request()`,
  with the same queue and re-entrancy guard as before.
- Only `interrupt()` passes it the emergency flag. That flag lets INTERRUPTED
  through only from a state in `INTERRUPTIBLE_STATES`.
- Unchanged:
  - the table;
  - every other move;
  - every other caller, still checked as before;
  - `interrupt()` from IDLE is still ignored.

## Not in this change: problem 2

The two refused moves to PLANNING (issues `iss-31cd837e8872` and
`iss-ed5b5b8a34cb`) were already guarded for typed input by N-PC2 on
2026-11-02. Whether they are older than that guard is still unknown; the owner
will check their dates on the PC. The code involved is `core/orchestrator.ts`,
which the owner has said not to modify.

## Verification (Linux)

- **New test:** `tests/interruptEmergencyTest.ts`, 18 checks. Before the fix:
  - both interrupts threw;
  - the run stopped at the first unguarded one.

  After the fix, 18 passed.
- **Deliberate breaks, each caught:**
  - `interrupt()` back on `transition()` (4 checks fail);
  - the flag dropped from the queue (1);
  - every `transition()` given the flag (2).

  One break was not caught: letting the flag skip its target check. That
  changes no behaviour, because only `interrupt()` sets the flag, and only for
  INTERRUPTED from a state it has already checked. The target check is a
  second safety layer.
- **Existing tests unchanged and passing:**

  | Test | Passed |
  |---|---|
  | `watchdogUnitTest` | 15 |
  | `duplicateEventsTest` | 7 |
  | `listeningRecoveryTest` | 17 |
  | `supersededRequestTest` | 13 |
  | `speechTimingUrlsTest` | 32 |
  | `transitionLoggingTest` | 5 |
  | `interruptGatingTest` | all |
  | `bargeInEchoTest` | all |

- Typecheck clean. Full CI suite: 313 passed, 0 failed, 9 skipped (Windows-only or live tests).

## What is left

- Not checked on the PC.
- Problem 2 waits for the issue dates.
