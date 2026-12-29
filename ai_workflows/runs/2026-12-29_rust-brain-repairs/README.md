# Rust brain: the old brain's mistakes, repaired step by step

The Rust brain copied the known mistakes of the old brain (`tests/recordings/README.md`) until the owner decided. The owner, 2026-12-29:
"just fix each and every thing step by step not at once". The recordings stay as they are: they show the old brain. Each meant difference
stands in the test that compares, so everything else still counts as a mistake.

## Step 1: how it answers

| Before | Now |
|---|---|
| The weather in two places: only the first was said | Each tool that speaks for itself is heard |
| A refused command was explained with its rule, read aloud ("/format\s+[a-z]:/i") | "That command is on my list of dangerous ones." |
| "What does the config say?" with a long file: "The result is in the console." | A model says what is in it. The same for every long text a tool reads, but not for the output of a command |
| A call of a tool that was not offered, written as text, was read aloud | "I can't do that with the tools I have for this, sir." |
| A poem ended as a failed goal | It is done |
| After "no", the request was kept as one to try again | It is cancelled, and "continue what I was doing" does not offer it |
| The model got the owner's sentence twice | Once |

Tests: `tools/tests/requests.rs` (`repaired`, `asked_once`), `goals/tests/book.rs`, `core/src/say/results.rs`. All 250 recorded sentences
go as before but for these.

## Step 2: what it remembers, and dates

| Before | Now |
|---|---|
| The web or a specialist says the opposite of the owner's own word: both were kept, and told | Not kept. The owner may change their mind at any time |
| A goal for "2027-02-30" was planned for 2 March, without a word | "2027-02-30 is not a date I can read" |
| A word of three letters was not searched in the notes: "tea" found nothing | It is found, as a whole word ("tea" is not "team") |
| Three facts of the form "User LIVES_IN …" made a memory space with the name "User" | "User" is no subject. A space of that name that is in the vault already stays |

That the same sentence within a minute got an old memory was never copied.

Tests: `memory/tests/memory.rs` (`the_owners_own_word_stands_alone`), `memory/tests/notes.rs` (`a_short_word_finds_its_note`), `core/tests/moments.rs`.

## Step 3: specialists and goals

| Before | Now |
|---|---|
| A specialist that ended at the limit of its steps "has finished", 0.5 to 0.7 sure | It "stopped before it was done", 0.3 sure. For a goal the task is not done, also after a restart |
| A goal that did not reach what was asked, and is resumed, failed again at once with the work it had | It is planned and worked on once more |
| "Open notepad" as a goal went to the research specialist, who has no hands | Without the screen the goal is not made, and JARVIS says why. With it, the desktop specialist does it |
| A tool that answered nonsense (cut off data, "null", signs) was read aloud | "I got an answer I cannot read, sir. It is in the console." |

Tests: `agents/tests/delegated.rs`, `goals/tests/pursued.rs` (`repaired`), `goals/tests/rules.rs`, `goals/tests/work.rs`,
`tools/tests/requests.rs` (`nonsense_from_a_tool_is_not_read_out`). With the last one the table "going wrong" of the acceptance record has a
test for every line.

## Step 4: the voice

| Before | Now |
|---|---|
| What arrived within half a second after JARVIS began to speak was thrown away as its own echo, a real question too | Only when at least half of its words are JARVIS's own |
| Asked three times before the voice program was there, JARVIS gave the same answer three times (seen on the owner's PC) | Once |

Tests: `voice/tests/small.rs`, `brain/tests/outside.rs` (`asked_again_before_the_voice_is_there`).

## Left as it is

- "Jarvis, stop" while JARVIS speaks is not heard: the microphone is closed then (VOICE-006). It needs a measurement on the owner's PC and a
  change of `voice/wakeWords.py`, which is a protected file.
