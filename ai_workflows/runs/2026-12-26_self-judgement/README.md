# 2026-12-26: JARVIS judges its own tools

> **Protected file changed:** `core/orchestrator.ts` (one import, three lines). **Approved by the owner** (2026-12-26,
> "Approve the change", after seeing these lines).
> Phase 5 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

JARVIS counted which of its tools work, but used that only when asked about itself. The planner still chose a tool that
had failed three times in a row, and the owner heard of it after the failure. A plan is final, and nothing has run yet, at
one place only: in the orchestrator, after planning again and before the first step.

## 03 Change

- `jarvis-mind` 0.5.0 tells for each tool the failures in a row and how much proof there is: enough (five successes or
  more, at least nine of ten), little, or none (`interface/mind/src/judge.rs`). No percentages.
- `core/selfJudgement.ts` (new):
  - before a plan runs, one sentence names the tools in it that fail now or have never worked, how often, and, when it is
    clear, why in plain words: a key, no credit, not reachable, too slow, something missing. Never the raw error. The same
    tools are not named again within ten minutes.
  - the planner is told, as data, which tools fail now, so that it can choose another way.
- The window's tools screen shows the results of all time and the proof (window version 0.9.5).

It only speaks. It stops, allows and changes nothing, and no rule about approvals reads it (the test holds that).

## 05 Verification

| Check | Result |
|---|---|
| `tests/doubtBeforeStartTest.ts` (new), through the real orchestrator | 3 of 6 checks fail without the change; with it all pass |
| `tests/selfJudgementTest.ts` (new) and the related tests | pass on Linux |
| Rust tests, 1 new, and lint | pass on Linux |
| The owner's PC | **not run yet** |

## Known limits

- Requests that JARVIS answers without a plan ("open notepad") run at once and are not preceded by a doubt.
- Results are counted for each tool, not for each of its actions: the registry does not tell the action.
- The reason comes from this run of JARVIS; after a restart the count is known but not the reason.
