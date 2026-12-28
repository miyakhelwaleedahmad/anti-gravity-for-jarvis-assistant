# Camera eyes, step 5.1b: three models for recognising things

## 01 Request

The owner, 2026-12-28: build the two online models and the switch between them, and "just these models for recognition, not another
models": YOLOX-Nano on the PC, Claude Opus 5.6 and GPT-6.2 Sol online.

## 03 Change (no protected file)

| Where | What |
|---|---|
| `core/onlineEyes.ts` (new) | asks Claude Opus 5.6 through OpenRouter, then GPT-6.2 Sol when it does not answer within 14 s, refuses or answers in the wrong form. Sends the picture and a fixed question, only to providers that do not keep the data |
| `core/tools/cameraTool.ts` | for "what am I holding?", "what is this thing?", "recognise this": asks for the owner's yes to that one picture. After a no, or when neither model answers, the model on the PC answers |
| `core/modelSelection.ts`, `core/modelCommands.ts` | `model set camera sol`, `model set camera backup opus`, `model reset camera` in CMD. Only the two models are on the list |
| `interface/camera` (0.5.0) | `jarvis-camera see`: a look that also hands JARVIS the picture, in memory. An older program still works, without the online part |

- **The yes is always asked for**, also with `JARVIS_LEVEL2_POLICY=trust`: a sent picture cannot be taken back.
- **When it cannot work, JARVIS does not ask.** Without a key it never asks. After "no credit" it rests 30 minutes, after no answer 3.
- `JARVIS_CAMERA_ONLINE=off` keeps everything on the PC.
- What the model answers is cleaned, cut short and only said.
- The names `anthropic/claude-opus-5.6` and `openai/gpt-6.2-sol`, and that both take pictures, were read in search results of
  OpenRouter's own pages; OpenRouter cannot be reached from the development machine.

## 05 Verification

| Check | Result |
|---|---|
| `tests/onlineEyesTest.ts` (new), with a stand-in for OpenRouter | 43 pass |
| Rust: format, clippy, all tests | clean; 147 pass |
| Full suite on Linux | 378 passed, 0 failed (3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped) |
| A real answer from either model | **not tested**: no credit |
| The owner's PC | **not run yet** |
