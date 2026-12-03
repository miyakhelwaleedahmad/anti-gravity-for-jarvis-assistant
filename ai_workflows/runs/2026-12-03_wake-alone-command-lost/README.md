# 2026-12-03 — A command said right after a lone "Jarvis" was lost

> Owner's PC, 2026-12-03 19:20:41. Short-form record.

## Protected-file approval

`voice/wakeWords.py` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-03, "fix both", in answer to "1. Your first command
was lost … This changes the protected file `voice/wakeWords.py` … Reply …
'fix both'. Your reply also gives the OK for the protected files that fix
needs."

## 01 Intake (owner's log)

```
19:20:41 [WakeWord] 🎤 Google STT: "Jarvis"
19:20:41 [WakeWord] extracted command: "" (has_command=False)
19:20:41 [WakeWord] Wake word only (no inline command) — STT listen_start will fire
19:20:41 [WakeWord] 🎤 Google STT: "I can't sleep tell me a story"
19:20:41 [WakeWord] Received pause command — pausing capture.
19:20:46 [STT] Listen timeout, no speech detected.
```

The owner said "Jarvis", paused, then "I can't sleep tell me a story". The
wake-word listener had already recorded the command, but the lone "Jarvis"
was sent first. The bridge gave the mic to STT, and the command was dropped:
it had no wake word, and the follow-up window was closed. STT then heard
nothing for 5 s. The owner had to say it all again (19:21:07).

## 02 Diagnosis

In `_handle_text`, a wake word with no command calls `_dispatch("")` at once,
even when the next phrase is already recorded (in the audio queue, being
recognised, or recognised and waiting its turn).

## 03 Plan

When "Jarvis" comes alone **and** a phrase is pending, hold the wake event
and take that phrase as the command. This reuses the unfinished-command wait
(`_flush_unfinished_if_due`, PR #21):

- it waits only while a phrase is pending, up to `UNFINISHED_HARD_LIMIT_S`;
- if the phrase turns out empty, the wake word is sent alone and STT
  listens, as today;
- with nothing pending, the wake word is sent alone at once, as today.

Test: `tests/python/test_wakeword_alone_then_command.py`, added to the
python-checks job.

## 04 Implementation

- `voice/wakeWords.py` has a new `_awaiting_command` flag. A lone wake word,
  with a phrase pending (`_phrase_pending()`: queued, being recognised, or
  waiting its turn), sets it instead of sending at once.
- The next phrase without a wake word is sent as the command, through the
  same path as the rest of an unfinished command. A new "Jarvis …" sentence
  replaces it.
- `_flush_unfinished_if_due` covers the flag. When nothing is pending any
  more, or past `UNFINISHED_HARD_LIMIT_S`, the wake word goes alone and STT
  listens, as before.

## 05 Verification

- `tests/python/test_wakeword_alone_then_command.py`: 8 checks. With the old
  code, the owner's case and the out-of-order case fail (5 of 8); with the
  fix, all 8 pass.
  - The 3 checks that pass on the old code are the behaviour that must not
    change: nothing pending, or noise.
  - The test runs both listener loops (consumer and flusher), as `run()`
    does.
- Every Python check in `.github/workflows/ci.yml` passes; `compileall` is
  clean. The new test was added to the python-checks job.
- Full CI (Linux): 285 passed, 0 failed, 9 skipped (they need Windows, Redis or a live API).
