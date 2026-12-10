# 2026-12-10 — Opposite facts: the newest kept, the older archived, the search index in step

> **Approved by the owner** (2026-12-10): fix it in `memory/vectorMemory.py`
> and `memory/memoryManager.ts` (both protected), tests first, a separate PR;
> keep the newest fact and move the older one into a superseded archive,
> never delete history, only for the same subject and the opposite property;
> no other memory architecture change and no new database.

## What happened on the owner's PC

At start the vector rebuild logged
`Near-duplicate rejected (score=0.970): 'User IS_A Vegetarian' ≈ 'User IS_NOT Vegetarian'`.
The store held 43 vectors for 40 facts.

## Root cause

| Store | Opposite facts |
|---|---|
| Fact list (`memory/jarvis_memory.json`, the source of truth) | A new opposite fact has replaced the old one since 2026-12-06 (`factPolarity.ts` `sameSubjectOpposite`), but by deleting it: its history was lost. A pair stored before that stayed contradictory. |
| Vector store (`memory/vectorMemory.py`) | The near-duplicate guard (≥ 0.97) and the dedup scan did not read "not": an embedding model scores a fact and its opposite at about 0.97, so the corrected fact was refused, or the scan kept only one of the pair. |
| Search index entries of replaced facts | Nothing removed a stale opposite that stayed in the index (a failed delete, or a pair from before 2026-12-06), so search could answer with a fact that is no longer true and it blocked the current one. |

## Change

**`memory/vectorMemory.py`**
- `_is_negative()`: the same rule as `factPolarity.ts` `negative()`.
  `tests/fixtures/fact-polarity.json` (19 examples) is checked against both.
- The near-duplicate guard and the dedup scan count only an entry said the
  same way round. Same-polarity duplicates are refused and scanned as before.
- `GET /entries` (read only, token required like every path but the probes):
  each stored text and its fact id.

**`memory/memoryManager.ts`**
- `superseded` in the same memory file (no new database): a replaced fact
  with `supersededAt`, `supersededBy` (the newer fact's id) and `reason`.
  Never deleted, never used as a current fact.
- A correction moves the old fact to the archive instead of deleting it.
- At start, an opposite pair already stored: the newest is kept, each older
  opposite archived (logged). As when a fact is saved, an outside fact
  (research, the web) never replaces one the owner said; same-polarity and
  unrelated facts are not touched; a fact is archived once.
- After the start-up vector rebuild, `removeStaleOppositeVectors()` removes
  from the index the entries that say the opposite of a current fact or are
  archived facts. Only the index changes. Document chunks (`doc:` ids) and
  every other entry are kept.

Not changed: `factPolarity.ts`, retrieval, the second brain, Redis, Neo4j,
the vector model and thresholds.

## Verification (Linux)

| Test | Before the change | After |
|---|---|---|
| `tests/python/test_vector_polarity.py` (new) | 1 passed, 9 failed | 12 passed, 0 failed |
| `tests/memoryOppositeFactsTest.ts` (new) | 7 passed, 9 failed | 16 passed, 0 failed |

**Deliberate breaks, each caught:** the guard ignoring polarity; the scan
ignoring polarity; a correction deleting instead of archiving; stored pairs
not resolved at start; an outside fact replacing the owner's; document
chunks not protected; archived facts left in the index. (The last-but-two was
caught only after the test's owner/web pair was replaced by one that is a
true opposite.)

**Existing tests:** Python vector tests (persistence 23, startup 23, access
33, logs 5, background load 17) unchanged and passing. Full suite
(`pnpm test -- --ci`): 315 passed, 0 failed, 2 blocked (no Python with
pygame here), 9 skipped; typecheck clean. CI runs the new Python test
(`.github/workflows/ci.yml`).

## Found, not changed (outside the approved files)

`factPolarity.ts` does not see "User DOES_NOT_LIKE football" and "User LIKES
football" as opposites: "likes" counts as a subject word, so the topics
differ. A correction worded that way still keeps both. A one-line fix
(add "likes", "liked" to its stance words) is proposed for its own PR.

## What is left

- Not checked on the PC. After the merge, the next start should log the
  vegetarian pair resolved (if both are still in the fact list) and the
  stale index entry removed.
