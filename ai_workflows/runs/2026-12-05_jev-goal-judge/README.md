# 2026-12-05 — Jev as the goal judge (Phase 2, step 2)

> Owner's choice, 2026-12-05: option A, the goal judge. Short-form record.
> No protected file changed.

## 01 Intake

- Step 1 (`2026-12-04_jev-decisions-step1/`) added the Jev client. On the
  owner's PC, Jev answered in 0.6–1.4 s (median 0.8 s) for about $0.00002 a
  decision.
- The owner asked for step 2: use Jev inside JARVIS.

## 02 Diagnosis: where Jev fits

- Most of a reply's wait is the planning call to the main model in
  `core/orchestrator.ts`, which also writes the tool calls. Jev cannot replace
  it: it answers yes/no, a choice or a score, and writes no text or arguments.
- Asking Jev before every reply would add 0.6–1.4 s to every reply. The
  orchestrator is also protected ("do not modify").
- Outside the protected files, the closest fit is the goal judge
  (`core/goalVerifier.ts`, `modelJudge`). It asks the review model "was this
  criterion met?" and parses `{"met": true|false, "reason": …}`. That is a
  yes/no decision, which is what Jev is built for.
- Two options were put to the owner. A was the goal judge, with no protected
  files and normal replies unchanged. B was to hold and measure the
  orchestrator path first. The owner chose A.

## 03 Plan and implementation

- `core/goalVerifier.ts`: new `jevFirstJudge(fallback, { decide?, env?, sure? })`.
  - Jev off (`JARVIS_JEV_ENABLED`, the default): the fallback judges, as before.
  - `JARVIS_MODEL_REVIEW` set: the owner chose a reviewer, so it judges, as
    before.
  - Jev is asked one `noul` question, `met`, about the objective, the
    criterion and the evidence. The instructions match the review model's:
    use only the evidence, and not shown means not met.
  - Jev at least 80% sure, either way: its verdict is used. The reason says
    it was Jev and how sure, for example "Jev judged it met, 95% sure (a
    yes/no decision; Jev writes no reason)."
  - Jev unsure (between 20% and 80%), refusing, failing or throwing: the
    fallback judges, with its own reason and failure reason. One console line
    says why.
- `core/goalService.ts`: the goal runtime's judge is
  `jevFirstJudge(modelJudge())`.
- `.env.example`: the Jev section now says what uses it.

## 04 Verification (Linux)

- `tests/jevGoalJudgeTest.ts`: 24 checks.
  - Before the change: it fails (`jevFirstJudge` is not exported).
  - After it: 24 passed.
  - Covered: Jev off, the 80% and 20% boundaries, unsure, a refusal, a
    timeout, no credit, a throw, both failing (the review model's reason
    still reaches the owner), a configured reviewer, the question sent,
    through `verifyCriteria`, and the real client against a stand-in server.
- First run found a boundary bug: `1 - 0.8` is 0.19999…, so exactly 20% was
  not counted as sure. Fixed by comparing `1 - noul >= 0.8`.
- Goal tests: `goalAgentIntegrationTest`, `goalLearningTest`,
  `goalRuntimeMigrationTest`, `goalRuntimeTest`, `goalServiceTest`,
  `goalVerifierReasonTest`, `lowReviewFixesTest`, `modelRouteCorrectionsTest`
  and `verificationInconclusiveTest` all pass, as does `jevClientTest`.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 293 passed, 0 failed, 9 skipped
  (the usual 9).

## 05 What is left

- Not yet tested: Jev judging a real goal on the owner's PC. That needs
  `JARVIS_JEV_ENABLED=true` in `.env` and a goal with a judge criterion.
- Normal spoken replies are not faster: Jev is not on that path.
