# 2026-12-06 — The long-term fact list keeps a changed fact too

> **Owner's PC test of `2026-12-05_memory-keeps-a-change/` (2026-12-06).**
> "Remember that I am not vegetarian" did not reach the second brain's
> `remember()`. The model saved it with `save_relation` as "User IS_NOT
> Vegeta", where speech recognition had heard "Vegeta".
>
> **Owner's choice:** "1. Fact list loses changes". `memory/memoryManager.ts`
> is protected, and the owner approved changing it by choosing this.

## 01 The problem

- `save_relation` stores its fact in the long-term fact list
  (`memoryManager.rememberFact`, `memory/jarvis_memory.json`). It also stores
  it in the second brain, but only when a vault is set and the fact is not
  "too short". "User IS vegetarian" is too short, so it is skipped there.
- `rememberFact()` adds every fact. A background check then drops the new
  fact as a duplicate when the search index finds an old one more than 95 %
  similar. "User IS vegetarian" and "User IS_NOT vegetarian" are that
  similar, so the new fact was removed and the old one kept: the change was
  lost.
- The second brain's polarity check (2026-12-05) used `\bnot\b`. In
  "IS_NOT" the underscore is a word character, so "not" was not seen.

## 02 The fix

- **`memory/factPolarity.ts` (new).** `terms()` and its stop words moved
  here from `memory/secondBrain.ts`, unchanged, along with:
  - `negative()`, which now treats underscores as spaces, so it reads
    `IS_NOT` and `DOES_NOT_LIKE`;
  - `topicSet()`, `jaccard()`, and `sameSubjectOpposite()`.

  Both memory stores use this module. `secondBrain.ts` imports from it and
  re-exports `terms`.
- **`memory/memoryManager.ts` (protected).**
  - `rememberFact()`: an earlier fact on the same subject said the other way
    round is removed from the fact list and the search index, with a log
    line, and the new fact is added. A fact from outside (research, web,
    documents: `factOrigin` "external") never replaces one the owner said
    (origin "user").
  - The background duplicate merge only merges facts said the same way
    round.
- In the fact list the older fact is removed, because the list has no
  "superseded" state. The second brain keeps the history, with the old note
  superseded, when the fact is long enough to be filed there.

## 03 Verification (Linux)

- **`tests/factChangeTest.ts` (new, 16 checks).** The search index is a
  stand-in that reports the old fact as 97 % similar, as the real one does
  for near-identical wording. Against the old fact list, with the new
  module's functions stubbed, 9 of its first 15 checks failed: the new fact
  was dropped and the old one kept. After the fix, all 16 pass. It covers:
  - the polarity words, `IS_NOT` and `DOES_NOT_LIKE`;
  - IS_NOT → IS, and back again, keeping exactly one copy;
  - "don't like" → "like";
  - a near-duplicate said the same way round, still merged;
  - research never replacing the owner;
  - unrelated facts kept;
  - the owner's case, "IS_NOT Vegeta" then "IS vegetarian": the new fact
    kept.
- **`tests/memoryChangeTest.ts`.** One check added: save_relation's IS_NOT →
  IS in the second brain. 22 checks.
- **Deliberate bugs:**
  - Without the underscore reading, 1 + 8 checks fail.
  - Without the same-polarity rule in the merge, the Vegeta check fails.
  - Without the owner-origin rule, the research check fails.
- **Existing tests pass unchanged:**
  - `memoryForgetTest` 16, `memoryCacheTest` 4, `memoryPerformanceTest`,
    `memoryTrustTest` 6, `unverifiedMemoryTest` 17, `failedTaskMemoryTest`
    5, `noThinkMemoryTest` 7
  - `saveRelationRepliesTest` 3, `saveRelationConfirmTest` 19,
    `saveRelationProvenanceTest` 11, `saveRelationAskOnceTest` 3
  - `secondBrainTest` 108, `secondBrainIntegrationTest` 50,
    `memoryIntelligenceTest` 109
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 300 passed, 0 failed, 9 skipped
  (the usual 9).

## 04 What is left

- **Seen in the same PC log, each needing its own approval:**
  - "approved Jarvis" during an approval was taken as a new wake word, and
    so as an interruption, and the approval was cancelled.
  - "remember that I am" was sent before the sentence ended.
  - Speech recognition heard "Vegeta" for "vegetarian".
  - The Gemini brain model timed out at 10 s three times, and the fallback
    answered.
- **Not yet tested on the owner's PC.** Say "Remember that I am not
  vegetarian", approve with "approve" (without "Jarvis"), then say the
  opposite and approve. The log should show `[Memory] "User IS vegetarian"
  replaces the earlier "User IS_NOT vegetarian"`.
