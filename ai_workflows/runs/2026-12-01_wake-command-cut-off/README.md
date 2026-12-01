# 2026-12-01 — "Jarvis tell me a story about" — the rest of the sentence was lost

> Owner request 2026-12-01: "yes fix this and when you fix this then move to
> next problem". Short-form record.

## Protected-file approval

`voice/wakeWords.py` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-01, "yes fix this", in answer to the proposal "when a
sentence ends with an unfinished word (about, to, the, and…), JARVIS waits a
moment for the rest … It's in voice/wakeWords.py, and I'll check whether that
file is protected before changing it". The owner was told the file is
protected and that this answer is taken as the approval.

## 01 Intake

Owner's PC, 2026-12-01 21:40–21:42 local, twice:

```
[WakeWord] 21:40:55 INFO 🎤 Google STT: "Jarvis tell me a story about"
21:40:55 INFO   extracted command: "tell me a story about" (has_command=True)
21:40:55 INFO Received pause command — pausing capture.
[WakeWord] 21:40:56 INFO Dropped a phrase recorded while capture was paused …
🤖 JARVIS: Sir, your sentence seems to have been cut off mid-orbit. "Tell me a story about... what, precisely?
```

The owner paused after "about"; the wake-word listener ends a phrase after
1.2 s of quiet (`PAUSE_THRESHOLD`), sent the command at once, and the bridge
paused capture, so "the moon" was dropped.

## 02 Diagnosis

`voice/wakeWords.py` `_recognize()`: when a wake word is matched, the text
after it is sent at once (wake event, then `stt_result`) and capture is
paused. A phrase ends after `PAUSE_THRESHOLD` (1.2 s) of quiet, so a pause
mid-sentence ends the command there; what follows is recorded while capture
is paused and dropped.

## 02b Reproduction

`tests/python/test_wakeword_unfinished_command.py`, written before the
change: 4 passed, 4 failed ("tell me a story about" sent at once; the mic
paused; the rest not joined; a new wake sentence did not replace it).

## 03 Patch plan

A command that ends on an unfinished word (`UNFINISHED_ENDINGS`: about, of,
to, for, with, the, a, an, and, or, but, in, on, at, from, into, by, the
possessives, this/that/these/those, some, is, are) is held, and the mic keeps
listening, for `JARVIS_WW_COMPLETION_WAIT_S` (default 4 s; 0 = off):
- the next phrase without a wake word is joined to it and sent;
- a new "Jarvis …" sentence replaces it;
- nothing within the wait: the held words are sent as they are.
A finished command is sent at once, as before.

## 04 Implementation

- `voice/wakeWords.py`: `UNFINISHED_ENDINGS`, `_completion_wait_s()`,
  `_looks_unfinished()`; the send moved unchanged into `_dispatch()`;
  `_flush_unfinished_if_due()` runs in the existing 0.3 s `_buffer_flusher`
  loop. Log lines: `Command looks unfinished (ends with "about"); waiting up
  to 4s for the rest.`, `Rest of the command: "the moon" → "tell me a story
  about the moon"`, `No more words within the wait; sending "…" as it is.`
- `.env.example`: `JARVIS_WW_COMPLETION_WAIT_S`.
- `.github/workflows/ci.yml` python-checks: the new test.

## 04b The follow-up window too

The same log, 21:41:36, in the follow-up window (no wake word):

```
Context chunk: 'the story about'
Flushing buffered context command: 'the story about'
```

`_buffer_flusher()` sent the follow-up buffer after 0.8 s of quiet. Now a
buffer that ends on an unfinished word waits `JARVIS_WW_COMPLETION_WAIT_S`
(at least 0.8 s) before it is sent; a finished one still goes after 0.8 s.
Checks 6 of the same test drive the real 0.3 s flush loop; before the change
10 passed, 2 failed ("the story about" sent after 1 s; "the moon" sent apart).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | wake-word path: 4 passed, 4 failed; follow-up path: 10 passed, 2 failed |
| Pass-after | 12 passed, 0 failed |
| Related tests | test_wakeword_followup 6/6, test_wakeword_pause_drops_echo 33/33; every Python check in the CI file passes |
| Compile | `python -m py_compile voice/wakeWords.py` clean |

## 07 Closure

Status: implemented and Linux-verified. PC check: say "Jarvis, tell me a
story about", pause about 2 s, then "the moon": the log shows `Rest of the
command: "the moon" → "tell me a story about the moon"`.
05b review: no separate review session.
- Full CI (Linux) with both 2026-12-01 fixes (this one and the usage line): 281 passed, 0 failed, 9 skipped.

## 06 Review finding (PR #21, Graphify bot, 2026-12-01)

"A delayed transcript can lose the rest of an unfinished command". Verified:
each phrase is recognised in its own task (Google STT, 1–3 s), and the flush
sent the held words as soon as the wait ended, so a rest whose text arrived
after the wait was lost (and the rest check also required the wait to be
running).

- Reproduction: checks 7 of the same test, added before the change: 13
  passed, 3 failed.
- Fix: recognitions in flight are counted (`_recognize` wraps
  `_recognize_one`); the flush waits while one is in flight or audio waits in
  the queue, up to `UNFINISHED_HARD_LIMIT_S` (10 s) past the wait; the rest
  check holds the words until the flush gives up, not only during the wait.
- After: 16 passed, 0 failed; test_wakeword_followup 6/6,
  test_wakeword_pause_drops_echo 33/33.

## 06b The finding itself: out-of-order recognition

The bot's detailed comment described a different case from the one fixed in
06: "If speech recognition finishes the follow-up phrase before the
unfinished-command phrase, the follow-up is ignored". My first reply on the
thread called it fixed; I reopened the thread and corrected the reply.

- Reproduction: check 8, through the real audio queue and consumer loop,
  with the wake phrase taking 0.4 s to recognise and "the moon" 0 s: 16
  passed, 1 failed (nothing sent; "the moon" ignored).
- Fix: each phrase gets a capture number when it leaves the audio queue
  (`_take_seq`); recognition (`_transcribe`) still runs in parallel, but the
  texts are handled (`_handle_text`) strictly in capture order; a text that
  arrives early waits in `_done`. The flush also waits while a text waits
  there.
- After: 17 passed, 0 failed; test_wakeword_followup 6/6,
  test_wakeword_pause_drops_echo 33/33; every Python check in the CI file;
  `compileall` clean; childEnvCoverageTest 8/8, healthLedgerTest 31/31.
