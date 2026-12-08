# 2026-12-08 — Idle healing and during-conversation healing (Phase 4, step 4)

> **Approved by the owner** (2026-12-08): "start 4". Protected file changed
> with explicit approval: `jarvis.ts`. The scheduler starts at startup, next
> to the issue recording. Not changed: `core/deterministicRoutes.ts`,
> `core/orchestrator.ts`, `core/conversationBus.ts`, `core/repairRun.ts`,
> riskEngine, approvalGate, the code-repair safeguards.

## What was missing

Step 3 saved the `self-heal idle` and `self-heal conversation` switches, but
nothing acted on them. JARVIS repaired only when asked.

## Change

New `core/selfHealScheduler.ts`. Both modes stay **off by default**. Every
15 seconds it makes one decision:

- **A repair is already running** (manual included): nothing.
- **Idle healing** (`self-heal idle on`):
  - **When:** after 3 minutes with no conversation and no speech
    (`JARVIS_SELFHEAL_IDLE_MIN`), at most once every 30 minutes
    (`JARVIS_SELFHEAL_IDLE_GAP_MIN`), and only for errors that are new or
    changed since their last investigation.
  - **What:** it investigates them. If one can be repaired at runtime, it
    runs the existing repair. Otherwise it investigates only and starts no
    repair run.
  - **When the owner speaks:** the repair stops. The restart under way
    finishes and nothing new starts. Idle healing then waits for 3 quiet
    minutes again.
- **Conversation healing** (`self-heal conversation on`):
  - **While the owner talks** (or within a minute of the last activity): a
    new error is investigated at once, which interrupts nothing. If its
    repair is a restart, the restart is **queued**.
  - **After a minute of quiet:** the queue runs.
  - **The queue is dropped** for an error fixed meanwhile, and when the mode
    is switched off (by command or in the settings file).
  - **`self-heal now`** runs at once and empties the queue.

**What does not change:**
- The only repairs are the existing runner's: restarts of JARVIS's own voice
  services.
- A code defect is investigated only. Code repair still needs the owner's
  typed approval and is never merged.
- Detection, recording, and the existing restart of a crashed process are
  unchanged.

`self-heal status` shows each mode with its timing, what is queued until the
owner finishes, and whether the scheduler is running. Switching a mode on
says what it will do.

## Verification (Linux)

- New `tests/selfHealSchedulerTest.ts` (34 checks), with a stand-in
  conversation bus and clock. Its first run failed on two checks. One was the
  `jarvis.ts` line, not yet added. The other was a mistake in the test (its
  stand-in clock was ahead of the real one), which I fixed. Everything passes
  now.
- Deliberate-bug checks, each caught:
  - idle timing ignored;
  - the 30-minute gap ignored;
  - unchanged errors repaired again;
  - the conversation rule removed;
  - talking not stopping an idle repair;
  - a running repair not blocking the scheduler;
  - the queue kept after the mode is switched off;
  - a fixed error still run from the queue;
  - errors that cannot be repaired at runtime run anyway;
  - `self-heal now` not emptying the queue;
  - quiet time counted while talking.

  The first run of these checks missed four of them; I strengthened the
  tests, then each was caught. One check, the early "both off" exit, changes
  no behaviour and was kept.
- One Step 3 check now expects new wording.
  - It checked that the "on" reply said the mode was "not built yet". That is
    no longer true.
  - It now checks that the reply describes the mode, and that it says honestly
    that nothing acts while the scheduler is not running.
- Existing tests unchanged and passing:
  - `selfHealCommandsTest` 41;
  - `issueRelationsTest` 34;
  - `repairRunTest` 82;
  - `repairRecurrenceTest` 20;
  - `issueStoreTest` 81;
  - `selfHealingCrashWindowTest` 8;
  - `cliInputTest` 4;
  - `followUpFilterTest` 12.
- Typecheck clean. Full CI suite: 312 passed, 0 failed, 9 skipped (Windows-only or live tests).

## What is left

- Not checked on the PC.
- When a repair run finishes, the runner says its result once the
  conversation is idle (existing behaviour). An idle repair therefore speaks
  its result even if the owner is away.
