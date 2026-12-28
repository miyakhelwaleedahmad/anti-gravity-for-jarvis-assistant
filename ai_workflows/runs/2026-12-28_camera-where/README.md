# Camera eyes, steps 5.2 and 5.4: who is there, and "where is my bottle?"

## 01 Request

The owner, 2026-12-28: start the other camera steps that cause no problems, as pull requests. These two use the look of step 5.1a as
it is: no new camera program, no new model, no cost.

## 03 Change (no protected file)

| Where | What |
|---|---|
| `core/cameraWords.ts` (new) | what the owner wants from a look: everything, what is held, people, or one thing. The words of step 5.1a moved here from `core/planningToolSelection.ts` |
| `core/tools/cameraTool.ts` | says how many people there are, on which side the nearest is, and whether it is close, a few steps away or far; says where one thing is and what is near it |

- **Near or far is an estimate, and said to be one.** It comes from how wide a person is in the picture. Someone turned sideways looks
  further away than they are.
- JARVIS says "one person", not "you": it does not know faces (step 5.5).
- "Where is my …" turns the camera on for 43 kinds of things in a room, by the names people use ("sofa", "phone", "bag"). For other
  things ("my keys", "my brother", "my car") the camera stays off.

## 05 Verification

| Check | Result |
|---|---|
| `tests/cameraLookTest.ts` | 114 pass (55 before) |
| Full suite on Linux | 375 passed, 1 failed: `obscuraToolsTest` missed a limit of 1.5 s while a Rust build ran beside it; run alone, it passed twice. 3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped |
| The owner's PC | **not run yet**: the questions, and whether near and far fit that camera |
