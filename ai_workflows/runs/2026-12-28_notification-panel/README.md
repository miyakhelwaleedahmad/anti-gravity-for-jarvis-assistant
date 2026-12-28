# "Open notifications" shows the panel on the right, and a held thing only "looks like" something

## 01 Issue

The owner's PC, 2026-12-28, 08:58 to 09:00, JARVIS at b93bc49, no AI model answering (Gemini timed out, the backup had no credit):

- "Open notification" was answered "I have opened the notifications, sir". The owner: "I can't see at my screen the notification
  bar". "Maximize the notification bar" then ended in "I'm experiencing difficulty".
- "What am I holding": a perfume bottle was called a cell phone, said as a fact ("I see a cell phone").

## 02 Diagnosis

- JARVIS opened the notifications page of Windows Settings (`2026-12-27_pc-test-fixes`), and the check found the Settings window. The
  owner meant the panel that slides in on the right. It is no program: Windows+A opens it, and the same keys close it.
- The model on the PC knows 80 things and perfume is not one of them. It gave the bottle the nearest name it has, with 70% or more.

## 03 Change (no protected file)

| Where | What |
|---|---|
| `control/appController.ts` | "notifications", "notification bar / panel / center", "action center": Windows+A. The window in front is read first, so the keys do not close an open panel or open a closed one. "Notification settings" still opens the page of Settings |
| `core/verifiers.ts` | the panel is in no list of windows, so the check reads which window is in front ("Action center"). Not seen there: "could not be checked", never "failed", because a second try would close the panel |
| `core/planningToolSelection.ts`, `core/offlinePlan.ts` | open, show, maximize and close the notifications work without a model |
| `core/tools/cameraTool.ts` | "It looks like a cell phone …, but I know only 80 everyday things, so it may be something else" |

## 05 Verification

| Check | Result |
|---|---|
| Unit tests: `openAppOneRuleTest`, `closeByNameTest`, `noModelAnswersTest`, `cameraLookTest` | pass (169, 99, 54 and 55 checks) |
| Full suite on Linux | 376 passed, 0 failed; 3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped |
| The owner's PC, 2026-12-28, 10:24 to 10:26 | the panel opened and closed, and the check saw both; the perfume bottle "looks like a cell phone …, so it may be something else" |

Naming perfume and other things outside the 80 needs the online helper (camera step 5.1b), which needs credit at OpenRouter.

## Seen on the PC in the same log

- "What am I holding" worked twice without a model, in 9.9 s and 4.9 s; the camera was off afterwards.
- JARVIS said a doubt before it started ("control app has never worked yet. I'll try anyway"), then the app was opened.
- JARVIS did not take its own voice for a command (`2026-12-27_no-self-echo`).
- "Open my camera" was not tried.
