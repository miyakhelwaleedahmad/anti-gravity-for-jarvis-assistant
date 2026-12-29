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
