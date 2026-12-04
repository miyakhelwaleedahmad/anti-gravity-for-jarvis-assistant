# 2026-12-04 — Gemini misses the 10 s limit on every story

> Owner's PC, 2026-12-03 and 2026-12-04. Short-form record. Step 1 of 2:
> measure first; the fix follows from the numbers.

## 01 Intake (owner's logs)

```
[Timing] LLM call starting — model=gemini-3.5-flash totalTokensEst=2249
[LLM:gemini] Attempt 1 failed (timed out after 10000ms); not retried: the fallback provider answers instead.
[LLM usage] openai gemini-3.5-flash → qwen/qwen3.8-27b planning: 2743 in / 673 out tokens, 12768 ms
```

- "I can't sleep, tell me a story" missed Gemini's 10 s failover limit in 3
  of 3 live tests (2026-12-03 once, 2026-12-04 twice). Before the failover
  limit, one story took Gemini 8.6 s.
- The backup (OpenRouter Qwen) then answered in about 3 s, so each story took
  13–16 s.
- The same session's health check took Gemini 0.5 s (a one-word answer).

## 02 What is known, and what is not

Known, from the code:
- a story is planned with no tools, in one non-streamed call;
- the call has `max_tokens` 1024, temperature 0.7, and `reasoning_effort`
  `minimal` (set for Gemini in `config/llmconfig.ts`);
- the answer is about 650–750 characters (about 150–200 tokens of text).

Not known: whether Gemini is slow to start, slow to write, or spends tokens
thinking despite `minimal`. Each points to a different fix:

| If the numbers show | A fix would be |
|---|---|
| Gemini thinks before answering | a lower reasoning setting for stories |
| the fast model answers well inside 10 s | stories planned with the fast model |
| Gemini is just slow today, both models | a longer limit for stories, or the backup first |

All three touch protected files (`core/orchestrator.ts`,
`bridge/groqProvider.ts` or `bridge/modelRouter.ts`). None is chosen before
the measurement and the owner's approval.

## 03 Step 1: the measurement

- `scripts/llmStoryTiming.ts` sends the same kind of request to the
  configured provider, once to the brain model and once to the fast model.
  - The request has JARVIS's system prompt, the story instruction and the
    sentence, with the same `max_tokens`, temperature and `reasoning_effort`.
  - It is streamed, to see when the first words come. JARVIS's own call is
    not streamed; the total should be the same.
  - It has no memory context or history, so it is smaller than JARVIS's
    (about 800 tokens against about 2,250).
- For each model it prints when the first words came, the total time, the
  length, and the token counts, including thinking tokens when the provider
  reports them.
- Read-only: nothing is saved, and JARVIS need not run. The key comes from
  `.env` and is never printed.
- No protected file is changed.

## 04 Verification

- `tests/llmStoryTimingTest.ts`: 14 checks against a stand-in server.
  - Without the script, 13 fail. With it, all 14 pass.
  - They check the request, the timings and token counts, a timeout and an
    HTTP error (the next model still runs), and no key (nothing sent, the key
    never printed).
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`): 286 passed,
  0 failed, 9 skipped (Windows, Redis or a live API). The new test is counted.
- Not yet run on the owner's PC against Gemini.

## 05 Result on the owner's PC (2026-12-04, about 12:20 local time)

- `scripts/llmStoryTiming.ts 2`, run twice (before and after JARVIS):
  - `gemini-3.5-flash`: done after 1.9–3.3 s;
  - `gemini-3.5-flash-lite`: done after 2.2–6.0 s;
  - no thinking tokens were reported, and every run finished with `stop`.
- JARVIS itself, at the same time, with its full request:
  `[LLM usage] gemini gemini-3.5-flash planning: 2120 in / 171 out tokens, 3987 ms`.
  The story was spoken 4.4 s after the request.
- The three timeouts were in the morning (about 09:30 and 10:40 local time).
  At midday JARVIS's own request was as quick as the script's.

**Conclusion:** JARVIS's request is not the cause. Gemini was slow at those
times, and the failover worked as designed: the backup answered after 10 s.
No code change is made. A shorter failover limit would save a few seconds
on a slow morning, but Gemini's normal time reached 6 s here and 8.6 s once,
so it would also cut off good answers. Kept at 10 s.
