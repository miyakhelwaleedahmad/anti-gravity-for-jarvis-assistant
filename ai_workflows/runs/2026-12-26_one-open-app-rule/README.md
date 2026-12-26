# 2026-12-26: Opening an app follows one rule

> **Protected file changed:** `security/riskEngine.ts`. **Approved by the owner** (2026-12-26, "Start phase 1", after the
> diagnosis and the files were named). Phase 1.1 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

`open_app` opens a list of apps and websites, asks before Command Prompt and refuses paths, programs and scripts.
`control_app open` and `restart` start apps too, and both tools are offered when the owner asks to open something. That
tool was risk 1 for every target and had no rule in the risk engine; `AppController.openApp` refused only the characters
`& | ^ < > % "`. So PowerShell, the registry editor or a downloaded program by its path would start at the default level
without a question. Found by reading the code; no sign that it happened.

## 03 Plan and change

1. `security/openAppPolicy.ts`: `openRule()`, the one rule for `control_app`.
2. `security/riskEngine.ts`: `control_app open` and `restart` follow it. A web address is judged as `control_browser open_url`.
3. `control/appController.ts`: the same rule again, for calls that do not come through the registry, and before a restart
   closes anything.

| Target | Before | Now |
|---|---|---|
| Listed apps (Notepad, Calculator, VS Code, Edge, Firefox, Spotify, Settings, Downloads) and web pages | opens | opens |
| Another app by name (Paint, VLC, Word) | opens | asks; the voice may answer |
| Apps that run commands or change the system (PowerShell, cmd, Terminal, regedit, Python …) | opens | asks at the console; agents are refused |
| A path, a network path, a script or installer, an address like `file:` | opens | refused, also in full control mode |

Unchanged: `open_app`, closing, focusing, and Chrome, which always goes to JARVIS's own Chrome.

## 05 Verification

| Check | Result |
|---|---|
| `tests/openAppOneRuleTest.ts` (new) | before the change 120 of 147 checks fail; after, all pass |
| 25 tests around opening, risk, approval, agents and routes | pass on Linux |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- An app the owner opens often and that is not on the list asks each time. It can be added to `APP_ALLOWLIST`.
- `security/openAppPolicy.ts` is not on the protected list yet.
