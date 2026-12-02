# 2026-12-01 — The usage line named the asked model, not the one that answered

> Owner request 2026-12-01: "yes", in answer to "The fix is one line in the
> protected file bridge/modelRouter.ts, so I need your OK. May I change it?".
> Short-form record.

## Protected-file approval

`bridge/modelRouter.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-01, "yes" (quoted above).

## 01 Intake

Owner's PC, 2026-12-01, the fallback (OpenRouter, `qwen/qwen3.8-27b`)
answered while Gemini timed out:

```
[ModelRouter] gemini failed (...); answered by the fallback "openai".
[LLM usage] openai gemini-3.5-flash planning: 1656 in / 128 out tokens, 22612 ms
```

## 02 Diagnosis

`bridge/modelRouter.ts` `noteUsage()` prints `request.model`, the model the
caller asked for. The OpenAI-compatible fallback always sends its own model
(`JARVIS_FALLBACK_MODEL`) and reports it in `response.model`. The usage
record already keeps that as `servedModel`; only the console line was wrong.

## 02b Reproduction

`tests/usageLineServedModelTest.ts`, written before the change: 1 passed,
1 failed (the fallback line said "openai gemini-3.5-flash").

## 03–04 Patch and implementation

`noteUsage()`: when the response names a model other than the one asked for,
the line shows both, e.g. `openai gemini-3.5-flash → qwen/qwen3.8-27b`.
Otherwise the line is unchanged. The usage record is unchanged.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 1 passed, 1 failed |
| Pass-after | 2 passed, 0 failed |
| Related tests | claudeProviderTest 30/30 (also reads the line) |
| Typecheck | clean |

## 07 Closure

Status: implemented and Linux-verified. PC check: when the fallback answers,
the line shows `→ qwen/qwen3.8-27b`. 05b review: no separate review session.
- Full CI (Linux): 281 passed, 0 failed, 9 skipped.
