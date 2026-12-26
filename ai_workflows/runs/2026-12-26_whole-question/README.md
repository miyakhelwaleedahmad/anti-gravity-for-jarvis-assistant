# 2026-12-26: The whole question, and a fresh start for each request

> **Protected files changed:** `security/approvalRequest.ts`, `security/riskEngine.ts`, `core/orchestrator.ts`.
> **Approved by the owner** (2026-12-26: "do the work from my side", after the plan naming these three files).
> Phase 1.8 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

1. The approval question cut its target at 160 characters without a word. The end of a long command could be approved
   unseen. A goal's text and a project script's text were cut at 120 before that.
2. Because of the cut, the check "is this question the one already approved?" compared only the first characters: a
   command with another ending counted as approved. The new test shows it.
3. A request may be planned again twice. The count was kept under the request's words and cleared only when a plan with
   exactly those words succeeded, but a new plan has a note added to them. After two new plans, the same request was
   refused the next time without running anything.

## 03 Change

- The question shows the whole target up to 1000 characters. A longer one shows its first 800 and last 200 and
  says "[N more characters not shown]" between them. Keys are hidden before anything is cut, as before.
- Said aloud, a long target is still cut to 60 characters, and JARVIS adds: "That is only its start; the whole of it is in
  the console."
- A nested question for a very long target must match its start and its end (`security/approvalScope.ts`).
- Each planned request starts with its own two new plans. The limit inside one request is the same.
- The window's short line stays short and points to "See the request", where all of it is (`interface/src/live.rs`). This
  part reaches the PC with the next build of the program.

What needs approval, at which risk level, and who may answer did not change.

## 05 Verification

| Check | Result |
|---|---|
| `tests/wholeQuestionTest.ts` (new) | 12 of 22 checks fail on the code before; after, all pass |
| Related tests | 123 pass on Linux, 2 skipped (they need a live AI key) |
| `interface/tests/live.rs` | 7 pass, 1 new |
| Type check, `cargo fmt` | clean |
| The owner's PC | **not run yet** |

## Known limits

- For a target over 1000 characters, a difference only in the hidden middle is not noticed by the nested check.
- A call without a named target shows its arguments, which are not read aloud, as before.
- An approval still has no end time after the yes.
