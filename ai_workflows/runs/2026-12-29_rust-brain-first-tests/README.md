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

## The second and third day: 2026-12-30 and 31

The program was built from `58388d3`, with the repairs above.

| Test | Result |
|---|---|
| Open notepad, maximise it, minimise it | Work; the right window each time, also when Google heard "Notepad jar" |
| "Minimise the" | "Minimise what, sir?", and nothing was done |
| The weather in London and Dubai | Both said, right |
| "Are you listening?" before the voice was there | Answered when the voice came |
| Google cut the connection (WinError 10054) | Two phrases lost. Repaired in `voice/wakeWords.py` (`2026-12-31_hearing-tries-again`) |
| "Exit" by voice | A model said "Goodbye, sir!", and **JARVIS went on** (1) |
| The first question that needs a model | "The notes took too long", twice in three starts: **answered without the notes** (2) |
| End with Ctrl+C | Clean, both times |

1. "Exit" and "quit" by voice get the true answer now: "I can't close myself by voice, sir." Typed at the console they end JARVIS, as before.
2. The notes of the vault are read ten seconds after the start, so the first question does not wait for the disk.

"Close the notepad" has not been seen on the PC yet.

### 2026-12-31, the second run (built from `29055e1`)

| Test | Result |
|---|---|
| Open and close Notepad | Work |
| "Create a file called jarvis-test.txt on my desktop with the text hello" (typed) | Done and checked. Not asked, because `JARVIS_LEVEL2_POLICY=trust` |
| "Delete jarvis-test.txt from my desktop" (typed) | Asked at the console with the right file, level 3; after "yes" it went to JARVIS's trash, checked |
| The first question | With the notes; they were read ahead |
| "Exit" by voice | "I can't close myself by voice, sir." |
| "Close the Notepad Jarvis" | The name at the end: lost. Repaired (`2026-12-31_name-at-the-end`) |
