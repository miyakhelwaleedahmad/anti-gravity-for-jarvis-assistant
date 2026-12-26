# 2026-12-26: What the owner confirmed stays

> **Protected file changed:** `memory/memoryManager.ts`. **Approved by the owner** (2026-12-26, "Approve both").
> Phase 1.7 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

1. A fact the owner confirmed is saved with importance 6. It lost 0.1 a day while it was not used and was deleted below
   1.0: gone after about 50 days, without a word and without a copy. With 500 facts, the least important went too.
2. It was stored as "inferred by JARVIS". So the rule "research never replaces what the owner said" did not protect it.

## 03 Change

- `save_relation` marks a fact as `confirmed` when the owner was asked about exactly this fact and said yes. It then reads
  "from you".
- A confirmed fact does not fade and is not trimmed. The same goes for every "relation" fact saved before: only
  `save_relation` makes those.
- Only the owner replaces it with the opposite, or has it forgotten. The replaced one goes to the archive, as before.
- When research had found the same fact earlier, that entry becomes the owner's.

Research, lessons and other facts fade as before. Nothing stored is changed or deleted; `confirmed` is a new optional field.

Files: `core/tools/memoryTool.ts`; `memory/memoryManager.ts` (protected).

## 05 Verification

| Check | Result |
|---|---|
| `tests/ownerFactsStayTest.ts` (new) | fails on the code before; after, all pass. Among them: 14 months without use, and a full memory |
| 28 related tests: memory, saving, forgetting, opposites, second brain | pass on Linux |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- Facts that already faded away cannot be brought back by this change. Those saved in the last weeks are still there.
- Relation facts saved before keep the label "inferred by JARVIS".
- "I live in Karachi" does not yet replace "I live in Lahore": only opposites are found. Phase 7.
