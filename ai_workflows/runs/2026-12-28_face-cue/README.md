# Learning the face was stopped by the owner's own "approve"

## 01 Request

The owner's PC, 2026-12-28, "Jarvis, learn my face": the yes was accepted at 18:04:50 and the camera program started. JARVIS
said nothing. At 18:04:52 "approve Jarvis" was heard once more, taken as an interruption, and the learning stopped after three
seconds.

## 02 Diagnosis

- `core/tools/faceTool.ts`: after the yes nothing is said, so the owner cannot know that the camera is on.
- `jarvis.ts` (protected): a wake word while JARVIS works interrupts it. While JARVIS still asks, the words after "Jarvis" are
  waited for and "approve" is left out (2026-12-24); directly after the yes they were not.

## 03 Change

| Where | What |
|---|---|
| `core/tools/faceTool.ts` | after the yes: "Look at the camera now, sir, and turn your head slowly to both sides until I speak again."; the camera goes on three seconds later |
| `core/voiceApprovalListen.ts` | `justApproved`: something was approved in the last ten seconds |
| `jarvis.ts` (**protected**; the owner saw the three lines and approved them, 2026-12-28) | the words after "Jarvis" are also waited for when something was just approved; the log line says so |

A repeated "approve" approves nothing. Any other words after "Jarvis" ("Jarvis, stop") interrupt as before.

## 05 Verification

| Check | Result |
|---|---|
| `tests/voiceApprovalTimingTest.ts`, part 7 (new) | failed before the change, passes after |
| `tests/ownerFaceTest.ts` | 125 pass |
| Full suite on Linux | 379 passed, 0 failed (3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped) |
| The owner's PC | **not run yet** |
