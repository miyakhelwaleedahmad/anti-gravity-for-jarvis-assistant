# Rust brain, phase 8: the Python parts

## 01 Request

The owner, 2026-12-28: complete each phase and merge it when it is done. Phase 8 moves what is still Python
(`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8). A part that hears or speaks worse than today is not switched over.

## The four parts

| Part | State |
|---|---|
| Search by meaning (`memory/vectorMemory.py`, `miniLm.py`) | **Done.** It runs inside JARVIS (`interface/memory/src/meaning`) |
| Screen (`vision/screen_capture.py`) | **Not needed.** Nothing in JARVIS ever switches it on, so it only takes memory. The Rust brain starts it only with `JARVIS_VISION=on` |
| Speaking (`voice/tts.py`) | Windows' own voice is built and off. **Which voice it is to be waits for the owner.** See below |
| Wake word and hearing (`voice/wakeWords.py`, `stt.py`) | **Waits for the owner.** See below |

## The search by meaning

| File | Does | Takes over from |
|---|---|---|
| `pieces` | a text in the pieces the model knows | the package `tokenizers` |
| `model` | the six layers of all-MiniLM-L6-v2, from the file that is on the PC already; nothing is fetched | `miniLm.py`, NumPy |
| `store` | the texts and their numbers, in the same two files (`data/vector`) | `vectorMemory.py` |
| `own` | reads the model 20 seconds after the start, tells it the facts, takes away what is not true any more | `vectorMemorySupervisor.ts`, the end of `memoryManager.ts` |

No new package. Without the model, or with another one (`EMBEDDING_MODEL`), JARVIS asks the old program on port 8000 if the owner runs it,
and else finds facts by their words, as today.

## Checked

- `meaning.jsonl` is a new recording of today's Python: 50 texts in nine scripts, from the whole word splitter and the real model, and a small
  model of the same kind.
- The real model in Rust gives the same numbers for all 50 texts (to 0.0002). This is tried by hand, for the model is 90 MB and not in
  the project: `JARVIS_TEST_MODEL=1 cargo test --release -p jarvis-memory --test meaning`. A text took 36 ms on the development machine, without
  AVX. **Not measured on the owner's PC.**
- The whole Rust program ran with the real model and two facts. Today's Python then read the files Rust had written and compared them with
  its own numbers: "RESULT: the same".
- What the owner wants forgotten leaves the files at once, also before the model is read and when there is none.
- **Rules broken on purpose**: 50, 31 noticed at once, 44 with the new tests, 6 not. Those 6 change no answer: spaces that are taken away
  again a step later, a quick way out before the model is asked, and three guards against dividing by nothing.

## Different on purpose

- No program of its own, no port 8000 and no token for it: the search is a part of JARVIS.
- A search that finds nothing near enough is empty, as before. Searching and adding at the same moment wait for each other.

## What waits for the owner

- **Speaking.** The voice of today comes from Microsoft's Edge browser through the package `edge-tts`. Its current version carries a copy
  of the browser's hidden way to show that it is Edge, and Microsoft changes that from time to time to keep other programs out. It is not copied
  into JARVIS: it is somebody else's lock, and it would break again and again. So without Python JARVIS can speak with
  1. Windows' own voices: free, offline, but they sound worse;
  2. the Gemini voice through OpenRouter, which the Rust brain already has: it sounds good and costs money;
  3. as today, with the small Python program beside the Rust brain. This is what happens until the owner decides.
- **Hearing.** The wake word and the commands go to Google with a key that belongs to the package `SpeechRecognition`, and not to the owner.
  It is not copied into JARVIS either. Without Python JARVIS can hear with
  1. Whisper on the PC. Whether that is quick enough in Rust without AVX, only the owner's PC can say; a small speed test is ready;
  2. an online recognition with a key of the owner, which costs money;
  3. as today, with the two Python programs. This is what happens until the owner decides.
- Packages for the microphone and for Whisper in Rust are not approved yet.

## Speaking without Python: built, and off

The first of the three ways is built (`voice/src/own.rs`, `pc/src/speak.rs`), so the owner can hear it before deciding.
`JARVIS_TTS_WINDOWS=on` switches it on in the Rust brain; `voice/tts.py` is not started then. No new package.

- JARVIS's own mouth is one more speaking program on the line, so everything around it stays as it is: who has the microphone, a stop, the
  order of sentences, and a sound of the Gemini voice, which it plays too.
- `jarvis-brain check` says whether this PC has such a voice. It makes a short sentence and does not play it.
- Tested with a made-up voice and loudspeaker: two sentences in order, a stop in a long one, a sentence that cannot be made, no loudspeaker,
  the end of JARVIS. **Not tested: a real Windows voice, a real loudspeaker.** Wine has no such voice.
- The second way, the Gemini voice, is in the Rust brain already (`JARVIS_TTS_GEMINI`), and needs credit.

## "Jarvis, stop" while JARVIS speaks: built, and off

The owner missed it on the PC on 2026-12-29 (VOICE-006). The wake word program closes its microphone while JARVIS speaks, so that JARVIS does
not answer itself. `JARVIS_STOP_WORD=on` lets the Rust brain listen then with Windows' own small recogniser (`pc/src/stopword.rs`,
`voice/src/stopword.rs`):

- It knows only "Jarvis stop", "stop Jarvis" and "Jarvis be quiet", works without internet, and sends nothing anywhere.
- It has the microphone only while JARVIS is heard, and gives it back when that ends, when it breaks, and when JARVIS ends.
- What Windows is not sure of does nothing. After a stop it does not listen to JARVIS's own answer.
- No new package and no protected file. The old brain does not have it.
- `jarvis-brain check` tries it without a microphone: Windows says the sentence into a file and listens to that file, and to another sentence
  that is no order.
- **On GitHub's Windows (2026-12-31):** "Jarvis, stop." was "understood as an order to stop"; "Good evening. The weather in London is fine
  today." was "not taken for an order to stop". Spoken by Windows' own voice, without noise.
- **Not tested: a real microphone, and JARVIS's own voice from the loudspeaker beside it.** Only the owner's PC can show whether it hears the owner
  over JARVIS. So it is off.

### Tried on the owner's PC on 2026-12-31: it does not work, and stays off

JARVIS stopped himself twice, in "JARVIS version 2 is online, sir" and in a sentence about the sun; the owner had said nothing. Whether it hears
the owner was not tried. The check above (one other sentence) was too little. Measured afterwards on GitHub's Windows, all with Windows' own voice, from files
(branch `claude/stop-word-measure`, never merged). "Loud" is JARVIS's voice beside the order:

| | The whole speech, as built | Pieces of 1.2 s, one each 0.3 s |
|---|---|---|
| Nine sentences of JARVIS alone | no false stop | three weak ones, never with every word sure |
| The order, JARVIS silent | understood (three of three) | understood (three of three) |
| JARVIS at 0.1 | 1 of 2 | 2 of 3 with every word sure |
| JARVIS at 0.3, 0.6 and 1.0 | 0 of 6 | 0 of 9 |

So the listening must be in short pieces and want every word sure, **and JARVIS's own voice must be taken out of the microphone's sound first**, to
about a tenth. Windows has such a part (its voice capture with echo cancellation); it needs no new package. The owner decided to build it.

### The microphone in Rust, without JARVIS's own voice (`interface/pc/src/microphone.rs`)

Built on Windows' "Voice Capture DSP". "Jarvis, stop" uses it now, in pieces of 1.4 s, and wants every word sure. No sound is kept or sent.
Measured on GitHub's Windows with a calculated echo (delay, walls, a loudspeaker that bends the sound, noise), three voices for the order,
nine tries for each number (branch `claude/echo-measure`, never merged):

| | JARVIS quieter by | False stops | Order found, JARVIS at 0.3 | at 1.0 | at 2.0 |
|---|---|---|---|---|---|
| Windows' usual settings | 63, 41 and 5 times | none | 0, 1, 1 of 9 | 0, 0, 0 of 9 | 0, 0, 0 of 9 |
| Without center clipping and noise steps (**built**) | 5, 5 and 4 times | none | 7, 9, 8 of 9 | 6, 6, 6 of 9 | 2, 4, 3 of 9 |

The first number of three is for an order in JARVIS's own voice, the hardest case. Most orders that were missed came in his first two seconds, before
Windows has learned the room. `interface/pc/tests/echo.rs` keeps this true.

**Not tested: a real loudspeaker, a real microphone, a real owner.** `jarvis-brain microphone` tries exactly that on the owner's PC.
`JARVIS_STOP_WORD` stays off until then. The words "Jarvis" and what follows are still heard by Python.

## Gate

"Python is no longer needed": **not reached.** The memory and the screen do not need it any more; the voice does.
