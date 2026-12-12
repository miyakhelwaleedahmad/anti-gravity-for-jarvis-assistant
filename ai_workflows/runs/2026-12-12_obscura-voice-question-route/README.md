# 2026-12-12: "Obscura" misheard, and questions taken as "open"

> **Approved by the owner** (2026-12-12): both fixes, including the change to the protected
> `core/deterministicRoutes.ts`.

## What the owner saw (first spoken Obscura requests, owner's PC)

| Heard by Google speech | What JARVIS did |
|---|---|
| "search something in obscure of Browser" | a web search about Obscura |
| "obscure of Browser" | opened the everyday Chrome |
| "open of secure Browser" | opened the everyday Chrome |
| "why you are open Chrome" | opened Chrome again |

Speech never wrote "Obscura", so the Obscura tools (offered only when Obscura is named) were never offered. The
quick open route took "open … chrome" anywhere in a sentence as an order, so a question opened the app. "don't
open chrome" did the same (found while writing the test).

## Change

- `core/voiceInput.ts` (not protected): "obscure of", "obscure a", "of secure" and "obscurer" are read as
  "obscura", only just before "browser". "an obscure song" and a bare "obscure browser" are left alone.
- `core/deterministicRoutes.ts` (protected, owner-approved): the quick "open / launch / start" route is skipped
  when a question word (why, what, how, did, is …) or a "don't / never" comes before the trigger. Those sentences
  go to the planner instead. Orders ("open chrome", "Jarvis open YouTube", "can you open chrome", "ok open
  youtube", "open browser") still take the quick route.

## Verification

- `tests/obscuraVoiceQuestionRouteTest.ts` (new): 16 of 39 checks failed before the change (the owner's log
  reproduced), 39 of 39 pass after.
- Full suite on Linux: 326 passed, 0 failed. 5 environment failures (Windows, Redis, `.venv`), identical on
  unchanged main; 3 blocked, 3 skipped. `tsc --noEmit` clean.

## Not verified

- Not run on the owner's PC.
- Only the mishearings in the owner's log are covered; typing "obscura" always works.
- A question such as "why did you open chrome" now reaches the AI planner; its answer with the real model is
  not tested.

**Status:** IMPLEMENTED, LINUX-VERIFIED (no separate review)
