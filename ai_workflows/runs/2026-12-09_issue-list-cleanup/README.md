# 2026-12-09 — False alarms, issues that never closed, and the blamed file (fixes A, B, D)

> **Approved by the owner** (2026-12-09) after reading their own issue list
> (17 open issues), from a table of fixes A to D: A "Approve", B "Approve",
> D "Approve", C "Approve after A and B".
>
> Protected files changed with that approval:
> - `self_healing/selfHealingManager.ts` (A);
> - `core/issueStore.ts` (B);
> - `core/obsidianMirror.ts` (B, closed notes; asked and approved separately).
>
> C (the state-machine bug) is next, on its own.

## What the owner's list showed

Of 17 open issues, only 3 were a real fault. Two were false alarms, and 11
were one-off tool failures that nothing ever closed. The 3 real ones were
refused state changes, and the cause rule blamed the state machine that
refused them ("high").

## A. False alarms

**Root cause:** `self_healing/selfHealingManager.ts` read a service's output
and exit too broadly.

**1. Ctrl+C exit:**
- **What happened:** Ctrl+C in JARVIS's window reaches every Python service
  in it. On Windows they end with 3221225786 (`STATUS_CONTROL_C_EXIT`,
  0xC000013A) before JARVIS's own shutdown runs. Vision was recorded as
  failing 5 times this way.
- **Change:** that code, also when written as -1073741510, is now logged as
  "closed by Ctrl+C". It is not recorded and not restarted.

**2. Quoted speech:**
- **What happened:** any stderr text with "failed to" or "error:" counted as
  an error, including `tts.py`'s log of the sentence it is about to say
  ("Queued: Failed to enable full control…").
- **Change:** stderr is read line by line, and lines that only quote speech
  ("Queued:", "Speaking:") are skipped. They are also dropped from what is
  recorded, so an issue is named after its real error.

**Unchanged:** tracebacks, "ERROR:" lines, other non-zero exits (recorded
and restarted), and stops JARVIS asked for.

The process-watching code moved into one method, `watchProcess()`, so it can
be tested with a stand-in process. No behaviour changed in the move.

## B. Issues that never closed

**Root cause:** the issue store resolved an issue only when its voice or
model pipeline worked again. A tool's own success never closed its issues.

**Change, automatic** (`core/issueStore.ts`):
- When a tool runs successfully again (the tool registry's ledger success
  "<tool> ran"), that tool's open runtime, outside-service, environment and
  unknown issues from before the success are resolved. The evidence is
  "<tool> ran successfully again".
- Unchanged:
  - another tool's success closes nothing;
  - a suspected code defect still needs a check;
  - a failure that comes back reopens the issue and counts as a return.

**Change, by hand** (`self-heal close <id> [<id> …]`):
- Closes issues as CANCELLED with the reason "closed by you". Nothing is
  deleted.
- The reply names unknown and already-closed ids.
- An issue a running repair is working on is refused.
- By voice, the command needs "Jarvis".
- A closed issue that fails again reopens.

**Obsidian** (`core/obsidianMirror.ts`):
- A closed issue's note moves to "02 Resolved Errors", headed "Closed".
- When the issue reopens, its note moves back.
- A note JARVIS did not write is never moved or changed.

## D. The blamed file

**Root cause:** the "one defect in a file" rule used the first frame in
JARVIS's source. For an error that a check raises on purpose ("ILLEGAL
TRANSITION REJECTED"), that frame is the check itself, not the code that
asked for the refused step.

**Change** (`core/issueRelations.ts`, using the stack frames already kept
with each error):
- An error that is not a programming error, and that another file called,
  is blamed on the caller:

  | Callers | Cause stated | Confidence |
  |---|---|---|
  | One file | "a faulty call in <caller>" | 2 errors medium, 3 or more high |
  | Several files | "<check> refuses what several parts ask for (…): either those calls or its rules are wrong" | medium, never high (two explanations remain) |

- Programming errors (TypeError and the like) are still blamed on the file
  where they happened.

## Verification (Linux)

**New tests**, each failing before the fix:

| Test | Checks | Covers |
|---|---|---|
| `tests/selfHealFalseAlarmTest.ts` | 14 | A |
| `tests/issueCloseTest.ts` | 21 | B |
| `tests/issueRelationsTest.ts` | 34 → 37 | D (3 checks added) |

- The first A run found one more problem: a real traceback in the same
  chunk as a quoted line was recorded under the quoted line. Quoted lines are
  now left out of the recorded text.

**Deliberate breaks, each caught:**

| Fix | Breaks |
|---|---|
| A | Ctrl+C handling removed; the signed code dropped; quoted lines not removed; the speech pattern widened; quoted lines kept in the record |
| B | tool successes ignored; any tool's success closing all; code defects closed by a success; the "<tool> ran" match loosened; closed notes left in Active; the running-repair guard removed; the voice rule removed; the already-closed check removed |
| D | programming errors blamed on callers; several callers given high; refusal issues counted twice |

Two breaks were caught only after I strengthened their tests: the "ran"
match, and programming errors with a caller.

**Existing tests unchanged and passing:**

| Test | Passed |
|---|---|
| `selfHealingRestartPolicyTest` | 49 (1 skipped) |
| `selfHealingRestartOnceTest` | 28 |
| `selfHealingCrashWindowTest` | 8 |
| `faultInjectionTest` | 13 |
| `repairRunTest` | 82 |
| `repairRecurrenceTest` | 20 |
| `issueStoreTest` | 81 |
| `protectedPathsP6Test` | 43 |
| `secondBrainTest` | 108 |
| `pythonUtf8Test` | 5 |
| `childEnvCoverageTest` | 8 |
| `selfHealCommandsTest` | 41 |
| `selfHealSchedulerTest` | 34 |

Typecheck clean. Full CI suite: 314 passed, 0 failed, 9 skipped (Windows-only or live tests).

## What is left

- Not checked on the PC.
- The owner's 17 existing issues are not changed by this. A tool issue
  closes the next time that tool works; any of them can be closed with
  `self-heal close <id>`.
- C, the state-machine bug, comes next.
