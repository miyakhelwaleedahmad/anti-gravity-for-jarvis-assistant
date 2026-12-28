# Rust brain, phase 1, pieces 3 to 5: memory, agents, goals, the tools at work, and the whole program from outside

## 01 Request

The owner, 2026-12-28: "Start phase 1." Pieces 1 and 2 are in `2026-12-28_rust-brain-recordings/`.

## 03 Change

Only tests and documents. Nothing in JARVIS itself was touched.

| Where | What |
|---|---|
| `tests/record/memory.ts` | facts, a life of facts, the memory put before a model, notes in a vault |
| `tests/record/work.ts` | agents and goals: limits, splitting, failures, schedules |
| `tests/record/doing.ts` | the tools at work, where no test called them; git; what agents write for each other |
| `tests/record/outside.ts`, `tests/record/scenes.ts`, `tests/brainOutsideTest.ts` | the whole program, started in an empty folder: 28 situations of hearing and speaking, the window's port, strangers at the port, start and end |
| `tests/runAll.ts` | that test may take 5 minutes (46 seconds on Linux) |

## 05 Verification

| Check | Result |
|---|---|
| Recorded, then compared again, Linux and Node for Windows under Wine | 5,866 and 8,430 the same |
| The program from outside, fifteen runs, twelve of them four at a time and three with the processor overloaded | 75 of 75 the same each time |
| Another program in JARVIS's place (`JARVIS_BRAIN_UNDER_TEST`) | a wrong one fails; JARVIS itself, started that way, passes |
| Full suite on Linux | 381 passed, 0 failed (2 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped) |
| Real Windows | GitHub's `windows` job of this pull request |

The first try with a wrong program passed: the recorder had cleared that setting and started the real JARVIS. Without this check the
Rust brain could have "passed" without running. It is fixed, and the test names the program it looked at.

One scene was not steady at first ("stop" in the same millisecond as "Jarvis": 3 of 10 runs differed in the order of two messages).
That race is in today's brain and harmless; the script now leaves 0.25 seconds between them, as a person does.

## 06 Found on the way

Eight mistakes of today's brain in all, listed in `tests/recordings/README.md`. None is changed here.

## 07 Left

The measuring on the owner's PC (`2026-12-28_rust-brain-measuring/`). Then the owner decides about the numbers.
