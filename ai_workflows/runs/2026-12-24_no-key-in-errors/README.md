# 2026-12-24: An error of the backup model never shows the API key

No protected file changed. Approved by the owner (2026-12-24, "Fix the key printing").

## 02 Diagnosis

On the owner's PC a new request cancelled a reply the backup model was still writing. `[Orchestrator] Synthesis error:`
printed the whole error, and with it the OpenRouter API key, twice, and the conversation. The log was then shared. The
key was never committed to this repository.

`bridge/openaiProvider.ts` calls the backup model with axios, and an axios error carries its request, headers included.
The router passes the last provider's error on, and several places print errors whole. It was the same for every failure:
no credits, a server error, a time-out, no connection. The other providers use `fetch` or the Anthropic SDK, whose errors
do not hold the key.

## 03 Plan and change

`bridge/openaiProvider.ts`: the error is replaced by one with only its name, message, HTTP status and code, which is all
the router and the status line read. The places that print errors are unchanged.

## 05 Verification

| Check | Result |
|---|---|
| `tests/noKeyInErrorsTest.ts` (new): seven kinds of failure with two made-up keys, printed to any depth, and the owner's case through the real orchestrator and router | before the change 31 of 47 checks fail; after, 47 of 47 pass |
| Broken on purpose, in five ways | the test fails each time |
| The errors of `fetch` and the Anthropic SDK (refused, cancelled, not reachable), printed whole | no key in them |
| The kind each error is put in (`bridge/llmStatus.ts`) | the same before and after |
| Type check | clean |
| Full suite on Linux | 344 pass, no unexpected failure (5 need Windows, Redis or a key, 1 is blocked without Windows) |
| The owner's PC | **not run yet** |

The owner was asked to delete the key and make a new one.
