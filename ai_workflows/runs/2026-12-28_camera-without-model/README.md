# The camera for the owner's own words, without a model in between

## 01 Request

The owner's PC, 2026-12-28, 18:25: JARVIS had just learned the owner's face. "Do you know me" was answered "I know you, sir ...
your favourite color is green", from memory. The camera was never used.

## 02 Diagnosis

`selectPlanningToolNames` offered the model only `owner_face`, as it should. The model may answer without the tool it is
offered, and did. The words for the camera are fixed (`core/faceWords.ts`, `core/cameraWords.ts`); without a model they already
led straight to the tool (`core/offlinePlan.ts`).

## 03 Change

| Where | What |
|---|---|
| `core/offlinePlan.ts` | `cameraPlan`: the face, a photo, one look, for the owner's own words; not for a plan made anew after a failure |
| `core/orchestrator.ts` (**protected**; the owner saw the lines and approved them, 2026-12-28) | `planPhase` uses it before a model is asked |
| `core/tools/cameraTool.ts` | what the camera program itself says about a problem goes into the log ("take my picture" failed the same day, and the log did not say why) |

Learning a face still asks for the owner's yes. The tools still refuse anything but the owner's own words. It also saves the
model's 1 to 6 seconds.

## 05 Verification

| Check | Result |
|---|---|
| `tests/ownerFaceTest.ts`, part 7 (new) | the owner's case failed before the change, passes after; 131 pass |
| Full suite on Linux | 379 passed, 0 failed (3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped) |
| The owner's PC | **not run yet** |
