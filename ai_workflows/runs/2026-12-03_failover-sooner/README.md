# 2026-12-03 — The backup answered only after Gemini's full 20 s limit

> Owner's PC, 2026-12-03 19:21:07–19:21:37. Short-form record.

## Protected-file approval

`bridge/groqProvider.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-03, "fix both", in answer to "2. The answer took 29
seconds … This changes the protected files `bridge/groqProvider.ts` and/or
`bridge/modelRouter.ts` … Your reply also gives the OK for the protected
files that fix needs." `bridge/modelRouter.ts` is not changed.

## 01 Intake (owner's log)

```
[Timing] LLM call starting — model=gemini-3.5-flash
[LLM:gemini] Attempt 1 failed (timed out after 20000ms); not retried: the fallback provider answers instead.
[LLM usage] openai gemini-3.5-flash → qwen/qwen3.8-27b planning: … 29284 ms
```

"I can't sleep, tell me a story" was answered after 29 s: 20 s waiting for
Gemini, then about 9 s for the backup (OpenRouter Qwen).

## 02 Diagnosis

- One attempt's limit is `JARVIS_LLM_TIMEOUT_MS`. The default is 10 s; the
  owner's `.env` sets 20 s, so a slow Gemini gets time when there is no
  backup.
- Since PR #18, a timed-out attempt is not retried when a backup follows. But
  that attempt still gets the full limit.

## 03 Plan

- A new setting, `JARVIS_LLM_FAILOVER_TIMEOUT_MS` (default 10 s, never longer
  than `JARVIS_LLM_TIMEOUT_MS`, 0 = off), is the limit of an attempt that has
  a backup after it (`failoverAvailable`).
- Without a backup, `JARVIS_LLM_TIMEOUT_MS` applies as before (20 s on the
  owner's PC).
- The log names the limit that applied.
- Files: `config/llmTiming.ts`, `bridge/groqProvider.ts`, `.env.example`.
- Test: `tests/failoverTimeoutTest.ts`.

## 04 Implementation

- `config/llmTiming.ts`: `llmFailoverTimeoutMs()`.
- `bridge/groqProvider.ts`: `post()` and `createRequestSignal()` take a time
  limit. `_chatInternal` uses the failover limit when `failoverAvailable` is
  set. The timeout error carries its limit (`LLM_TIMEOUT after 200ms`), so the
  log names the limit that applied. Every check of the message still matches
  (`includes` or a pattern).
- `.env.example`: `JARVIS_LLM_FAILOVER_TIMEOUT_MS`.

## 05 Verification

- `tests/failoverTimeoutTest.ts`: 10 checks. With the old code, 7 fail: with
  a backup, the answer came after 1011 ms, the normal limit, not the 200 ms
  failover limit. With the fix, all 10 pass.
- `timeoutFailoverTest` 8/8, `providerFailoverTest` 13/13,
  `overallStatusDegradedTest` 5/5, `weatherLlmDownTest` 7/7,
  `planningStillWorkingTest` 6/6. The typecheck is clean.
- Full CI (Linux): 285 passed, 0 failed, 9 skipped (they need Windows, Redis or a live API).
