# 2026-12-04 — Jev 1.13 decision client (Phase 2, step 1)

> Owner's request: integrate TypeSafe's Jev 1.13 (`typesafe/jev-1.13`) through
> OpenRouter's Decisions API. Audit given first; step 1 approved by the owner
> ("i approved the step one"). Short-form record. No protected file changed.

## 01 Intake

- Jev is reached through `POST https://openrouter.ai/api/alpha/decisions`, not
  the chat completions endpoint. It answers typed questions about a `state`.
- Step 1 is the client, its tests and a live check script only. Nothing in
  JARVIS calls Jev yet, and Jev is off by default.
- Step 2 (using Jev inside JARVIS) needs its own plan and approval, after the
  owner has run the probe on the PC and seen real latency and cost.

## 02 What the audit confirmed (from OpenRouter's own data, fetched on the owner's PC)

- Model `typesafe/jev-1.13` (endpoint version `jev-1.13-20260917`), modality
  `text+image->decisions`, context 262144.
- Price: $0.042 per million input tokens; output tokens are free.
- Endpoints tagged `typesafe` and `typesafe/zdr`.
- Request: `model`, `state` and `questions` are required; `provider`,
  `assets`, `session_id`, `trace` and `user` are optional.
- Answer types: `noul` (0–1), `choice`, `score` (0..N-1), `box`, and
  `refusal`. The API is marked "Alpha: the shape may change."
- Errors: 400, 401, 402, 403, 404, 413, 429, 500, 502, 503, 524, 529.

## 03 Plan and implementation

New files only:

- `config/jevConfig.ts`: the settings, read on each call.
  - `JARVIS_JEV_ENABLED` (default off), `JARVIS_JEV_API_KEY`,
    `JARVIS_JEV_MODEL` (default `typesafe/jev-1.13`), `JARVIS_JEV_BASE_URL`,
    `JARVIS_JEV_TIMEOUT_MS` (4000), `JARVIS_JEV_ZDR` (default on),
    `JARVIS_JEV_MAX_CALLS_PER_HOUR` (120).
- `core/decisions/jevClient.ts`: `JevClient.decide({ state, questions })`.
  - Never throws. Every failure is `{ ok: false, reason, detail }`, so a
    caller can fall back.
  - Checks the request before sending: question keys 1–64 of `A-Za-z0-9_-`,
    criteria that fit the type, nesting at most 64 levels. Only `noul`,
    `choice` and `score` are asked; `box` is refused in step 1.
  - Redacts every string in the state (`security/redactor.ts`). Sends no
    `user`, `trace` or `session_id`. Asks for ZDR endpoints by default.
  - Checks each answer against its question. A value out of range, a choice
    that was not offered, a missing answer or a wrong type is
    `invalid_answer`, never guessed. A refusal is kept as a refusal.
  - Errors:

    | Status | reason | Pauses Jev for the run |
    |---|---|---|
    | 400 | `invalid_request` | no |
    | 401, 403 | `auth` | yes |
    | 402 | `payment` | yes |
    | 404 | `not_found` | yes |
    | 413 | `too_large` | no |
    | 429 | `rate_limit` | no (counts towards the breaker) |
    | 503, 529 | `busy` | no |
    | 500, 502, 524 | `server` | no |

    Also `timeout`, `aborted` (the caller cancelled), `network`, `limit`
    (hourly cap) and `breaker_open`. Nothing is retried.
  - Breaker: the existing `bridge/providerGuard.ts`, name `jev`, used as is.
    **Correction to the audit:** that breaker counts only 429s. A 503 or 529
    does not open it; the call just fails and the caller falls back.
  - Usage is recorded with the existing `recordUsage`
    (`bridge/modelCategories.ts`), provider `openrouter-decisions`.
  - Logs show question count, latency, provider, tokens and cost. Never the
    key or the state. An error message that echoes the key has it removed.
- `scripts/jevProbe.ts`: a live check. Asks N (default 5) made-up decisions
  and prints latency, provider, model, answers, tokens and cost, then
  min/median/max latency and the total cost. Never prints the key.
- `.env.example`: the new settings, commented out.

Not changed: every existing model integration (Gemini, Groq, Claude, the
OpenAI-compatible backup), the model router, and all protected files.

## 04 Verification (Linux)

- `tests/jevClientTest.ts`: 52 checks against a stand-in server.
  - Without the client: 4 passed, 48 failed (module missing).
  - With the client: 52 passed, 0 failed.
- `scripts/jevProbe.ts` with no key: stops with "JARVIS_JEV_API_KEY is empty",
  nothing sent.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 292 passed, 0 failed, 9 skipped
  (the same 9 as before: they need Windows, Redis, a live key or pwsh).

## 05 Windows CI on PR #33

- The `windows` job failed twice (first run and its one re-run) on the voice
  step `test_tts_windows_voice.py`: Windows' built-in voice took over 20 s
  on GitHub's machine, past `JARVIS_TTS_FALLBACK_TIMEOUT` (20 s). On the
  re-run the WAV was complete (284664 bytes).
- The same commit passed that step in 8 s in the PR's other CI run, and `main`
  passed it in 6 s. This PR changes no voice file.
- Fix, approved by the owner (`.github/` is protected): that one CI step gets
  `JARVIS_TTS_FALLBACK_TIMEOUT: '60'`. The step still checks that the voice
  reports success and writes a WAV with audio. JARVIS keeps its 20 s default.

## 05b python-checks CI on PR #33 (2026-12-05)

- `test_vector_service_startup.py` failed one check, "importing emits no
  Pydantic deprecation warnings": `The opentelemetry._logs module is
  deprecated since version 1.46.0`.
- Cause: CI installs the newest `fastapi` (0.165.1), whose
  `fastapi/telemetry/_api.py` imports `opentelemetry._logs`, deprecated in
  `opentelemetry-api` 1.46. The check matched any warning text containing
  "deprecated", so a library's own deprecation failed it. Reproduced here
  with the same packages. Not caused by JARVIS code.
- The check was written (2026-10-31) for `vectorMemory.py` using Pydantic v1
  names (`min_items`). It now counts Pydantic's deprecation warnings and any
  deprecation raised from `vectorMemory.py`. Others are still shown in the
  detail.
- Proof it still catches its bug: with `min_items`/`max_items` put back into
  `vectorMemory.py`, the check fails with the newest packages and with the
  older ones. With the file as it is, all 20 `python-checks` test files pass
  with the newest packages.

## 06 What is left

- Owner's PC, after the merge (2026-12-05):
  - `tests/runAll.ts --only=jevClientTest`: passed.
  - `scripts/jevProbe.ts` with the owner's key: 5 of 5 answered, all five
    sentences classified correctly. Latency min 600 ms, median 809 ms, max
    1383 ms (the first call, which also opens the connection). About 480
    input tokens and $0.00002 a decision; total $0.00010034. Output tokens
    are not charged. Every answer came from provider TypeSafe, model
    `typesafe/jev-1.13-20260917`, with ZDR on.
  - Score answers are not whole numbers (for example 1.78 on 0–2): an
    expected value. The client accepts any number in 0..N-1.
- Step 2: see `2026-12-05_jev-goal-judge/`.
