# 2026-12-25: Starting a dev server gets the time it was promised

> **Protected files changed:** `core/toolExecutionSandbox.ts`, and one optional field in `core/toolRegistryV2.ts`.
> **Approved by the owner** (2026-12-25, "approve start the 4,5,6").

## 02 Diagnosis

On the owner's PC (2026-12-23) a test website that was slow to start while the PC was busy was stopped after 20 s.
`JARVIS_DEV_SERVER_START_MS` promises 30 s, but the `dev` tool runs under the time budget of its risk level, 20 s.

## 03 Plan and change

1. `core/toolRegistryV2.ts`: a tool can say how long a call needs (`timeNeededMs`).
2. `core/toolExecutionSandbox.ts`: the budget is that time when it is more than the risk level's, at most five minutes. A
   budget the owner set (`JARVIS_TOOL_BUDGET_*_MS`) still decides.
3. `tools/devTools.ts`: `start_server` needs its start time and 15 s for the checks around it. Other actions say nothing.

## 05 Verification

| Check | Result |
|---|---|
| `tests/serverStartTimeTest.ts` (new), with a real server that answers after 22 s | before the change 4 of 13 checks fail; after, 13 of 13 pass |
| Broken on purpose, in three ways | the test fails each time |
| Type check | clean |
| Full suite on Linux, together with the other open changes of this day | 349 pass, no unexpected failure (5 need Windows, Redis or a key, 1 is blocked without Windows) |
| The owner's PC | **not run yet** |

## Known limits

- A server that needs more than 30 s still needs `JARVIS_DEV_SERVER_START_MS`.
