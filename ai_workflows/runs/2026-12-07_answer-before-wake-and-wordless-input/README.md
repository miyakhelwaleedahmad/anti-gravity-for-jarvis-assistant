# 2026-12-07 — "approved Jarvis", and typed input with no words

> Two small problems from the owner's PC, fixed together (one PR, one CI run,
> at the owner's request).
>
> **Plan approved by the owner** (2026-12-07): "approve all". `voice/wakeWords.py`
> and `jarvis.ts` are protected and were changed with that approval. A third
> item (no unfinished-sentence check in `voice/stt.py` after a lone "Jarvis")
> was left out by agreement: it has not been seen on the PC.

## A. An answer said before the wake word

**Seen:** asked to approve, the owner said "approved Jarvis" (2026-12-05/06).

**Cause:** `_handle_text` in `voice/wakeWords.py` keeps only the words after the
wake word. "approved" was dropped and JARVIS acted on "Jarvis" alone. The
approval gate already accepts "approved jarvis"
(`security/approvalRequest.ts` strips a trailing "jarvis"); the word never
reached it.

**Change:** with nothing after the wake word, a single answer word before it
in the same phrase is the command: approve, approved, confirm, confirmed,
yes, no, deny, denied, cancel, stop (`_answer_before_wake`). Other words
before the wake word are not used ("play music Jarvis" is the wake word
alone, as before), so talk nearby is not sent. Words after the wake word work
as before.

## B. Typed input with no words

**Seen:** a stray `\` typed at start-up (2026-12-07 18:27) went to Gemini,
which answered with a guess from an earlier conversation.

**Change:** new `core/cliInput.ts` `hasNoWords()`: no letter or digit in any
language. `jarvis.ts`'s typed-input loop ignores such input after the
approval answer and before the orchestrator, and logs
`[JARVIS] Ignored: no words in "\".` Urdu text, "2+2", "exit", "status" and
APPROVE pass.

## Verification (Linux)

- New `tests/python/test_wakeword_answer_before_name.py` (stand-in Google STT
  and bridge): 6 passed, 7 failed before; 13 passed after. Added to the CI
  workflow.
- New `tests/cliInputTest.ts`: 0 passed, 3 failed before; 4 passed after.
- Deliberate-bug checks, each caught: any words before the wake word used
  (3 fail); words before not used (7); digits not counted (1); English
  letters only (1); the check not used in `jarvis.ts` (2).
- Existing wake-word tests pass: `alone_then_command` (12), `followup` (19),
  `followup_in_flight` (6), `pause_drops_echo` (37), `unfinished_command` (25).
- Typecheck clean; full CI suite: 306 passed, 0 failed, 9 skipped (Windows-only or live tests).

## What is left

- Not checked on the PC. When JARVIS asks for approval, "approved Jarvis"
  should approve; typing `\` should show the "Ignored" line.
- "yes Jarvis" or "no Jarvis" outside an approval now sends "yes"/"no" as a
  request (before: the wake word alone).
- `voice/stt.py` after a lone "Jarvis" (over 6 s of silence): no
  unfinished-sentence check. Left until it is seen.
