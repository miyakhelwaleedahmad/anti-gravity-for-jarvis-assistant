# 2026-12-11: "Open YouTube" opens the owner's everyday Chrome by default

> **Approved by the owner** (2026-12-11): Phase B of the dual-browser plan,
> option "Small B first". The owner approved changing the protected
> `skills/automation/skill.ts` (the `open_app` skill) for this behaviour only.
> No other protected file changed. Obscura and the Phase F router untouched.

## What the owner asked for

1. "Open YouTube" / "Open Google" open in the everyday Chrome by default.
2. "… in JARVIS Chrome" uses JARVIS's own Chrome.
3. "… in my Chrome" uses the everyday Chrome.
4. "Set my everyday Chrome as default browser" / "Set JARVIS Chrome as
   default browser" change the default.
5. "Which browser is currently my default?" is answered.
6. The choice survives a restart, in the existing settings file.
7. No question when a default is set; never a silent switch during a task.
8. Until the everyday Chrome can be read and controlled, say so honestly.

## Change

- `core/browserChoice.ts` (new): the default browser, kept under the
  `browser` key of the existing `data/models/model-selection.json` (no new
  store); the browser a request names ("my Chrome", "JARVIS Chrome"); the
  task's browser; and the limit JARVIS says when a JARVIS-Chrome tool is asked
  for while the everyday Chrome is the request's browser.
- `core/tools/browserSettingsTool.ts` (new): `browser_settings`, actions
  `status` and `set`. Only the owner's own request can set it; an agent
  cannot. Registered in `core/tools/index.ts` (81 tools).
- `core/modelSelection.ts`: saving a model choice keeps the other keys in the
  file (the browser choice).
- ★ `skills/automation/skill.ts` (protected, approved): a web page or Chrome
  opens in the browser the request names, else the default. The everyday
  Chrome is started as the owner starts it (no profile or debugging flags).
- `control/jarvisChrome.ts`, `perception/readTools.ts`: while the everyday
  Chrome is the request's browser, JARVIS's Chrome is not started or read;
  the limit is returned instead. Outside a request (background readers),
  unchanged.
- `control/actionQueue.ts`: the limit is final (not retried).
- `core/reflectionEngine.ts`, `control/tabClose.ts`: the limit is what JARVIS
  says, whole, on the planned path and on the fast tab routes.
- `core/planningToolSelection.ts`: "default … browser" offers
  `browser_settings` to the planner.
- Tests that are about JARVIS's own Chrome set the default to JARVIS Chrome in
  their setup (8 files and `tests/scenarios/harness.ts`). Tool count 80 → 81
  in `README.md` and the two golden fixtures.

## Verification (Linux)

`tests/defaultBrowserTest.ts` (new): 40 passed, 0 failed. Written first; the
tab-route reply check failed (38 passed, 1 failed) before `tabClose.ts` was
changed.

Deliberate breaks, each caught: `open_app` ignores the choice; ignores a
named Chrome; `ensure()` guard removed; `checkedChromePort()` guard removed;
`readablePort()` guard removed; limit not spoken by reflection; limit retried;
tab route reply; planner keyword; model save drops the browser key; agent may
set the default.

Adapted tests, all passing: errorRecoveryTest 18/0, honestReadToolsA5aTest
36/0, jarvisChromeTest 130/0, navigationPolicyTest 15/0, openAppHonestA5dTest
16/0, scenarioIntegrationTest 36/0, tabRouteReplyA4Test 17/0,
typedWhileBusyB4Test 27/0. docsHygieneTest 8/0, replyGoldenTest 32/0,
routeGoldenTest 441/0. Typecheck clean.

Full suite: 321 passed, 0 failed, 2 blocked (no pygame here), 9 skipped (need
Windows, Redis, PowerShell 7 or a live API key).

## Known limits

- The everyday Chrome can only be opened (page or blank). Reading, clicking,
  tab control and YouTube search there are refused with the limit; they need
  the Chrome extension (a later phase).
- The task's browser is kept in memory: it resets when JARVIS restarts. The
  default itself persists.
- With the everyday Chrome as default, a request that needs JARVIS-Chrome
  tools must say "in JARVIS Chrome", or the default must be set to JARVIS
  Chrome.

## Not checked on the PC

1. "Open YouTube": the everyday Chrome opens YouTube.
2. "Open YouTube in JARVIS Chrome": JARVIS's Chrome opens it.
3. "Which browser is currently my default?": "your everyday Chrome", with the
   limit.
4. "Set JARVIS Chrome as default browser", restart JARVIS, ask again: "JARVIS
   Chrome".
5. With the everyday Chrome as default, "search sanam re on YouTube": JARVIS
   says the limit and opens nothing.
