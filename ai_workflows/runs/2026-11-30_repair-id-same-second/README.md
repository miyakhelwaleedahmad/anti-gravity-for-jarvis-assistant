# 2026-11-30 — Two code-repair proposals in one second got the same branch

> Owner request 2026-11-30: "yes fix it and then push it". Short-form record.
> Protected file: `core/codeRepair.ts` (`_config/RUNTIME_PROTECTED_FILES.md`);
> the owner's request is the approval. Deviation: the reproduction test and
> the fix were written before this record (in that order); the diagnosis was
> posted on PR #16 first.

## 01 Intake

GitHub `build-and-test`, head `bc15a94`, Coverage step:
`codeRepairPhase3Test` failed with `git worktree failed: … fatal: a branch
named 'jarvis/repair/ce77da41291f-20261130072354' already exists`. The Test
step of the same job passed all 272 tests.

## 02 Diagnosis

- `core/codeRepair.ts` `proposeCodeRepair()`: `repairId = <issue id>-<time to
  the second>`; the branch is `jarvis/repair/<repairId>`
  (`core/worktreeExecutor.ts`), and a PROPOSED run keeps it for review.
- The test's cases build their issue the same way, so each has the same issue
  id; two cases in the same second ask git for the same branch, and the
  second is refused. Under coverage the cases ran fast enough to share a
  second.
- On a PC it takes two proposals for one issue within a second, or one
  proposal right after another for the same issue. Rare, but the same defect.

## 02b Reproduction

`tests/codeRepairSameSecondTest.ts` (fixture from `tests/codeRepairTest.ts`,
real git and worktrees, scripted author and reviewer, `now` fixed): on the old
code 3 passed, 3 failed with the same git error as CI.

## 03 Patch plan / 04 Implementation

`repairId` gains a random 4-hex suffix (`crypto.randomBytes(2)`): still the
issue id and the time first, still within the worktree id rule
`^[a-z0-9][a-z0-9-]{2,60}$`.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 3 passed, 3 failed |
| Pass-after | 6 passed, 0 failed |
| Related tests | codeRepairTest 43/43, codeRepairPhase3Test 18/18 |
| Typecheck | clean |
| Full CI (Linux), with the PowerShell change | 273 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified; the GitHub Coverage step runs on the
push. 05b review: no separate review session.
