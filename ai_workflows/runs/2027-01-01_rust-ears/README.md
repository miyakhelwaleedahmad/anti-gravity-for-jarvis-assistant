# Phase 8: JARVIS hears without Python

**Asked for:** the owner, 2027-01-01: finish the half of phase 8 that is open, when it makes no problems. Before: all of it in Rust, and sound
packages are the owner's choice first.

**Built, and off:** with `JARVIS_STT_RUST=on` the Rust brain hears by itself. `voice/wakeWords.py` and `voice/stt.py` are then not started. No new
package, no protected file changed, the old brain does not know the setting. When the model is not there, the Python programs hear as before.

| Part | Where |
|---|---|
| Whisper: reads the model that the Python programs already downloaded, and writes down what was said | `interface/voice/src/whisper/` |
| Where a phrase begins and ends | `interface/voice/src/phrases.rs` |
| The name, the command beside it, sentences that go on. The word lists are those of `voice/wakeWords.py`, compared word by word | `interface/voice/src/name.rs` |
| The microphone, the waiting times, the follow-up without the name, the messages to the brain | `interface/voice/src/ears.rs` |
| `jarvis-brain listen`: 90 seconds to try it. It only writes what it hears; nothing is done with it | `interface/brain/src/listen.rs` |

## How today's JARVIS hears

Google writes down what the microphone hears (`recognize_google`), for the name always. **Without internet today's JARVIS does not hear his
name:** the way out in `voice/wakeWords.py` needs `pocketsphinx`, which is not in `requirements.txt`. Only the listening after the
name has Whisper as its second way.

## The owner's try, 2027-01-01: the first version failed

`jarvis-brain listen` on the owner's PC, with their microphone and voice. Six sentences were to be said.

| What | Result |
|---|---|
| The model file on the PC | read, ready after 1.1 s |
| Windows' own voice, without the microphone | right, 2.7 s of sound in 1.0 s |
| Phrases | 11, most of them noise; three were cut at 8 seconds |
| Calls | one of the five with the name was understood |
| Wrong calls | none |

Two causes in the new code. The first was repeated on the test machine; the second is read from the code and fits the numbers:

1. **The limit for "somebody speaks" was made for a quiet room.** The owner's has a loudness of 80 to 100, the owner's voice only 260 to 680. Noise began
   phrases and did not let them end.
2. **`listen` was deaf while it wrote down.** It did both on one thread, so what was said in the next one to three seconds was lost. The ears of JARVIS
   (`ears.rs`) have a thread for the microphone; only the try was wrong.

**Changed:** the limit follows the quietest tenth of the last five seconds, the hum below 200 Hz is not looked at, and `listen` has its own thread. And
the name is found in another way: when it is not in the text, Whisper is asked how well "Jarvis", "Hey Jarvis" and "Hello Jarvis" fit the beginning, and
how well "Travis", "Chavez", "Java" and "Service". No hint is needed any more.

## Measured in a room like the owner's

Computer voices again, as quiet as the owner's, with two kinds of made noise as loud as the owner's room. The last column is the honest one: 14 voices and 22
sentences that were not used for choosing anything.

| | The 282 pieces used for choosing: calls, wrong ones | New voices and words: calls | Wrong ones |
|---|---|---|---|
| First version | not measured to the end | 35 of 56 | 0 of 100 |
| This version, the model on the PC (`tiny`) | 166 of 190, 1 of 252 (calculated) | 44 of 56 | 0 of 100 |
| The same with `tiny.en`, as large and as quick | | 48 of 56 | 0 of 100 |
| The same with `base.en`, twice as slow | | 50 of 56 | 0 of 100 |

- One phrase for each sentence now (78 for 78); before up to 108.
- Of the 56 commands every word was right in 26 (`tiny`), 29 (`tiny.en`) and 30 (`base.en`); the first version 19. "Screen shot" counts as wrong here.
- **In this noise a small Whisper is not good enough to take over.** Nearer to the microphone it is better; how much, only the next try shows.

### Before the owner's try: a quiet room

On the test machine, with **computer voices**, no real microphone and no room. The small Whisper (`tiny`), the same file for both.

| | The name, when it was said | The name, when it was not | Words wrong |
|---|---|---|---|
| Python's way with this Whisper, 178 pieces | 30 of 65 | 0 of 113 | 31 % |
| Rust, the same pieces | 60 of 65 | 0 of 113 | 24 % |
| Python's way, 104 pieces with 11 other voices | 18 of 30 | 0 of 74 | not comparable |
| Rust, the same pieces | 30 of 30 | **3 of 74** | 23 % |

- These numbers are those of the first version.
- The limit for the name was chosen with the first 178 pieces. The 104 others were tried afterwards, so their numbers are the honest ones.
- The three mistakes: "Travis", and "Java" twice. Many of the 74 pieces were made to sound like the name on purpose.
- The whole chain (phrases, Whisper, rules for the name) with the 104 pieces in a slightly noisy room, as `a_whole_evening` in `voice/tests/whisper.rs`:
  **28 of 30 calls, and 4 of 74 wrongly**, all four "Travis" or "Java".
- Noise, hum, clicks and silence, 8 pieces: the name never.
- A sentence of 2 seconds takes about a quarter of a second here. The owner's PC is much older, without AVX: not known.
- **Not compared with Google**, which is what the owner hears with today. That can be measured only on the owner's PC.

## Tests

- The whole workspace on Linux: 758 passed, 0 failed, in 134 groups. 8 tests of `voice/tests/ears.rs` are the rules with a clock of their own; one goes
  the whole way from the thread of the microphone to the line, with a made-up microphone and a made-up Whisper.
- `cargo clippy -- -D warnings` for Windows, and `cargo fmt`: clean.
- The two tests with real speech need a model and sounds, which are not in the project. Without them they try nothing and say so.
- The Windows program in Wine (not a real Windows, and without a microphone): switched on, JARVIS starts, is on the line in both places, and says that
  there is no microphone. Without the model, or switched off, he starts the Python programs as before.
- GitHub's checks on real Windows: for the first version they were still running when this was written; this version is not uploaded yet.

## Not done

- The changed version is not tried on the owner's PC.
- A small Whisper probably gets more words wrong than Google; how many is not measured. Larger models are read, too, after a download:
  `base.en` (145 MB) took about twice as long here. `small.en` (480 MB) was only prepared, not measured.
- "Jarvis, stop" while JARVIS speaks stays the other part (`JARVIS_STOP_WORD`).
- Python is still needed for JARVIS's usual voice (Edge), until the owner chooses another.

## For the owner

1. `jarvis-brain listen`, and say the same ten sentences as always.
2. If it hears well and quickly: `JARVIS_STT_RUST=on` for a day.
3. Then the choice: this one, a larger model, or Google as today.
