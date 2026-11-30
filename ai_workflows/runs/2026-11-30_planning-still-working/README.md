# 2026-11-30 — JARVIS was silent for 42 s while Gemini was slow

> Owner request 2026-11-30: "it is fixed if fixed then moce to next problem",
> in answer to "May I change core/orchestrator.ts again for the 'Still
> working on it, sir' message after about 8 seconds of waiting?".
> Short-form record.

## Protected-file approval

`core/orchestrator.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-11-30, the answer quoted above ("move to next problem",
the next problem being this one, proposed with that file named).

## 01 Intake

Owner's PC, 2026-11-30 14:46:03–14:46:45:

```
[Timing] LLM call starting — model=gemini-3.5-flash totalTokensEst=1810
[LLM:gemini] Attempt 1 failed (timed out after 20000ms). Retrying…
[LLM:gemini] Attempt 2 failed (timed out after 20000ms). Retrying…
[WakeWord] ... Google STT: "Jarvis tell me what's the weather in Washington DC"
[JARVIS] Wake word accepted as barge-in/interrupt during state=PLANNING
```

For 42 s JARVIS said nothing; the owner asked again.

## 02 Diagnosis

`core/orchestrator.ts` `planPhase()` awaits `modelRouter.chat(...)` with no
message while it waits; the client retries a time-out up to three times.
`announce()` already speaks a progress message without moving the state
machine (BUG-02), and speech that starts during PLANNING does not move it
either (`speechStartMovesState`).

## 02b Reproduction

`tests/planningStillWorkingTest.ts`, written before the change: 3 passed,
3 failed (nothing said during slow planning).

## 03 Patch plan

Around the planning call: a timer of `JARVIS_PLANNING_STILL_WORKING_MS`
(default 8000; 0 = off). When it fires and the request is not interrupted
or replaced, `announce('Still working on it, sir.')` once. The timer is
cleared when the call returns or fails. Nothing else changes.

## 04 Implementation

- `core/orchestrator.ts`: the timer above (protected file; approval at the top).
- `.env.example`: the new setting, under the planning watchdog.
- `tests/planningStillWorkingTest.ts` added; listed in
  `tests/boundary-doubles.json` (it uses `installFakeTts`).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 3 passed, 3 failed |
| Pass-after | 6 passed, 0 failed |
| Related tests | weatherLlmDownTest 7/7, supersededRequestTest 13/13, registryRepairHonestyTest 34/34, boundaryDoublesTest 56/56 |
| Typecheck | clean |
| Full CI (Linux) | 278 passed, 0 failed, 9 skipped (with the weather fallback change) |

## 07 Closure

Status: implemented and Linux-verified. PC check: when Gemini is slow,
JARVIS says "Still working on it, sir." about 8 s after the question.
05b review: no separate review session.
