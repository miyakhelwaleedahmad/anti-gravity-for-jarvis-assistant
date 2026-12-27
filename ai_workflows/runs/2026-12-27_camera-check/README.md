# Camera eyes, step 0: the camera check

## 01 Issue

The owner wants JARVIS to see through the camera (`docs/implementation/JARVIS_NEXT_FEATURES.md`, feature 5). Before the
plan can promise a live view, we must know whether the camera works from Rust and how fast the owner's PC finds things.

## 03 Change

- `interface/camera` (new): `jarvis-camera.exe`. `check` turns the camera on for a few seconds, measures, says what it
  sees, and turns it off. Nothing else starts it; JARVIS does not know it yet. It keeps and sends no picture.
- The model is YOLOX-Nano from its makers' release 0.1.1rc0, Apache License 2.0 (`interface/camera/model/LICENSE`).
- `.github/workflows/ci.yml`: the program is kept with the other two.
- `docs/implementation/JARVIS_CAMERA_PLAN.md` (new).

## 05 Verification

| Check | Result |
|---|---|
| Rust tests | 10 pass, among them the real model on a real photo: dog, bicycle and car in their places |
| Lint, Linux and Windows | clean |
| The Windows program under Wine | starts; says "Windows finds no camera" |
| Finding things, development machine (processor with AVX-512) | 31 ms a picture. The owner's PC has no AVX and will be slower |
| A real camera | **not tested**: there is none here |
| The owner's PC | **not run yet** |
