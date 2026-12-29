# Rust brain: the first tests on the owner's PC

2026-12-29, Windows 10, 2010 iMac, mechanical disk, no AVX. The program was built from `18756f7`. `JARVIS_BRAIN_ENGINE=rust` was set in one
CMD window only; `.env` was not changed. The old brain stays the normal one.

## What was seen

| Test | Result |
|---|---|
| `check`, `try`, `models`, `memory` | Work. 30 settings and 6 keys found, both providers OK, 31 facts read from a copy |
| Start | Ready after 6.3 s the first time and 0.3 s the second time, when the disk had been read already. The voice programs came later |
| Hearing, the wake word, the follow-up time, speaking | Work, with the Python programs of today |
| "What time is it", "why is the sky blue" | Right. Gemini said 503 once and was asked again |
| "Stop" after JARVIS had spoken | Works |
| "Stop" while it speaks | Not heard: the microphone is closed then, as with the old brain (VOICE-006) |
| Search by meaning without the Python service | Ready, all facts known |
| "Open notepad" | Opened, and checked |
| Which windows are open | Named, Notepad too |
| The weather in London | Right, although no model answered |
| "Minimise the …" | Heard without its end. **The wrong window went down** (1) |
| "Close the note", "let's close the Notepad" | **Not done: no model** (2) |
| End with Ctrl+C | Clean, twice |

## What was repaired

1. A command that stops before its thing ("minimise the") is asked about, and no model guesses. Rule `WITHOUT_ITS_THING`.
2. Gemini did not answer within 10 s and rested for three minutes, as in the old brain. The backup has no credit (402), so there was no
   model at all. Now a backup that refuses because of its credit or its key is no backup for ten minutes, and when the backup fails, the
   one that rests is asked after all.
3. "Close the notepad" needs no model any more.

The old brain has all three. It is not changed: `bridge/modelRouter.ts` is a protected file.

## Not tested yet on the PC

Files, the browser, sound, screenshots, approvals, goals, the specialists, the window's pages, the camera, and speed against the old brain.
