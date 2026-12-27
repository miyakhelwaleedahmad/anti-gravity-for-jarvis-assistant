# "Remember that …" is kept without a question

## 01 Issue

The owner's PC, 2026-12-27: "remember that my favourite colour is blue" ended in "Do you approve this action?". The owner
wants questions only for dangerous things. `JARVIS_LEVEL2_POLICY=trust` did not cover this: `save_relation` asks by itself
(owner decision 2026-11-17, "Ask me to confirm").

## 02 Change (approved by the owner, 2026-12-27)

- `security/ownerTrust.ts` (protected): `ownerSaidFact` compares the fact with the sentence. They must have the same words in
  the same order. Only small words may differ ("I live in Lahore" is kept as `User LIVES_IN Lahore`).
- `core/tools/memoryTool.ts`: under `trust`, such a fact from the owner's own request is kept without a question.

It still asks when a word is added, left out or changed ("not", "if", another name or number), when the sentence does not
start with "remember", and when an agent, a goal or a repair chose the fact. A password or key is refused, and forgetting a fact
is unchanged. Without `trust` nothing changes.

## 05 Verification

| Check | Result |
|---|---|
| `tests/rememberWithoutAskingTest.ts` (new) | 38 checks pass; 13 failed before the change |
| The owner's three sentences through the real core, no model answering | blue, then green: both kept, no question; then "your favourite colour is green" |
| Whole suite, Linux | 375 passed, 0 failed; 3 blocked, 5 environment, 3 skipped (need Windows, Redis, keys or PowerShell 7) |
| The owner's PC | **not run yet** |

## Known limits

- A fact the model words differently ("User PREFERS blue") still asks.
- By voice, a word that was heard wrongly is kept as it was heard. The reply says what was kept, and "forget that" removes it.
