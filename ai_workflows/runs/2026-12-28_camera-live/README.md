# Camera eyes, step 5.3: the live view in the JARVIS window

## 01 Request

The owner, 2026-12-28: start the other camera steps that cause no problems, as pull requests. The look is the owner's
(`docs/implementation/look/camera.jpg`).

## 03 Change (no protected file)

| Where | What |
|---|---|
| `interface/camera/src/live.rs`, `main.rs` (0.3.0) | `jarvis-camera live`: pictures, and what is in them, over a pipe. The search for things runs beside the camera and always takes the newest picture, so it never holds up the view |
| `interface/src/camera.rs` (window 0.11.0) | the Camera screen: the picture, a mark and a name on each thing, the list, and a ring with a card for the thing you click. Between two looks the marks glide |
| `system/interfaceFeed.ts` | tells the window whether the camera is allowed (`JARVIS_CAMERA`) |
| `core/tools/cameraTool.ts` | when the camera is busy, JARVIS also names its own camera screen as a reason |

**When the camera is on.** Only after "Turn the camera on", and only while the Camera screen shows it. It goes off when the owner
leaves the screen, minimizes or closes the window, after ten minutes, and when the window crashes: the program ends as soon as its
input is closed, and one second later at the latest, also when the camera hangs. An older JARVIS that does not say whether the camera
is allowed counts as "no".

**Not in this step:** the curved ruler, the distances and the sound level of the drawing (nothing measures them yet), the glowing outline
of a thing (the model gives boxes), and opening the screen by voice.

## 05 Verification

| Check | Result |
|---|---|
| Rust: format, clippy, all tests | clean; 7 new tests for the screen, with the camera program's own sender at the other end, and 4 for the sender |
| The screen drawn on Linux from a photo, with the real model | dog, bicycle and car marked; the ring closes on the dog |
| The Windows programs | build without a warning; under Wine, which has no camera, `jarvis-camera live` sends that reason as the window expects it |
| Full suite on Linux | 376 passed, 0 failed; 3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped |
| The owner's PC | **not run yet**: whether it is smooth, and how much of the processor it takes |
