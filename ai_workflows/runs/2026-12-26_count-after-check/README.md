# 2026-12-26: A success counts after its check

> **Protected file changed:** `core/toolRegistryV2.ts`. **Approved by the owner** (2026-12-26, "Approve fix 2").
> Phase 1.2 of the self-aware layer plan.

## 02 Diagnosis

`executeWithFallbacks()` recorded a call that said "done" at once: a success in the tool's numbers, in the history and in
the health ledger ("`<tool>` ran"), which closes the tool's open issue. Only then did `verifyResult()` look for the
effect. When it was not there, a failure was added to the history and the issue was reopened. The tool's numbers never
learned of it: in the new test, five failed actions in a row counted as five successes.

The owner was always told the truth; JARVIS's own records were wrong.

## 03 Change

A call that says "done" is held until its check is over, then recorded once, with the result of the check. Failed tries
are recorded when they happen, as before. Unchanged: which tools run, approvals, tries, fallbacks, replies, and that a
check that cannot be made counts as before.

What follows: a tool whose effect is missing five times in a row is now marked as degraded, and the plan check sees its
real success rate.

## 05 Verification

| Check | Result |
|---|---|
| `tests/countAfterCheckTest.ts` (new) | before the change 9 of 17 checks fail; after, all pass |
| Related tests: registry, checks, issues, ledger, tries, fallbacks, repair | pass on Linux |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- Issues counted as "came back" before this change keep their number.
