# JARVIS asks only for dangerous things

## 01 Issue

The owner's PC, 2026-12-27: "tell me what is currently on at my screen" ended in an approval question for a PowerShell
command, also in full control mode. The owner: opening and closing apps is not a deletion, so it must not be asked about;
JARVIS should ask only there.

## 02 Diagnosis

- The word "screen" offered the planner `control_system`, and nothing else. It took PowerShell, which always asks.
  `windows_overview` reads the open windows without a question and was not offered.
- `JARVIS_LEVEL2_POLICY` knew two ways: full control mode first (`session`), or a question for each action (`ask`). Both
  treat closing Notepad like ending a service.

## 03 Change (protected files approved by the owner, 2026-12-27)

- `security/ownerTrust.ts` (new): the list of what runs without a question. What is not on it asks, also a new action.
- `security/riskEngine.ts` (protected): the setting `trust` and its outcome. Refusals and level 4 come first, as before.
- `core/toolRegistryV2.ts` (protected): asks the list, and runs such a call with the level it needs, for that call only.
  The log says "done without asking".
- `security/approvalScope.ts`: marks a call that ran by this rule.
- `control/appController.ts`: all windows of exactly the program the owner named close without the list being shown.
- `core/planningToolSelection.ts`, `core/worldState.ts`: a question about the screen gets the open windows.

The request must name typing, clicking, a file or the program to stop, so text on a page JARVIS reads cannot cause it.
Agents, goals and repairs may only open, close and arrange apps and windows without a question.

The setting is off unless `JARVIS_LEVEL2_POLICY=trust` is in `.env`.

## 05 Verification

| Check | Result |
|---|---|
| `tests/ownerTrustTest.ts` (new) | 61 checks pass |
| 15 safety and app tests | pass |
| Whole suite, Linux | `routeGoldenTest` failed on the intended change ("what is on my screen": `windows_overview` instead of `control_system`); that one answer is recorded anew |
| The owner's PC | **not run yet** |

## Known limits

- A program with a close name, a protected program (JARVIS's own CMD window) and the owner's everyday browser still ask or are refused.
- PowerShell runs without a question only for a short list of commands that read the PC's state.
