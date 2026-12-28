# Camera eyes, step 5.5: the owner's face

## 01 Request

The owner, 2026-12-28: "Plan my face", then, after the plan with two offline models (YuNet and SFace): "build face plan".

## 03 Change (no protected file)

| Where | What |
|---|---|
| `interface/camera/src/face.rs` (new) | finds faces with eyes, nose and mouth, turns each upright, and makes 128 numbers of it that can be compared |
| `interface/camera/src/owner.rs` (new) | `learn`, `who`, `forget`, and who is called "you" in the live view |
| `interface/camera` (0.6.0) | the three words, the two models (39 MB more), Windows' own lock for the file |
| `interface` (0.12.0) | the Camera screen shows "YOU, your face" instead of a percentage that means "a person" |
| `core/faceWords.ts`, `core/tools/faceTool.ts` (new) | the sentences, the tool `owner_face`, and what JARVIS says |

- **Learning asks first**, also with `JARVIS_LEVEL2_POLICY=trust`. It needs one clear face, six times or more, and they must be one person.
- **Kept:** numbers, no picture, in `%LOCALAPPDATA%\JARVIS\owner-face.bin`, outside this public repository and locked with the Windows account. JARVIS itself only looks whether the file is there.
- **"Who am I?" stays a question for the memory** until a face is known. After that the camera answers it.
- **It never approves or unlocks anything**: a photo of the owner looks like the owner. No check against photos is built in, and that is said when a face is learned.
- Nobody else is learned or named.
- "It is you" starts at 0.45, stricter than the makers' 0.363. That number is a choice until the owner's test.

## 05 Verification

| Check | Result |
|---|---|
| The two models against OpenCV, the makers' own way, on two portraits in the public domain | the same box, points and numbers, within a small error |
| Those portraits mirrored, far, turned and dim | 0.90 to 0.96 the same person, 0.12 to 0.20 the other |
| `tests/ownerFaceTest.ts` (new), with a stand-in for the program | 124 pass |
| Rust: format, clippy, all tests | clean; 168 pass |
| Windows' lock for the file, and the program without a camera, under Wine | the lock works, a file without it is refused; `who`, `forget` and `learn` answer as they should without a face or a camera |
| Full suite on Linux | 379 passed, 0 failed (3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped). `boundaryDoublesTest` failed in that run because the new test was not in its list yet; it was added and passes |
| Many real people, glasses, low light | **not tested**: the public test sets could not be reached |
| The owner's PC and camera | **not run yet** |
