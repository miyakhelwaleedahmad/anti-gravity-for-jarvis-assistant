# 2026-12-22: A page that changes while JARVIS reads it is read again

> **Approved by the owner** (2026-12-22, "Start small fixes"). No protected file is changed.

## Why

`errorRecoveryTest` failed once on Windows CI (run 50992152402): "I encountered an unexpected error … DevTools: Cannot
find context with specified id". To read a page, JARVIS makes a world of its own in it and then runs a fixed script
there. When the tab changes to another document in between, that world is gone.

Reproduced in a real Chromium by moving the tab at exactly that moment: the same error. The same moment while JARVIS
looks which tab is on screen gave "No tab is on screen (is Chrome minimised?)", which was not true.

## Change

- `perception/cdpClient.ts`, `evaluateFixed`: with `{ reads: true }` the script is run again in the new document, at most
  three times and within the same time limit.
- Set for the fixed scripts that only read: page state, which tab is on screen, tab health, page text and page structure
  (`control/browserAgent.ts`, `perception/browserState.ts`).
- **Never for a script that acts** (YouTube play and pause): Chrome gives the same answer when the script itself had
  already run, so running it again could act twice. Those still report the error, as before.
- YouTube's own readings are not changed. The search results and the check that a video plays are already repeated;
  the one reading after a pause is not, and still reports the error if the page changes right then.

## Tests

`tests/pageChangesDuringReadTest.ts`, written first, in a real Chromium: 6 of its first 7 checks failed before the
change. Letting an acting script be repeated makes it fail.
