# JARVIS's camera eyes: the plan

The owner's decision (2026-12-27): the camera comes directly after the film
look of the window, in Rust, and its first part may be built beside phase 9.
The six steps and the look are in `JARVIS_NEXT_FEATURES.md`. This file says how.
It is deleted when step 5.5 has passed on the owner's PC.

## How it is built

`interface/camera` is a program of its own, `jarvis-camera.exe`. **The camera is
on only while this program runs**, and JARVIS starts it only when the owner asks.
When it ends, or crashes, Windows turns the camera off. A camera that hangs
cannot hang the window or JARVIS.

| Part | With | Costs | Where the picture goes |
|---|---|---|---|
| The camera | Windows' own Media Foundation | nothing | stays in memory |
| Finding things: 80 everyday kinds, with their place | YOLOX-Nano (Apache License 2.0), run by `tract`, in Rust | nothing | stays on the PC |
| "What am I holding?", for everything else | an online model through OpenRouter (owner, 2026-12-27), only after the owner's yes | per picture; needs credit | leaves the PC, that one picture |
| Knowing the owner's face | YuNet (MIT) finds the face, SFace (Apache License 2.0) compares it, both run by `tract` | nothing | stays on the PC |

YOLOX-Nano is small and fast, and often wrong about small or half-hidden
things. Its larger brothers see better and need about six times the work or
more. Which one fits is decided by the measurement in step 0.

The online helper stands beside YOLOX-Nano, never in its place. The owner wants
the best one that is also fast, and pays for it (2026-12-27). Published results
(Ultralytics, mAP50, read in search results only; none measured by us):

| Model | Right boxes | Time a picture | 1,000 pictures |
|---|---|---|---|
| **Claude Opus 5.6** (first choice) | 0.605, first | 1.3 s | not published |
| Claude Sonnet 5.6 | 0.598 | 2.0 s | not published |
| Gemini 4 Carbon | 0.584, first on an older list | 7.6 s | $25.87 |
| GPT-6.1 Terra | 0.560 | 5.1 s | $4.36 |
| GPT-6.2 Sol | 0.539 to 0.551 | 3.4 s | $8.10 |
| MiniMax M3.1 Flash | 0.289 | first word after over 40 s | not looked up |
| Perceptron Mk1.5 | not in that test | not found | not looked up |

**Decided by the owner (2026-12-27):** YOLOX-Nano on the PC, Claude Opus 5.6 as
the online helper, GPT-6.2 Sol when Opus does not answer. The owner can change
both online models at any time, by asking JARVIS or in the settings, without a
change to the code (part of step 5.1, with the model choices JARVIS already has
in `core/modelSelection.ts`). A model that cannot take a picture is refused
with that reason.

**Only these three (owner, 2026-12-28):** YOLOX-Nano, Claude Opus 5.6 and GPT-6.2 Sol,
no other model for recognising things. So the comparison planned below, with
Gemini 4 Carbon, is not made; `model set camera` swaps the two online ones.

Another test (Roboflow) puts GPT-6.3 Astra first; no Claude result was found
there. This plan was written with the help of a Claude model, so the choice is
not left to it: before one is built in, the same few test pictures go to Opus
5.6, GPT-6.2 Sol and Gemini 4 Carbon, the owner compares the answers, and what
the provider does with a picture is read. The helper is used for one picture at
a time, after a yes, and counts towards the daily cost limit (gap A) once that
exists.

## Steps

| Step | What | State |
|---|---|---|
| 0 | `jarvis-camera check`: which camera, how many pictures a second, how long finding things takes, what it sees. Decides the model and whether the live view can run on this PC | **done** (owner's PC, 2026-12-27; the numbers are below) |
| 5.1a | JARVIS asks the program for one look: "what do you see?", "what am I holding?"; everything on the PC | built (`2026-12-27_camera-look`). The program's look passed with the real camera (owner's PC, 2026-12-27: a person, 64% and 88% sure); the question in JARVIS worked twice (owner's PC, 2026-12-28), but a perfume bottle was called a cell phone: it is not one of the 80 things |
| 5.1b | The online helper, its backup, and changing them | built (`2026-12-28_online-eyes`) and tested with stand-ins; a real answer needs credit at OpenRouter |
| 5.2 | Where the owner is: left, middle or right, near or far, how many people | built (`2026-12-28_camera-where`), not tried on the owner's PC yet |
| 5.3 | The live view in the window, in the film look | built (`2026-12-28_camera-live`), not tried on the owner's PC yet |
| - | "Take my picture": one photo that is kept (owner, 2026-12-28) | built (`2026-12-28_take-my-picture`), not tried on the owner's PC yet |
| 5.4 | "Where is my bottle?" | built with 5.2, for one look; in the live view a ring shows the thing that is clicked |
| 5.5 | The owner's face: "learn my face", "do you recognise me?", "forget my face", and "you" in the live view | built (`2026-12-28_owner-face`; approved by the owner, 2026-12-28). First try on the PC (2026-12-28): asked and approved, then stopped by a second "approve"; corrected in `2026-12-28_face-cue`. Second try: **learned**. "Do you know me" did not look; corrected in `2026-12-28_camera-without-model` |

## The owner's face (step 5.5)

**Why these two models (looked up 2026-12-28).** The owner's university system
uses ArcFace from InsightFace; its ready-made models are for non-commercial
research only, and this repository is public. The online models do not help:
Claude's documentation says that it does not name people in pictures, and no
model for faces was found at OpenRouter. YuNet and SFace may be used freely,
and both run in Rust. They come on top of the three models above, for the
face alone (owner, 2026-12-28).

**The limit.** The makers of SFace call two faces one person from 0.363 on
(0.994 right in their own test). JARVIS says "it is you" from 0.45, and between
0.30 and 0.45 "I am not sure". 0.45 is a choice, not a measurement: a public
set of faces could not be reached from the development machine. The answer
carries the number (`like`), so the owner's own test can correct it: with and
without glasses, in low light, and with another person.

**What it cannot do.** It takes a photo of the owner for the owner. So a known
face never approves, unlocks or allows anything.

## Measured on the owner's PC (step 0, 2026-12-27)

| What | Measured |
|---|---|
| Camera | Built-in iSight, 640 x 480 |
| Model ready | 1.5 s |
| First picture | 1.4 s after the camera goes on |
| Pictures a second | 14.8 |
| Finding things in one picture | 263 ms, the slowest 274 ms |
| Seen | person (middle, 57% sure) |

So YOLOX-Nano stays: its larger brothers need about six times the work. The
live view can move at about 15 pictures a second with new boxes about 4 times a
second; between two looks the boxes are moved along (step 5.3).

## Rules

- Off until asked. The window shows plainly while the camera is on.
- No picture is saved, except one photo when the owner says "take my picture" (owner, 2026-12-28): in the Pictures folder, under JARVIS. If Windows keeps that folder in OneDrive, OneDrive copies it too. None leaves the PC through JARVIS without a yes for that picture.
- Of a face only the owner's is kept, only after "learn my face" and a yes: 128 numbers for each of about 12 pictures, no picture, in the owner's Windows folder (`%LOCALAPPDATA%\JARVIS\owner-face.bin`), locked with their Windows account. "Forget my face" deletes it. Nobody else is ever learned or named.
- What JARVIS says it sees comes from the model, with how sure it is. A distance from one camera is called an estimate.
- `JARVIS_CAMERA=off` in `.env` keeps it off for good.
- Only the owner's own question turns it on: not an agent, not a goal, not a text JARVIS reads.
