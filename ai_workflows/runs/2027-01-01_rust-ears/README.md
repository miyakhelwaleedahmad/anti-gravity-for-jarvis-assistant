# Phase 8: JARVIS hears without Python

**Asked for:** the owner, 2027-01-01: finish the half of phase 8 that is open, when it makes no problems. Before: all of it in Rust, and sound
packages are the owner's choice first.

**State: a library that nothing uses.** On 2027-01-01 the owner allowed the upload for testing only: the brain, the router, the memory, the gate and the
security stay as they are, and Google stays the hearing. So everything that had been built into the brain before (the setting `JARVIS_STT_RUST`, `jarvis-brain listen`) was taken out
again, and also the older microphone experiment of `claude/rust-microphone`. Compared with `main` only `interface/voice` and `interface/pc` differ, by new
files and three lines that name them. Switching it on will be a change of its own, and needs the owner's approval.

| Part | Where |
|---|---|
| Whisper: reads the model that the Python programs already downloaded, and writes down what was said | `interface/voice/src/whisper/` |
| Where a phrase begins and ends | `interface/voice/src/phrases.rs` |
| The name, the command beside it, sentences that go on. The word lists are those of `voice/wakeWords.py`, compared word by word | `interface/voice/src/name.rs` |
| The waiting times, the follow-up without the name, the messages to the brain. Not connected | `interface/voice/src/ears.rs` |
| The microphone, unchanged from `claude/rust-microphone` | `interface/pc/src/microphone.rs` |
| The listening test, a program of its own | branch `claude/rust-ears-test` |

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

## The owner's second try, 2027-01-01

The room had a loudness of 18 this time (looked at without the hum) and the owner's voice 850 to 1,140: nearer, or a quieter day.

| What | Result |
|---|---|
| Phrases | 11, as far as can be seen one for each sentence, none cut and none lost |
| The name | understood in 3 of 6 sentences that seem to begin with it: twice it became "There is", and the name alone was "nothing that is speech" |
| Wrong calls | none |
| Time | 1.0 to 2.0 s for a sentence |

What was really said in two of the lines (6 and 8) is not known.

## The name, tried with real people

Until here every number came from computer voices. Now: recordings of real people, 16 kHz, published for such tests.

- Picovoice `wake-word-benchmark` (Apache 2.0): 384 times "jarvis", and "alexa", "computer", "smart mirror", "snowboy", "view glass"; more than 50 speakers.
- Picovoice `speech-to-intent-benchmark` (Apache 2.0): 619 sentences such as "can I get a small latte"; more than 50 speakers.
- Google Speech Commands v0.02, test set (CC BY 4.0): single words.

Used: 605 pieces with the name (alone; before one of the sentences; before "stop") and 810 without it. For the longer ones two recordings were joined, often of two people. The sounds
are not in the project.

| Rule | Real people call | Real people do not | Similar names, computer voices | Command words early in a sentence, computer voices |
|---|---|---|---|---|
| Only what Whisper writes | 350 of 605 | 0 of 810 | 3 of 264 | 0 of 264 |
| The second version | 566 of 605 | 0 of 810 | 31 of 264 | 0 of 264 |
| Easier when a command follows (never uploaded) | 573 of 605 | 0 of 810 | **52 of 264** | 0 of 264 |
| **This version: one limit for all** (-7, and -1.5 beside the similar names) | **576 of 605** | **0 of 810** | 31 of 264 | 0 of 264 |

- **The easier limit for commands is gone,** and its list of words with it: "Javascript can open files" woke him in 18 of 22 voices.
- The limit was chosen with one half of the recordings and is as good with the other: 95.4 % and 95.0 %.
- The 31: "Jervis" 17 of 22, "Javascript can open files" 7, "Java is a programming language" 4, "Chavez was the president" 3, "Travis" 0 of 66, and "Charles", "Javier", "Jasmine", "Service" 0 of 88.
  No real person saying these names was found, so this is only known for computer voices.
- **"Cannot wake him" is not proven and cannot be.** 0 of 810 means: with 95 % certainty less than about 1 in 270 such pieces. The closest of them was far from the limit
  (-13.4; the limit is -7). A whole day with a TV is a harder test: `jarvis-hearing-test listen`.
- With the computer voices of before it is a little worse than the dropped rule: 29 of 30 and 23 of 28 calls in a little noise, 29 of 30 and 26 of 28 in a room like the owner's; wrongly 5 of 74, 0 of 50, 3 of 66, 0 of 50.
- **None of this is the owner's voice.** With it the second version understood 3 of 6.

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

- The whole workspace on Linux: 756 passed, 0 failed, in 133 groups. The tests of `voice/tests/ears.rs` are the rules with a clock of their own; one goes
  the whole way from the thread of the microphone to the line, with a made-up microphone and a made-up Whisper.
- `cargo clippy -- -D warnings` for Windows, and `cargo fmt`: clean.
- The two tests with real speech need a model and sounds, which are not in the project. Without them they try nothing and say so.
- GitHub's checks on real Windows: passed for the first two versions (`73b249a`, `bb281fb`). For this one: see the branch.

## Not done

- This version is not tried on the owner's PC.
- `microphone.rs` can take JARVIS's own voice out, too; nothing here uses that, and its test stays on `claude/rust-microphone`.
- A small Whisper probably gets more words wrong than Google; how many is not measured. Larger models are read, too, after a download:
  `base.en` (145 MB) took about twice as long here. `small.en` (480 MB) was only prepared, not measured.
- "Jarvis, stop" while JARVIS speaks stays the other part (`JARVIS_STOP_WORD`).
- Python is still needed for JARVIS's usual voice (Edge), until the owner chooses another.

## For the owner

1. The listening test with your own voice.
2. Then the decision how to go on: this one, a larger model, or Google as today. Nothing is switched before.
