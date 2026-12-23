# 2026-12-23: The backup model's replies are whole, not cut off or empty

> **Approved by the owner** (2026-12-23, "Approve the reply fix"). No protected file is changed.

## What the owner saw

Gemini timed out and the backup model (qwen, through `bridge/openaiProvider.ts`) answered:

| When | Reply | Tokens used |
|---|---|---|
| 2026-12-21 | "Sir, the only thing that ran was a read-only check listing available capabilities—no files were executed," | 200 |
| 2026-12-23 | empty; JARVIS said nothing | 200 |

A spoken reply has a limit of 200 tokens (`core/orchestrator.ts`). A model that thinks before it answers spends that
limit first. The main provider asks Gemini to think as little as possible and treats an empty reply as an error. The
backup provider did neither.

**Not proven:** that the owner's backup model was thinking. The log shows only that both replies used exactly the limit.
A stand-in model that thinks gives the same two results, down to the silence.

## Change (`bridge/openaiProvider.ts`)

1. **Room to think:** the caller's limit plus `JARVIS_FALLBACK_THINKING_TOKENS` (default 1000; 0 for none). It is a
   maximum, not a length to fill. A call without a limit keeps 1500.
2. **No text is an error** (empty, only spaces, only thinking), as for the main provider. JARVIS then says what the
   steps show. A tool call without text is still an answer.
3. **A spoken reply that is still cut off** ends at its last whole sentence; with none, it is an error. Other text, such
   as a plan in JSON, is passed on as it came.

Not chosen: asking the model to think less. How to ask differs per server, and OpenRouter's documentation could not be
opened from here to check it.

## Known, not changed

- **JARVIS can still be silent in one case:** an action that was checked, and then the reply model fails twice.
  `streamSynthesis` in `core/orchestrator.ts` (protected) only logs that. Seen with the stand-in. It was so before.
- A longer answer takes longer. Past `JARVIS_LLM_TIMEOUT_MS` (10 s) the request fails and JARVIS uses its own words.
- Why Gemini timed out is a separate question.

## Verification

| Check | Result |
|---|---|
| `tests/backupReplyRoomTest.ts` before the fix | 22 checks fail, the silence among them |
| After it: provider, and through the router and orchestrator to what is spoken | pass (28 checks) |
| The same test with the fix broken in five ways | fails each time |
| Full suite on Linux | 341 pass, 1 unexpected failure, then fixed (run again with the related tests; the whole suite was not): `boundaryDoublesTest` asks for every test with a stand-in voice to be listed, and the new one was not |
| The owner's PC, with the real backup model | **not run yet** |
