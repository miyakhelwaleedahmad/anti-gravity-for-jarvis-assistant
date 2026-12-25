# 2026-12-25: A finished request always ends with something said

> **Protected file changed:** `core/orchestrator.ts`. **Approved by the owner** (2026-12-25, "approve start the 4,5,6").

## 02 Diagnosis

After a checked action the reply is streamed. When the stream and then a second try both failed, `streamSynthesis()`
printed the errors and JARVIS said nothing. An empty reply was silent too, streamed or not, and in small talk.

## 03 Plan and change

`core/orchestrator.ts`: no text, or only the model's thinking, counts as an error. When the second try fails as well,
JARVIS says what the steps show (`honestSummary()`), as it already did for replies that are not streamed. A request that
was stopped stays quiet.

## 05 Verification

| Check | Result |
|---|---|
| `tests/neverSilentTest.ts` (new) | before the change 11 of 18 checks failed; after, with 2 more, 20 of 20 pass |
| Broken on purpose, in four ways | the test fails each time |
| Type check | clean |
| Full suite on Linux, together with the other open changes of this day | 349 pass, no unexpected failure (5 need Windows, Redis or a key, 1 is blocked without Windows) |
| The owner's PC | **not run yet** |

## Known limits

- When the stream breaks after a sentence was said, the second reply can repeat it, as before.
