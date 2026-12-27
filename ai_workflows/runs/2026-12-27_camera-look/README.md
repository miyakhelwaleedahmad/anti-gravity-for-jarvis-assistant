# "What do you see?": one look through the camera

## 01 Task

Step 5.1 of `docs/implementation/JARVIS_CAMERA_PLAN.md`, its first part: everything on the PC, no online model. The owner
approved the start on 2026-12-27, after the camera check had passed on the PC (its numbers are in the plan).

## 03 Change (no protected file)

- `interface/camera` 0.2.0: `jarvis-camera look`. The camera goes on, gives three pictures and goes off; then the things in them
  are found. What is there in one picture only is left out. The answer is one line of JSON. It ends by itself after 15 s.
- `core/tools/cameraTool.ts` (new): the tool `look_through_camera`, risk 1, Windows only. It starts the program without a
  shell and without keys, and says what is seen, with "I think" when the model is less than 70% sure.
- `core/planningToolSelection.ts` (`asksToLook`), `core/offlinePlan.ts`, `core/toolNameLists.ts`: which questions are meant,
  also when no AI model answers.
- `JARVIS_CAMERA=off` keeps the camera off.
- "Open webcam" opens the Camera app, as "open camera" does (`core/offlinePlan.ts`, `control/appController.ts`, `control/appMatch.ts`).

The camera goes on only for the owner's own words. An agent, a goal, a repair, or a page that says "use the camera" cannot
turn it on. No picture is kept or sent, and none reaches JARVIS. A camera that failed is not tried again for the same request.

## 05 Verification

| Check | Result |
|---|---|
| Rust: `look`, five new tests | pass; clippy and the formatter clean |
| The Windows program under Wine (no camera there) | says "Windows finds no camera" as JSON |
| `tests/cameraLookTest.ts` (new) | 55 checks pass; the camera program is a stand-in there |
| Whole suite, Linux | 376 passed, 0 failed; 3 blocked, 5 environment, 3 skipped. Four of them compare the number of tools (88, now 89) or list the test's stand-ins; they were updated and run again |
| `jarvis-camera look` with the owner's real camera, 2026-12-27 | **pass**, twice: one person, 64% and 88% sure |
| "What do you see?" in JARVIS on the owner's PC | **not run yet** |

## 06 After the owner's test (same day)

"Open my webcam camera": this time an AI model answered. It was offered `open_app`, `control_app` and `windows_overview`, took the
last one, and listed the camera instead of opening it. When opening the camera or the notifications is all the owner asks for,
the model is now offered `control_app` only (`opensOneThing` in `core/planningToolSelection.ts`, also used without a model), and
"webcam camera" is known as the camera. Five new checks in `tests/openAppOneRuleTest.ts` failed before this change and pass now; 40 test files that use these
parts pass.

## Known limits

- The model knows 80 everyday things and is often wrong about small or half-hidden ones. "What am I holding?" says what it
  sees, not whether it is in the hand.
- "Left" and "right" are those of the picture.
- The JARVIS window does not show yet that the camera is on; the light of the webcam does. It comes with step 5.3.
- The online helper (5.1b) is not built.
