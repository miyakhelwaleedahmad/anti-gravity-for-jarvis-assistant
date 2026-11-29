# 2026-11-29 — A fallback tool is not run without the arguments it needs

> Owner request 2026-11-29: "fix the problems and then push it" (the open
> items of `2026-11-29_voice-weather-fixes/`). Short-form record, filled in
> stage by stage as the work went.
> Protected file: `core/toolRegistryV2.ts` (`_config/RUNTIME_PROTECTED_FILES.md`).
> The diagnosis and plan are written here before the change; the owner's
> approval to fix and push is the request above.

## 01 Intake

Owner's PC, 2026-11-29: "what's the weather in <a place Open-Meteo does not
know>" was answered "One of my tools failed, sir. web search requires a query
argument." The real reason (the place was not found) was not said.

## 02 Diagnosis

- `skills/weather/description.json` names `web_search` as the fallback of
  `get_weather`.
- `core/toolRegistryV2.ts` `executeWithFallbacks()` runs each fallback with the
  **primary's** arguments. `get_weather` takes `location`; `web_search` needs
  `query` (`tools/webSearchTool.ts`: `required: true`). So the fallback always
  fails, and its error replaces the primary's.
- The same holds for `deep_search` (`topic`) → `web_search` (`query`). The
  third fallback, `search_documents` (`query`) → `search_memory` (`query`),
  gets what it needs.

## 02b Reproduction

`tests/fallbackArgsTest.ts` (written before the change): on today's code an
unknown place gets the `web_search` error, and `web_search` is called.

## 03 Patch plan

In `executeWithFallbacks()`, a fallback whose required arguments are missing
from this call's arguments is left out of the chain (with a log line naming
the missing argument). The primary's own error is then returned. A fallback
that gets what it needs runs as before. Nothing else changes: the risk check
on fallbacks (SEC-09), the retries and the outcome-unknown rule stay as they are.

## 04 Implementation

`core/toolRegistryV2.ts` (+13 −2): the fallback chain also requires
`fallbackHasArgs()`, which runs the registry's own `validateArgs()` on the
fallback with this call's arguments; a fallback it rejects is logged
(`Fallback "web_search" for "get_weather" not used: Missing required argument: "query".`)
and left out. `tests/fallbackArgsTest.ts` added.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before (`tests/fallbackArgsTest.ts` on `6b82888` + PR #14) | 2 passed, 5 failed: web_search ran and its "Web results" replaced the place-not-found error; the stand-in fallback that needs `query` ran without it |
| Pass-after | 7 passed, 0 failed |
| Typecheck | clean |
| Full CI (Linux) | 268 passed, 0 failed, 9 skipped |

On the owner's PC (2026-11-29): `tests/fallbackArgsTest.ts` 7/7. By voice,
"what's the weather in Atlantis" was heard by Google STT as "Atlanta" (a real
city), so the unknown-place path was not reached by voice; the weather was
said correctly ("In Atlanta it is 7.8°C and overcast, feels like 4.1°C, sir.").

### Attempt 2: the skip was logged on every call

The PC log showed `Fallback "web_search" for "get_weather" not used` on a
call that succeeded: the chain is built before the primary runs, so the line
was printed every time. The reasons are now collected and printed only when
the primary fails (`reportSkipped()`). `tests/fallbackArgsTest.ts` section 4
(added first) failed on attempt 1 (8 passed, 1 failed) and passes now
(9 passed, 0 failed).

### Gemini stream token counts (open item of `2026-11-29_voice-weather-fixes/`)

Seen on the real service on the owner's PC: `gemini-3.5-flash-lite
conversation: 595 in / 32 out tokens, 1742 ms, streamed` and `436 in / 34 out
tokens, 1467 ms, streamed`. Gemini accepted `stream_options`. Closed.

## 07 Closure

Status: implemented; Linux-verified; the test verified on the owner's PC; the unknown-place reply not yet heard by voice.
- `deep_search` (`topic`) → `web_search` (`query`) is fixed by the same rule
  (its fallback is now skipped instead of failing); a `topic`→`query` mapping
  that would let web_search actually help is a possible later change, not made.
- 05b review: no separate review session.
