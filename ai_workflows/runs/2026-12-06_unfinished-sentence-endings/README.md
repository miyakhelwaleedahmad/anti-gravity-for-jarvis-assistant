# 2026-12-06 — More unfinished sentence endings wait for the rest

> **Owner's PC, 2026-12-06 18:43:22.** "Jarvis remember that I am not" was
> sent at once, JARVIS paused the microphone, and "vegetarian" was dropped
> ("Dropped a phrase recorded while capture was paused"). JARVIS asked what
> the owner meant. On 2026-12-05, "remember that I am" was sent from the
> follow-up window in the same way.
>
> **Gate 0 audit** given; the owner answered "yes and push it when it is
> don". The protected `voice/wakeWords.py` was changed with that approval.

## 01 Root cause (Gate 0)

- The wait for the rest of a sentence already existed:
  `2026-12-01_wake-command-cut-off/`, `JARVIS_WW_COMPLETION_WAIT_S`, default
  4 s, with a 10 s hard limit while a phrase is still being transcribed.
- It applies only when `_looks_unfinished()` says so, and that looked only
  at whether the last word was in `UNFINISHED_ENDINGS`. "am", "not",
  "because", "if" and "when" were not in the list. "that", "to" and "is"
  were, which is why "remember that" did wait.
- Both places that send a command use `_looks_unfinished()`:
  - `_handle_text`, for "Jarvis" plus a command;
  - `_buffer_flusher`, for the follow-up window.

  So that function was the only thing to change. Nothing changed in
  `stt.py`, `jarvis.ts` or the timings.

## 02 The fix (`voice/wakeWords.py`)

- **Always unfinished:** because, if, when, while, unless, than, whether,
  i'm, im, i've, i'll, i'd.
- **Unfinished only after certain words** (`UNFINISHED_AFTER`):

  | Last word | After | Unfinished | Still sent at once |
  |---|---|---|---|
  | "am" | "I" | "I am" | "7 am" |
  | "not" | a verb (am, is, are, was, were, do, does, did, will, would, can, could, should, have, has, had, I'm) | "I am not", "it is not", "do not" | "why not", "or not" |
  | "was", "were" | a pronoun | "I was" | — |

- A curly apostrophe (’) counts as a straight one.
- **Timings unchanged:** 4 s wait, 10 s hard limit, sent at once when
  finished, 0.8 s in the follow-up window.

## 03 Verification (Linux)

- **`tests/python/test_wakeword_unfinished_command.py`:** 8 new checks (case
  9), 25 in all. Before the fix, 5 of the new checks failed; after it, all
  25 pass.
  - The owner's "Jarvis remember that I am not" + "vegetarian" gives one
    command.
  - "remember that I am" in the follow-up window waits.
  - 18 unfinished endings are recognised.
  - "set an alarm for 7 am", "why not", "do it or not", "where am I", "I am
    happy" and "I am not hungry" are not held.
- **The other wake-word and STT Python tests pass unchanged:** 12, 6, 6, 37,
  10, 5, 7 and 5 checks. `compileall` is clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 301 passed, 0 failed, 9 skipped
  (the usual 9).

## 04 What is left

- **Endings that still wait.** "what if" and "tell me when" now wait 4 s
  before being sent; that is accepted.
- **Background speech.** Speech said within the 4 s can still be joined to
  the sentence, as before for "that" and "to". A new "Jarvis …" still
  replaces it.
- **After "Jarvis" alone,** `voice/stt.py` records until 0.8 s of quiet and
  has no such check. This was not seen on the owner's PC and is not
  changed.
- **Not yet tested on the owner's PC.**

## 05 CI on Windows: a timing-dependent check (not this change)

- **The failure.** GitHub's `windows` job on PR #44 failed one check in
  `tests/geminiVoiceHandoffTest.ts`, added in PR #40: "2. no overlap:
  speaking_start and speaking_end alternate". It saw start → start → end.
  On Linux the same two sentences give start → end.
- **Why it is the check.** tts.py plays one sentence at a time from one
  queue, so sentences cannot overlap. How many start and end signals it
  sends for two sentences depends on whether the second arrived while the
  first was playing. The check also passed with PR #40 and #43 on Windows,
  so it depended on timing.
- **The fix.** The check now tests what holds in every case: the turn begins
  with a start, never has an end before a start, and ends with an end. "Each
  sentence asked for once / played once, in order" is unchanged. The test
  passed 33/33 three times on Linux, and the Windows sequence also meets
  the new check.
- **Scope.** This is a test-only change. `voice/wakeWords.py` is not
  involved in it.
