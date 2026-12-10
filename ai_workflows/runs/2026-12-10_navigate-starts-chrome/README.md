# 2026-12-10: "Open YouTube" did not start JARVIS's Chrome

> **Approved by the owner** (2026-12-10): "Start with Problem 1: Chrome should
> start automatically when I ask JARVIS to open a website." No protected file
> changed (`control/browserAgent.ts`, a new test).

## What the owner heard

"Thank you, just open your Chrome and inside Chrome open YouTube": the planner
chose `browser_navigate` (action `go`, no tab). It failed with *"JARVIS's own
Chrome is not running, so no tab was changed (it starts when JARVIS opens a
page)"* and JARVIS said its Chrome was not running. It failed again on the next
request. Only "open Chrome" (the `open_app` route) started it; after that,
`browser_navigate` worked.

## Root cause

`browser_navigate` (`control/browserAgent.ts`, `navigate()`) looks for its tab
with `chooseTab()` → `checkedChromePort()` (`control/jarvisChrome.ts`). That
function only checks for a running JARVIS Chrome and never starts one. The
other ways to open a page (`browser_tab` "new", `open_app`, `control_browser
open_url`) call `jarvisChrome.ensure()`, which starts it when it is not running
(decision D1). So opening an address worked or failed depending on which tool
the planner chose, and the error even said Chrome "starts when JARVIS opens a
page".

## Change

`navigate()`: for action `go` with no tab named, `jarvisChrome.ensure()` runs
first, then the tab is found as before. `ensure()` keeps every existing rule:
only JARVIS's own profile (never a stale profile port or 9222), the owner's
`JARVIS_CDP_PORT` Chrome when that is set (never a start), and
`JARVIS_CHROME_AUTOSTART=off` (never a start).

Unchanged: back, forward, reload and `go` into a named tab still start nothing
(they need a page or tab that a Chrome that is not running cannot have). The
read tools still never start Chrome to look (owner, Q1).

## Verification (Linux)

| `tests/navigateStartsChromeTest.ts` (new) | Result |
|---|---|
| Before the change | 4 passed, 6 failed (the owner's error text) |
| After | 10 passed, 0 failed |

Covered: Chrome not running → started once, the page opened and checked;
already running → nothing started again; `JARVIS_CHROME_AUTOSTART=off` →
nothing started and the reply names that setting; back, reload, and `go` into
a named tab → nothing started.

Deliberate breaks, each caught: back and reload also start Chrome; a named tab
also starts Chrome; the start ignores `JARVIS_CHROME_AUTOSTART=off`; the fix
removed.

Related tests unchanged and passing: tabTargetingA4Test 72, jarvisChromeTest
130, browserContractsB2Test 28, honestReadToolsA5aTest 36, tabRouteReplyA4Test
17, approvalBudgetR31Test 82, browserControlAgentTest 72 (real headless
Chromium), browserControlTest 10, navigationPolicyTest 15,
browserRefusalSpokenTest 7, ownServiceAndChromeReplyTest 14,
browserObservationTest 43, chromeStateSmokeTest 7. Typecheck clean. Full suite:
319 passed, 0 failed, 2 blocked (no pygame here), 9 skipped.

Not checked on the PC: with JARVIS's Chrome closed, ask "open YouTube" (or
"open your Chrome and open YouTube"). JARVIS's Chrome should start and show
YouTube.
