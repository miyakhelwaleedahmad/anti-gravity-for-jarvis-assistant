# Three small problems from the owner's PC test

## 01 Issue

The last PC test of the self-aware layer (2026-12-27) passed and showed three problems (`docs/SELF_AWARE_LAYER.md`):

1. JARVIS named one in itself: `control_app` "said done and nothing had happened", 4 times after it was solved.
2. "Tell me what we should improve" was not understood while no AI model answered; "what you should improve" was.
3. After saving a fact it read out "Saved relation: (User)-[FAVOURITE COLOUR]->(green) in long-term memory."

## 02 Diagnosis

1. The owner read out the recorded errors (2026-12-27). The one that came back is "camera is not running" (last on
   2026-12-26); a new one is "notifications is not running" (2026-12-27). Windows was given these two names as they are, and
   they name no program, so nothing opened. The check was right to say so.
   While looking for this, a second fault was found in the code: the check after a close asked only whether the window
   still exists. An app that hides its window and keeps it was recorded as "still open". One recorded case from 2026-10-27
   (Notepad) has that text, but there the window may really have been open.
2. `IMPROVE_WORDS` knew "you" and "JARVIS" only.
3. The tool's result is read out as it is when it is short.

## 03 Change (approved by the owner, 2026-12-27; no protected file)

- `control/appController.ts`: "camera" starts the Camera app (`microsoft.windows.camera:`); "notifications" and
  "notification settings" open that page of Windows Settings (`ms-settings:notifications`). Whether they are asked about is
  as before: the rule in `security/openAppPolicy.ts` is not changed.
- `core/offlinePlan.ts`: "open camera" and "open notifications" need no AI model. The owner tried both on the PC (before this
  change) while no model answered, and JARVIS could not plan them.
- `control/appMatch.ts`: how the windows of these two are recognised.
- `core/verifiers.ts`: a window that is no longer shown counts as closed, and the check says that the program may still run.
  A minimised window is still open.
- `perception/windows_probe.ps1`: "visible" follows the rule of the window list, so a closed Store app that Windows keeps
  cloaked is not visible.
- `core/planningToolSelection.ts`: "we should improve", at the end of the sentence only.
- `core/tools/memoryTool.ts`, `core/replyText.ts`: "I will remember, sir: your favourite colour is green."

`saveRelationConcurrentAskTest` recognised a saved fact by the old words; it now looks for the new ones.

## 05 Verification

| Check | Result |
|---|---|
| New checks, before the change | 19 failed |
| The same, after it | pass |
| Whole suite, Linux | 375 passed, 0 failed; 3 blocked, 5 environment, 3 skipped (need Windows, Redis, keys or PowerShell 7). Run before `core/offlinePlan.ts` was changed; after it, the related tests |
| The owner's PC | **not run yet**: `open camera`, `open notifications`, `close whatsapp` |

## Known limits

- `microsoft.windows.camera:` was not found in Microsoft's own documents; it has to be tried on the owner's PC.
- JARVIS's own window has a Notifications page too. "Open notifications" opens the one of Windows.
- Another name that is no program ("alarms") still opens nothing, and JARVIS says so after a wait.
