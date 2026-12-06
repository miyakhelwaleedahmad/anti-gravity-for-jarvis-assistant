# 2026-12-06 — A provider that just timed out is skipped for a while

> **Owner's PC, usage log 2026-11-30 to 2026-12-06** (`data/usage/model_usage.jsonl`).
> - Gemini answered 59 planning calls: median 1.8 s, 90 % within 8.6 s, slowest 22 s.
> - The backup answered 28 times. 17 of those followed a Gemini time-out, in
>   bursts: 4 in 2 minutes (1 and 2 December), 3 in a minute and 2 in a
>   minute (6 December), plus 5 single ones. The other 9 followed a quick
>   Gemini error.
> - The log showed only 1 Gemini time-out: the other 16 were not recorded.
>
> **Plan approved by the owner:** "approve it and push it". `bridge/modelRouter.ts`
> and `bridge/providerGuard.ts` are protected and were changed with that approval.

## 01 Root cause

- **Each request in a burst waited the full limit on Gemini again.** The
  failover limit is 10 s (`JARVIS_LLM_FAILOVER_TIMEOUT_MS`). The provider
  breaker (`ProviderGuard`) counts only rate limits (429), so after a
  time-out the next request asked Gemini first again: up to 10 s of silence
  before the backup answered, each time.
- **Gemini's own failure was not in the usage log.** `ModelRouter.chain()`
  wrote one record per request, for the provider that answered; a failed
  attempt before the backup was only a console warning.

## 02 The change

1. **A slow-provider cooldown** (`bridge/providerGuard.ts`). After
   `JARVIS_LLM_SLOW_AFTER` time-outs in a row (default 1), `slowForMs()` says
   the provider is slow for `JARVIS_LLM_SLOW_COOLDOWN_S` (default 180; 0 = off).
   Log: `[ProviderGuard] gemini: 1 time-out(s) in a row; a backup answers instead for 180 s.`
   An answer from it ends the cooldown at once; a time-out after it starts it again.
2. **The router skips it** (`bridge/modelRouter.ts`) while it is slow and a
   configured provider follows it in the order. Log:
   `[ModelRouter] gemini timed out recently; skipped for N s more, the backup answers.`
3. **The failed attempt is recorded** in the usage log (`ok: false`, its own
   time and error) when a backup follows. The backup's record is unchanged
   (`fallbackUsed: true`).

Unchanged: the 10 s limit; the 429 breaker; a provider with no backup (or the
last in the order) is never skipped; a request naming a provider is never
skipped; a cancelled request does not count; server errors and other quick
failures do not start the cooldown.

## 03 Verification (Linux)

- New `tests/slowProviderCooldownTest.ts`, with stand-in providers (no
  network, no paid calls). Before the change: 8 passed, 6 failed. After: 15 passed.
- Deliberate-bug checks, each caught by the test:
  - skipping the last provider too (2 checks fail);
  - not recording the failed attempt (1 fails);
  - an answer not ending the cooldown (1 fails; a check was added for this,
    as the first version of the test missed it);
  - every failure starting the cooldown, not only time-outs (1 fails).
- Existing tests still pass: `timeoutFailoverTest` (8), `providerFailoverTest`
  (13), `failoverTimeoutTest` (10), `llmTimingTest` (24), `modelRouteRound3Test` (43).
- Typecheck clean; full CI suite: 303 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 04 What is left

- **PC check.** When Gemini times out, look for the `[ProviderGuard] …
  a backup answers instead for 180 s` line; the next requests within 3
  minutes should answer without the 10 s wait, with the `skipped` line.
- **Not verified on the PC:** whether 180 s is the right length. The owner's
  bursts lasted up to about 2 minutes. The usage log now records each
  Gemini time-out, so the next week's log can show whether to change it.
- The cause of Gemini's slow answers is not addressed here (Google's side or
  the network); this change only stops waiting on it twice.
