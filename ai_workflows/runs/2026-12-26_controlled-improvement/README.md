# 2026-12-26: Controlled improvement

> No protected file changed. Phase 8 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md` ("start phases 8 and 9", owner,
> 2026-12-26).

## 01 What was there already

JARVIS records its failures (`core/issueStore.ts`) and can write a repair apart from its running code, with checks, a
review and the owner's typed approval (`core/codeRepair.ts`). It never merges. Missing were: which problem is worth it,
a test set the repair cannot change, a comparison with the version before, and whether a repair helped.

## 03 Change

- `jarvis-mind` 0.7.0 (`interface/mind/src/improve.rs`) says which recorded problem is worth a repair: it happens often,
  more and more, or came back after it was solved. Refusals and services outside are not proposed. It judges a repair
  after a week of use: helped, helped a little, did not help. It gets ids, kinds, counts and times, no words.
- `core/improvements.ts` (new) keeps and shows the proposals. A commit that names the problem ("iss-…"), or the owner's
  word, starts the count again: 14 days before against the days since.
- `core/tools/improvementsTool.ts` (new tool `improvements`): "what should you improve?", "did the repair help?". It can
  write a proposal down in `data/mind/proposals/` for whoever repairs it. The window (0.9.7) shows the same under System health.
- `core/compareVersions.ts` (new): 15 fixed tests (`tests/fixed-set.json`) run on the version before and after, each in a
  temporary worktree. A patch that changes the set, its reference answers or the runner is not accepted. Used after each
  `propose_code_repair` and by hand: `npx tsx scripts/compareWithBefore.ts <commit before>`.

JARVIS changes nothing in itself: the owner approves and merges, as before.

## 05 Verification

| Check | Result |
|---|---|
| `tests/improvementsTest.ts` (new) and the related tests | pass on Linux |
| The whole test suite | 369 passed, 0 failed; 2 voice tests could not run here (they need a Python with pygame) |
| The real Windows program under Wine with JARVIS's real connector | found a repeated failure after 1 s; said, shown and written down |
| Rust tests, 7 new, and lint | pass on Linux |
| The owner's PC | **not run yet** |

## Known limits

- Whether a repair helped is known a week later at the earliest, unless it clearly did not.
- The comparison is made after the patch is on its branch, and told with it. A bad result does not delete the branch: the
  message says not to merge it. Making it one of the checks inside `core/codeRepair.ts` needs a change there (protected).
- On the owner's PC the 15 tests run twice, which takes some minutes.
