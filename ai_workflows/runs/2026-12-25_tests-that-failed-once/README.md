# 2026-12-25: Two tests that failed once

No protected file changed. Started at the owner's request (2026-12-25).

## 02 Diagnosis

1. `desktopControlTest`, one Windows run on GitHub (2026-12-20): every new tab "did not finish loading within 15 seconds".
   54 other Windows runs from that day on had no failure of it; five runs here on a busy computer passed. **The cause is not
   known.** The log cannot tell: the errors met while waiting for a page were dropped.
2. `providerIsolationTest`, one Windows run (2026-12-25): it expects two calls within an 80 ms pause, and the runner stood
   still for 164 ms between them.

## 03 Plan and change

1. `control/browserAgent.ts`: the result says why a page did not load: still loading, not started, closed, or that Chrome
   did not answer in the tab, with its error. JARVIS says it too. New setting `JARVIS_PAGE_LOAD_MS` for a slow PC (default
   15000, as before).
2. `tests/providerIsolationTest.ts` sets the clock itself, and checks both sides of the pause.

## 05 Verification

| Check | Result |
|---|---|
| `tests/tabLoadReasonTest.ts` (new, a real Chromium) | 6 of 6 pass; `providerIsolationTest` 27 of 27 |
| Broken on purpose, in six ways | the test fails each time |
| Type check | clean |
| Full suite on Linux, together with the other open changes of this day | 349 pass, no unexpected failure (5 need Windows, Redis or a key, 1 is blocked without Windows) |
| The owner's PC | **not run yet** |

## Known limits

- If `desktopControlTest` fails again, its log now holds the reason.
