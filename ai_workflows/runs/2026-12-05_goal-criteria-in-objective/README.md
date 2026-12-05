# 2026-12-05 — Success criteria typed inside a goal were not saved

> Owner's PC, 2026-12-05, while testing Jev as the goal judge. Short-form
> record. `core/goalTools.ts` is not a protected file.

## 01 Intake (owner's PC log)

Typed at the `You:` prompt:

```
Create a background goal: find the three best free note-taking apps for Windows and recommend one. Success criteria: names three apps; recommends one of them with a reason.
```

```
[Orchestrator] ⚡ Deterministic command route: type="goal_create" target="{"kind":"temporary","objective":"find the three best free note-taking apps for Windows and recommend one. Success criteria: names three apps; recommends one of them with a reason"}"
[GoalManager] 📌 Goal "tgoal_mxa4e8g8_1kh85": executing → completed (success criteria met: every task completed with a result: 1 task(s) completed)
[GoalRuntime] goal_completed: … the top projects are genspark-ai/genoffice, nimbalyst/nimbalyst, and marswaveai/ColaMD. … What is uncertain is whether any of these candidates explicitly function as note-taking apps on Windows …
```

## 02 Diagnosis

- The goal route (`core/agentRouting.ts`) passed the whole sentence as the
  `objective`, with no `success_criteria`.
- `goal_create` (`core/goalTools.ts`) stored it as given. The goal had no
  criterion to judge, so only "every task completed with a result" was
  checked.
- The research answered with GitHub projects, not note-taking apps (a
  separate problem, below). The goal was still marked done, and the goal
  judge (Jev first, since `2026-12-05_jev-goal-judge/`) was never asked.

## 03 Plan and implementation (`core/goalTools.ts`)

- New `criteriaInObjective(objective)`. When `goal_create` gets no
  `success_criteria`, it takes "Success criteria: a; b" out of the objective
  and records each part as a judge criterion.
  - The marker counts only as its own sentence (after `.`, `!`, `?`, `;`, a
    dash or a new line) and only followed by `:`, a dash, "are" or "is". So
    "write the success criteria for my project" stays one objective.
  - "Success criterion" (singular), any letter case, criteria split by `;`
    or new lines, and a trailing full stop all work.
- Given `success_criteria`, nothing changes. No marker, or nothing after it:
  nothing changes.
- Every path that creates a goal goes through `goal_create`: the
  deterministic route, the planner and typed input. The protected
  `core/deterministicRoutes.ts` and `core/orchestrator.ts` are unchanged.

## 04 Verification (Linux)

- `tests/goalCriteriaInObjectiveTest.ts`: 20 checks.
  - Before the fix: the owner's sentence, through the same route
    (`matchDeterministicCommand`), kept the criteria in the objective and
    saved none. 5 passed, 12 failed (the controls passed).
  - After the fix: 20 passed. That includes the owner's sentence, four other
    wordings, and six controls, three of them goals about success criteria
    that stay whole.
- `delegationRoutingTest`, `goalApprovalTest`, `goalLearningTest`,
  `goalRecoveryTest`, `goalServiceTest`, `jevGoalJudgeTest` and
  `routeGoldenTest` pass.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 294 passed, 0 failed, 9 skipped
  (the usual 9).

## 05 What is left

- The owner's PC: the same typed goal, to see the criteria saved and judged
  (Jev first).
- Not fixed here: the research agents answered "find the three best free
  note-taking apps for Windows" with GitHub repositories that fit JARVIS
  (Node/TypeScript, CDP). That code is in `core/agents/`, which is protected,
  and the owner chose to leave it for now. With this fix the goal judge sees
  the criterion "names three apps" and can mark such a result not met.
