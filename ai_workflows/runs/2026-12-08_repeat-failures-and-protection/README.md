# 2026-12-08 — Repeating failures are flagged; the self-healing safety files are protected (Phase 4, step 2)

> **Approved by the owner** (2026-12-08): "approve" (Step 2: R1 and R3).
> Protected files changed with that approval: `core/repairRun.ts`,
> `core/worktreeExecutor.ts`, `ai_workflows/_config/RUNTIME_PROTECTED_FILES.md`.

## R1. A failure that keeps coming back

**Root cause.** The issue store counts how often a resolved issue returns
(`recurrenceCount`), but `planFor()` in `core/repairRun.ts` received only the
issue's kind: a speech crash that came back ten times got ten restarts, and
nothing said that a restart was not holding.

**Change.** An issue that came back `JARVIS_REPAIR_RECURRENCE_LIMIT` times
(default 3; 1 to 100, anything else is 3) is still restarted, so the voice
keeps working. Its plan carries the count and the last error (redacted), and:

- the reply to "heal yourself" adds: "<service> has come back N times after
  being fixed, so restarts are not holding and a deeper cause is likely (last
  error: …). Say "propose a code repair" if it points at JARVIS's code, or
  check this PC.";
- the report item starts with the same, so the 300-character limit never cuts
  it;
- the spoken result adds "<service> keeps coming back after restarts, so a
  deeper cause is likely";
- "why can't you fix it" explains it;
- the issue's next action and history say it (shown in its Obsidian note).

Unchanged: one restart per attempt and the two-attempt limit; nothing new
runs on its own; code defects, outside services, missing programs and
refusals are planned as before; code repair still needs the owner's typed
approval.

## R3. The self-healing safety files

`self_healing/repairExecutor.ts` (blocked commands, allowed packages, `.venv`
only), `self_healing/recoveryPlanner.ts` and `self_healing/selfHealingManager.ts`
are added to the protected list and to `PROTECTED_RUNTIME_PATHS`, so code
repair refuses them (also written another way). The other `self_healing/`
files stay allowed. The owner can still change them, with approval.

## Verification (Linux)

- Before the change: `repairRunTest` 82, `protectedPathsP6Test` 43,
  `codeRepairTest` 43, `codeRepairPhase3Test` 18, `issueStoreTest` 81,
  `selfCheckTest` 77, all passing. After: the same.
- New `tests/repairRecurrenceTest.ts` (stand-in store, ledger and restarts):
  8 passed, 8 failed before (the passes are the unchanged controls); 16 passed
  after (20 with the review checks below).
- Deliberate-bug checks, each caught: recurrence never marked (7 fail); marked
  only above the limit (7); a recurring issue no longer restarted (9);
  `repairExecutor.ts` left off the protected list (1 here, and 2 in
  `protectedPathsP6Test`).
- Typecheck clean; full CI suite: 309 passed, 0 failed, 9 skipped (Windows-only or live tests).

## Review of PR #54 (Graphify bot), both fixed

- **P2: the reported "last error" was the first error.** An issue's
  `summary` is set when it is created. The note now uses the latest
  occurrence's message (redacted, first line).
- **P3: the warning was copied to other issues.** Issues restarted together
  (one service) shared the most recurring plan, so a fresh issue got the
  recurring one's warning in its next action and history. Each issue now
  carries only its own warning; the run's report item and reply still name the
  most recurring one.
- Checks added first and seen failing (18 passed, 2 failed), then 20 passed.
  The existing tests unchanged: `repairRunTest` 82, `protectedPathsP6Test` 43,
  `codeRepairTest` 43, `issueStoreTest` 81, `selfCheckTest` 77.

## What is left

- Not checked on the PC (needs a failure that comes back three times).
- Steps 3 and 4 (the self-healing service, CMD controls, idle and
  during-conversation healing, related errors, Obsidian) wait for approval.
