# 2026-12-26: "How are you?" is answered from the facts

> **Protected file changed:** `core/deterministicRoutes.ts`. **Approved by the owner** (2026-12-26, "Approve fix 4").
> Phase 1.4 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`. Builds on `2026-12-26_true-health`.

## 02 Diagnosis

The answer was the fixed sentence "Operational and ready, sir.", also when speech or the language model was failing.
"What can you do?" named every registered tool as if all of them worked.

## 03 Change

| When | "How are you?" |
|---|---|
| Something worked in the last 15 minutes, nothing fails | "Good, sir. My voice and language model are working." |
| Nothing was used yet | "Ready, sir. I have not checked everything yet." |
| It worked, but longer ago | "Ready, sir. Nothing has failed, but I have not used everything lately." |
| Something fails | "Not fully well, sir: my voice failed 3 times in a row. Say "check yourself" for details." |
| The backup model answers for the main one | "I can answer, sir, but my main language model is failing. The backup is helping. …" |

"How are you doing", "are you okay" and the like get the same answer; they went to the language model before. "What can
you do?" also names the tools that failed three times or more in a row. The answer comes at once: it reads the health
ledger, probes nothing and asks no model. The raw error is not spoken.

Files: `core/selfCheck.ts` (`howAreYou`), `core/replyText.ts`, `monitoring/healthLedger.ts`, `monitoring/healthManager.ts`;
`core/deterministicRoutes.ts` (protected).

## 05 Verification

| Check | Result |
|---|---|
| `tests/howAreYouTest.ts` (new) | before the change 21 of 30 checks fail; after, all pass. It tries all 81 combinations of working, failing and unknown parts: never "good" while one fails |
| 28 related tests: routes, replies, self-check, voice, health | pass on Linux |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- Whether the voice programs are connected is known after the first health round; before that it is not mentioned.
- `core/orchestrator.ts` and `jarvis.ts` keep their own short lists of small-talk phrases.
