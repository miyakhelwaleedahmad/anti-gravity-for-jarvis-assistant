# 2026-11-30 — A weather question got no answer while Gemini was down

> Owner request 2026-11-30: "okay solve new problem that are next", then
> "choose both" (push the OFFLINE fix; change the protected file
> `core/orchestrator.ts` for this fix). Short-form record.

## Protected-file approval

`core/orchestrator.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval for this change: 2026-11-30, "choose both", in answer to
"May I change the protected file core/orchestrator.ts to add the weather
backup answer?".

## 01 Intake

Owner's PC, 2026-11-30 14:46–14:47, Gemini answering `503 high demand`:

```
[Orchestrator] Processing input [voice]: "tell me whats the weather in washington dc"
[LLM:gemini] Gemini server error 503: This model is currently experiencing high demand. ...
[Orchestrator] ⚠️ Attempting rule-based fallback recovery...
[TTS] Speaking: I'm experiencing difficulty reaching my primary reasoning systems, sir. Operatin…
```

The weather tool (`get_weather`) needs no LLM, and its reply is spoken
without one (`SIMPLE_REPLY_TOOLS`, `describeWeatherResult`).

## 02 Diagnosis

`core/orchestrator.ts`, planning `catch`: after an LLM error the rule-based
fallback builds a graph only for "search/lookup/find" (web_search) and
"system/status" (get_system_info). Anything else gets the outage sentence.

## 02b Reproduction

`tests/weatherLlmDownTest.ts`, written before the change: 4 passed, 3 failed
(no weather call for "washington dc" or "London"; the outage was spoken).

## 03 Patch plan

In the fallback, before the search branch: a request with "weather in/for/at
<place>" (optionally "weather like in") runs `get_weather` for that place,
when the tool is registered. Trailing punctuation and "today", "tomorrow",
"now", "right now", "currently", "please", "sir" are not part of the place.
No place: unchanged. Other requests: unchanged.

## 04 Implementation

`core/orchestrator.ts`: the weather branch above (protected file; approval
recorded at the top). `tests/weatherLlmDownTest.ts` added (found by
`tests/runAll.ts`).

Note: the session's container restarted before this was committed; the
change, test and record were recreated from the session and the test re-run
(before the change 4 passed, 3 failed; after 7 passed).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 4 passed, 3 failed |
| Pass-after | 7 passed, 0 failed |
| Related tests | supersededRequestTest 13/13, registryRepairHonestyTest 34/34 |
| First full CI | 276 passed, 1 failed: boundaryDoublesTest (the new test uses `installFakeTts` and was not in `tests/boundary-doubles.json`); entry added with its reason, boundaryDoublesTest 55/55 |
| Typecheck | clean |
| Full CI (Linux) | 277 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified. PC check: while Gemini is down,
"Jarvis, what's the weather in <place>" is answered by the weather tool.
05b review: no separate review session.
