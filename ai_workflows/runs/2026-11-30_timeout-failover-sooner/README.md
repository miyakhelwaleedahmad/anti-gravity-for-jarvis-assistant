# 2026-11-30 — The backup answered only after 61 s (three Gemini time-outs)

> Owner request 2026-11-30: "yah fix 2", in answer to "fix 2 (switch to the
> backup sooner) … in protected files, so I need your OK. May I start with
> fix 2?". Short-form record.

## Protected-file approval

`bridge/groqProvider.ts` and `bridge/modelRouter.ts` are listed in
`_config/RUNTIME_PROTECTED_FILES.md`. Owner approval: 2026-11-30, "yah fix 2"
(quoted above). `bridge/llmTypes.ts` is not listed.

## 01 Intake

Owner's PC, 2026-11-30 20:02–20:03 local, backup provider set up the same
day (`JARVIS_FALLBACK_*`, Gemini's `gemini-3.5-flash-lite`):

```
[Timing] LLM call starting — model=gemini-3.5-flash totalTokensEst=1897
[LLM:gemini] Attempt 1 failed (timed out after 20000ms). Retrying…
[LLM:gemini] Attempt 2 failed (timed out after 20000ms). Retrying…
[LLM:gemini] Attempt 3 failed (timed out after 20000ms).
[ModelRouter] gemini failed (... Last error: LLM_TIMEOUT); answered by the fallback "openai".
[Timing] LLM returned in 61358ms
```

The fallback answered at once; the owner waited 61 s for it.

## 02 Diagnosis

- `bridge/groqProvider.ts` `_chatInternal()` tries a request up to
  `LLM_MAX_ATTEMPTS` (3) times; a time-out (`LLM_TIMEOUT`) is retried like
  any network error.
- `bridge/modelRouter.ts` `chain()` moves to the next provider only when the
  provider's call has failed, i.e. after all three attempts.
- With a fallback set up, the two extra waits only delay its answer.

## 02b Reproduction

`tests/timeoutFailoverTest.ts`, written before the change: 4 passed, 2
failed (with a fallback the primary was asked 3 times; 614 ms for a 200 ms
limit).

## 03 Patch plan

- `ILLMRequest.failoverAvailable` (bridge/llmTypes.ts): set by the router
  when another provider follows in its failover order. Never sent.
- `chain()`: every provider except the last gets the flag.
- `_chatInternal()`: with the flag, a time-out is not retried; the call
  fails at once and the router asks the next provider.
- Unchanged: no fallback, a strict route or a named provider (one provider
  in the order: no flag, three tries); server errors (503) and rate limits
  keep their own handling (short retries; the fast model after a 429).

## 04 Implementation

As planned; `isTimeoutError()` added beside `describeFetchError()` in
`bridge/groqProvider.ts`. Log line: `Attempt 1 failed (timed out after
20000ms); not retried: the fallback provider answers instead.`
`tests/timeoutFailoverTest.ts` added (found by `tests/runAll.ts`).

Trade-off: if the fallback also fails, the request now fails after one
primary time-out instead of three.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 4 passed, 2 failed |
| Pass-after | 6 passed, 0 failed |
| Related tests | llmCancellationTest 10/10, llmClientBehaviourTest 41/41, llmStatusOrderTest 4/4, modelRouteRound3Test 43/43, providerFailoverTest 13/13, providerHealthTest 55/55 |
| Typecheck | clean |
| Full CI (Linux) | 279 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified. PC check: when Gemini times out,
the log shows `not retried: the fallback provider answers instead` and the
answer comes about one time limit (20 s) after the question.
05b review: no separate review session.

## 06 Review finding (PR #18, Graphify bot, 2026-12-01)

"A concurrent request can make fallback wait through Groq retries"
(`groqProvider.ts` in-flight dedup). Verified: `chat()` shares identical
in-flight requests by `hashRequest()`, which ignored `failoverAvailable`, so
a request with a fallback could join one without (three tries) and wait
through its retries, and the reverse could give up after one time-out.

- Reproduction: `tests/timeoutFailoverTest.ts` check 5, added before the
  change: 6 passed, 2 failed (583 ms with the fallback; 3 requests in total).
- Fix: `chat()` keys the in-flight map by `cacheKey` plus `:failover` for a
  request with a fallback; the reply cache stays keyed by content.
- After: 8 passed, 0 failed (202 ms; 4 requests: 3 + 1). llmCancellationTest
  10/10, llmClientBehaviourTest 41/41, providerFailoverTest 13/13,
  providerHealthTest 55/55, modelRouteRound3Test 43/43. Typecheck clean.

## 06b Owner's PC run of the merged test (2026-12-01)

`pnpm exec tsx tests/timeoutFailoverTest.ts` on the owner's PC: 5 passed,
1 failed, twice: "2. no fallback: three tries (1 request(s); timeout of
200ms exceeded)". Cause, in the test: a new `ModelRouter` also registers the
real fallback client, and the owner's `.env` sets `JARVIS_FALLBACK_*` (since
2026-11-30), so check 2 had a fallback. JARVIS behaved correctly (it used
the configured fallback). Reproduced here with `JARVIS_FALLBACK_*` set: the
old test 7 passed, 1 failed. Fix: check 2 registers a stand-in "openai"
that is not configured. After: 8 passed, 0 failed with and without
`JARVIS_FALLBACK_*` set.
