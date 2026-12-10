# 2026-12-10: "likes" and "does not like" were not read as opposites

> **Approved by the owner** (2026-12-10): "you may fix the likes/dislikes gap
> in `memory/factPolarity.ts` as a separate pull request". `memory/factPolarity.ts`
> is not a protected file. Built on the Problem 3 branch (#62), so a replaced
> fact is archived, never deleted; merge #62 first.

## Root cause

`sameSubjectOpposite()` treats two facts as the same subject when the words
they are about overlap by at least 0.8. Three kinds of word were counted as
part of the subject:

- "likes", "liked": "like" is a stop word, but its other forms were not.
  "User DOES_NOT_LIKE football" (user, football) and "User LIKES football"
  (user, likes, football) overlapped by 2 of 3, so both stayed current.
- "never": "never liked cricket" / "liked cricket".
- What is left of a contraction: "doesn't" left "doesn", so "doesn't like
  jazz" / "likes jazz" did not match either.

`negative()` already reads all of these for which way round a fact is; only
the subject check missed them. Found while testing Problem 3.

## Change

`memory/factPolarity.ts` only:

- "likes" and "liked" join the stance words (with "dislikes", "loves", …).
- `topicSet()` removes the negation words `negative()` reads ("never",
  "n't", …) before taking the subject words.

`terms()` is unchanged, so the second brain's note ids are unchanged.
`negative()` is unchanged, so the Python polarity check still matches it.

## Verification (Linux)

| `tests/factPolarityLikesTest.ts` (new) | Result |
|---|---|
| Before the change | 6 passed, 10 failed |
| After | 16 passed, 0 failed |

The test covers the pure check, a correction (old fact moved to the superseded
archive), a pair already stored (resolved at start), and the second brain in a
disposable vault (old note kept, marked superseded, note id unchanged). The negative controls
stay passing: different subjects, the same way round, and a longer subject.

Deliberate breaks, each caught: "likes"/"liked" not stance words (7 failures);
negation words kept as subject words (2); a looser 0.5 subject match (1);
polarity ignored (1).

Related tests unchanged and passing: factChangeTest 16, memoryOppositeFactsTest
16, memoryChangeTest 22, memoryIntelligenceTest 109, supersededRequestTest 13,
forgetReachesVaultTest 12, secondBrainIntegrationTest 50, secondBrainTest 108.
Typecheck clean. Full suite: 316 passed, 0 failed, 2 blocked (no pygame here),
9 skipped.

Note ids: `terms()` and `negative()` (the only inputs to a note id) give the
same result before and after on all 18,009 strings in the repo's tests and
fixtures.

Not checked on the PC: say "remember that I don't like football", then
"remember that I like football". When the second fact is stored as "User
LIKES football" (save_relation), `memory/jarvis_memory.json` should keep it
under `longTerm` and the older fact under `superseded`.
