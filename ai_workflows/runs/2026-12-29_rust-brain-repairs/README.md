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
