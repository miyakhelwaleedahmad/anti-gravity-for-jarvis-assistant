# 2026-12-03 — A command still being said after a lone "Jarvis" was lost

> Owner's PC, 2026-12-03 20:23:52, after PR #25. Short-form record.

## Protected-file approval

`voice/wakeWords.py` is protected. Owner approval: 2026-12-03, "fix this and
do it quick as it as possible", in answer to the proposal below. This is the
same problem as `2026-12-03_wake-alone-command-lost`, which was approved with
"fix both".

## 01 Intake (owner's log)

```
20:23:52 [WakeWord] 🎤 Google STT: "Jarvis"  → extracted command: "" → wake event sent alone
20:23:52 [STT] Calibration heard 488 (likely speech); using 348
20:23:54 [WakeWord] Dropped a phrase recorded while capture was paused
20:23:58 [STT] Listen timeout, no speech detected.
```

PR #25 waits only for a phrase that is already recorded. Here the owner was
still saying the command when "Jarvis" was handled, so nothing was pending.
The wake word went alone, capture paused, and the half-recorded command was
dropped. STT calibrated while the owner spoke, then heard only silence.

On the third try (20:24:34), STT's Whisper misheard "tell me a" as "10 mi".
The request was then not recognised as a story, so it got no length, mood or
preference instructions, and the reply was cut to 3 spoken sentences.

## 02 Plan and implementation

- After a lone wake word, the wake listener keeps listening for up to
  `JARVIS_WW_WAKE_ALONE_WAIT_S` (default 6 s). The next phrase is the command,
  recognised by the same Google STT that heard "Jarvis".
- If nothing is said, the wait ends (`_flush_unfinished_if_due`), and the wake
  word goes alone so STT listens, as before.
- With `0`, the old behaviour stays: the hand-over is at once, unless a phrase
  is already recorded (PR #25).
- The empty-quotes log line ("replaces the unfinished command """) now reads
  "A new wake sentence: the lone wake word before it is not sent."
- `.env.example` documents `JARVIS_WW_WAKE_ALONE_WAIT_S`.

## 03 Verification

- `tests/python/test_wakeword_alone_then_command.py` now has 12 checks. Its
  check 2 is rewritten for the owner's case, the command said a moment later.
  With the old code, 3 of the 12 fail; all 12 pass now. The old behaviour is
  kept under `JARVIS_WW_WAKE_ALONE_WAIT_S=0`.
- `tests/python/test_wakeword_pause_drops_echo.py` check 10:
  - "wake word only" encoded the old immediate pause. It now runs with the
    wait at 0, unchanged, and passes.
  - New 10b: with the default wait, the recording in progress is kept as the
    command. When the wait ends, capture is paused, and a recording made after
    that is still dropped.
  - Check 14's count of scripted recordings went from 17 to 19 (the 2 in 10b);
    all 19 began.
- Every Python check in the CI file passes, and `compileall` is clean.
- Full CI (Linux): 285 passed, 0 failed, 9 skipped (they need Windows, Redis or a live API).
