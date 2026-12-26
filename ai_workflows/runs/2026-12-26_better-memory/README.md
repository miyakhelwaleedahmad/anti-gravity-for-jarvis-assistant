# 2026-12-26: Better memory

> Phase 7 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`. The authority for facts is JARVIS's own store; Obsidian is a
> readable copy (owner, 2026-12-26). Protected files changed: `memory/memoryManager.ts`
> and `memory/secondBrain.ts`; the owner saw the exact lines and approved them on 2026-12-26.

## 01 Diagnosis

- A new value did not replace the old one: after "lives in Karachi", "lives in Lahore" stayed true too. Only an exact
  opposite replaced a fact.
- Facts were ordered by importance and use, so one used often came before the one that was asked for.
- Without the search service, any shared word was a match; nothing said "I don't know".
- What was true before was kept, but could not be asked for. "Forget" did not reach it.
- "What did I ask you yesterday?" could not be answered after a restart.

## 03 Change

- `memory/factRules.ts` (new, no model): what takes the place of what, how well a fact fits a question, and the order.
- `memory/memoryManager.ts`: uses those rules when a fact is saved, at start and in a search; `pastFacts` reads what was
  true before; forgetting removes it there too. The old fact goes to the archive with the reason.
- `memory/secondBrain.ts`: the copy in Obsidian follows: the old note is marked superseded.
- `core/tools/memoryTool.ts`, `core/replyText.ts`: earlier facts are shown and said with their days; when nothing fits,
  the tool says that JARVIS does not know and must not guess.
- `core/tools/historyTool.ts`: past tasks by day and subject, from the log that already exists.
- `core/planningToolSelection.ts`: questions about the owner may look into memory.

Found after the merge, before the owner's test, and fixed in the next PR:

- "Forget …" never offered the tool `forget_memory`, so it could not be done. It is offered now, and it finds a fact by
  what it means ("my favourite colour" → "User FAVOURITE_COLOUR blue"); when several fit, nothing is removed and it asks.
- A fact written another way ("User FAVORITE_COLOR blue", "User HOME_CITY Lahore") did not replace the older one.
- "Born in Lahore" and "born on 4 May" replaced each other, and so did a city and a street address. They are two things.

## 05 Verification

| Check | Result |
|---|---|
| `tests/factRulesTest.ts` (40 questions), `tests/betterMemoryTest.ts`, `tests/pastTasksTest.ts` (all new) | pass on Linux |
| The whole test suite | 368 passed, 0 failed; 2 voice tests could not run here (they need a Python with pygame) |
| The owner's PC | **not run yet** |

## Known limits

- The rules know English words. In another language the search by meaning still works, the new-value rule does not.
- Only things one has one of at a time are replaced: home, name, birthday, age, place of study, a favourite.
- Past tasks can be asked for by day or subject, not by "last Monday" in words; the model turns that into a date.
