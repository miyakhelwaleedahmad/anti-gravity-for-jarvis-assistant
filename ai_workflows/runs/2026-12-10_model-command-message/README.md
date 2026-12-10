# 2026-12-10 — "model reset" with extra words said "Say which specialist"

> **Approved by the owner** (2026-12-10): "Fix Problems 1 and 2 in separate PRs."
> No protected file changed (`core/modelCommands.ts`, `tests/modelSelectionTest.ts`).

## Root cause

On the owner's PC two commands arrived on one line:
`model reset conversationmodel reset conversation`. `parseModelCommand()`
sent "no specialist" and "a specialist plus extra words" to the same reply,
"Say which specialist: model reset research.", although a specialist was
named. `model list` with extra words ignored them and listed the first word.

## Change

- `model reset` and `model list` with extra words answer:
  `"model reset" takes one specialist; I read "…". For example: model reset conversation.`
- `model reset` / `model list` with nothing after them still ask which
  specialist. Every other command is unchanged.

## Verification (Linux)

| `tests/modelSelectionTest.ts` | Result |
|---|---|
| Before the change (4 new checks) | 65 passed, 2 failed |
| After | 67 passed, 0 failed |

`pnpm typecheck` clean. Not checked on the PC.
