# 2026-12-11: "Maximize the Chrome you are using" changed the wrong window

> **Approved by the owner** (2026-12-11): option "Ask which one", then
> Phase A of the dual-browser plan ("Proceed with Phase A only: Problem 2").
> No protected file changed. Browser architecture and Obscura untouched.

## What the owner heard

Two Chrome windows were open: the owner's everyday Chrome and JARVIS's own.
"Maximize the Google Chrome that we are [using]": `control_window` maximized a
Chrome window, and its check said "the window is maximised", but it was the
other one. `control_app` focus brought the wrong one forward in the same way.

## Root cause

Three places took the first window that matched the name (`.find(hasHandle)`):

- `control/windowController.ts`, `findHwnd()`: focus, minimize, maximize,
  move, resize
- `control/windowController.ts`, `close()` by name
- `control/appController.ts`, `focusApp()`

Both Chromes are `chrome.exe`, so "chrome" got whichever window Windows
listed first.

## Change

- `control/appMatch.ts`: `oneWindowOrAsk()` returns the one window meant, or
  throws a question naming each match by title (`whichWindowQuestion()`, up to
  three, then "or one of N more"); `isWhichWindowQuestion()` recognises it.
- `control/windowController.ts`, `control/appController.ts`: the three places
  above use it.
- `control/actionQueue.ts`: the question is final (not retried).
- `core/reflectionEngine.ts`: the question is what JARVIS says, on its own.

Unchanged: one matching window is acted on with no question; a window handle
is never a question.

## Verification (Linux)

| `tests/whichWindowQuestionTest.ts` (new) | Result |
|---|---|
| Before the change | 6 passed, 10 failed (the first Chrome window, the everyday one, was maximized) |
| After | 18 passed, 0 failed |

Deliberate breaks, each caught: never ask; window tools pick the first;
control_app focus picks the first; close picks the first; the question
retried; the question not spoken alone; only two windows named.

Related tests (45 that import the changed files): 41 passed, 0 failed; 4 not
runnable here by design (windowControlTest needs Windows, windowsScriptsTest
needs PowerShell 7, finalIntegrationSuiteTest needs a live API key,
replyChecks is a helper). Full suite: 320 passed, 0 failed, 2 blocked (no
pygame here), 9 skipped. Typecheck clean.

Known limits: windows with the same title cannot be told apart by title; the
window list has one main window per program process, so a second window of
the same Chrome process is not in the question.

Not checked on the PC: with the everyday Chrome and JARVIS's Chrome both
open, say "maximize Chrome". JARVIS should ask which, naming both, and change
nothing until answered.
