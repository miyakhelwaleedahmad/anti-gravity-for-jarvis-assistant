# 2026-12-05 — One sentence answered twice; one sentence split into two commands

> Owner's PC, 2026-12-05 12:51–12:53, while testing the goal judge. Short-form
> record. Protected files changed with the owner's approval (2026-12-05):
> `jarvis.ts` and `voice/wakeWords.py`.

## 01 Intake (owner's PC log)

**A: one sentence answered twice.**

```
12:51:24 [WakeWord] Wake word alone: listening up to 6s for the command.
12:51:30 [JARVIS] Wake word detected; requesting STT listen_start
12:51:42 [MicOwner] WAKE_WORD tried to take mic but it is owned by STT (wakeword_resume). Rejected.
12:51:42 [WakeWord] Context active for 15 seconds. Listening without wake word.
12:51:50 [WakeWord] Wake word + inline command: "find the three best free not taking a for window in recommend one"
   … answered …
12:52:08 [STT] STT result sent. raw='jarvis find the three best free not taking a for window in recommend one'
12:52:08 [JARVIS] STT result received during SPEAKING. Treating as barge-in.
   … the first answer cut off, the same question answered again …
```

**B: one sentence split into two commands.**

```
12:52:41 [WakeWord] Context chunk: 'ok so find … name three apps give the price'
12:52:42 [WakeWord] Flushing buffered context command: 'ok so find … give the price'
12:52:43 [WakeWord] Context chunk: 'please open Pakistani rupe'
12:52:43 [WakeWord] Flushing buffered context command: 'please open Pakistani rupe'
   … later: "open pakistani rupe" → open_app → Google opened
```

## 02 Diagnosis

- **A.** After a lone "Jarvis", STT records (listen_start). JARVIS's greeting
  ended while it was recording. The `speaking:end` handler and the IDLE guard
  in `jarvis.ts` resumed the wake-word listener anyway: the mic-owner check
  refused it, but the resume command was sent regardless. Both listeners
  heard the next sentence. The wake-word listener sent it at once. STT sent it
  18 s later, which counted as a barge-in, cut off the first answer and asked
  again.
- **B.** In the follow-up window, `voice/wakeWords.py` `_buffer_flusher`
  sends the buffer after 0.8 s with no new text. Google STT takes 1–3 s a
  phrase. The owner paused briefly mid-sentence, so the first phrase's text
  arrived and was sent while the second phrase was still being recognised.
  The second became its own command. The listener already waits for
  in-flight phrases for an unfinished wake command (`_phrase_pending`, PR
  #21), but not for the follow-up buffer.

## 03 Plan and implementation

- **A.**
  - `core/listenSession.ts`: new `resumeWakeWordWhenFree(why, deps)` and
    `sttSessionMaxMs()`.
    - When STT is not recording: resume now.
    - While STT records: don't. Check again when the longest session's time
      is up (`JARVIS_STT_SESSION_MAX_MS`, default 45 s; the owner's session
      took 38 s). A crashed STT session never leaves JARVIS deaf.
    - `stt_result` and `stt_no_speech` resume the wake word when STT is done,
      as before.
  - `jarvis.ts` (protected, owner-approved): the `speaking:end` handler and
    the IDLE guard call it instead of resuming unconditionally.
- **B.** `voice/wakeWords.py` (protected, owner-approved): `_buffer_flusher`
  does not send the follow-up while `_phrase_pending()` (a phrase queued,
  being recognised or waiting its turn). The limit is the existing
  `UNFINISHED_HARD_LIMIT_S` (10 s) past the quiet wait. With nothing pending,
  it is sent after 0.8 s, as before.

## 04 Verification (Linux)

- `tests/sttWakeOverlapTest.ts`: 23 checks.
  - Without the helper: fails (not exported).
  - With the helper but `jarvis.ts` unchanged: 4 fail (both handlers still
    resume unconditionally).
  - After the change: 23 passed. Covered: STT recording, then done; a crashed
    session (resumed at the recheck, or at once when already past); nothing
    recording; the setting; `jarvis.ts` wiring.
- `tests/python/test_wakeword_followup_in_flight.py`: 6 checks.
  - Before: 4 failed. Section 1 reproduces the owner's case with both loops
    running and a slow second phrase: two commands.
  - After: 6 passed. Covered: one command; queued; hard limit; nothing
    pending sent after 0.8 s.
- Existing tests pass:
  - Python: `test_wakeword_unfinished_command` 17/17,
    `test_wakeword_followup` 6/6, `test_wakeword_pause_drops_echo` 37/37,
    `test_wakeword_alone_then_command` 12/12.
  - TypeScript: `duplicateEventsTest`, `listeningRecoveryTest`,
    `speakingWatchdogQueueTest`, `stoppedSpeechTurnTest`,
    `ttsDeliveryLifecycleTest`, `ttsSpeakingLifecycleTest`,
    `voiceQueueAntiDeadlockTest` and `protectedPathsP6Test`.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 295 passed, 0 failed, 9 skipped
  (the usual 9).

## 05 What is left

- The owner's PC: "Jarvis" alone, then a sentence after JARVIS speaks (one
  answer); a follow-up sentence with a short pause in the middle (one
  command).
- `.github/workflows/ci.yml` (protected, owner-approved 2026-12-05): the new
  Python test is a step of the `python-checks` job.

## 06 Owner's PC after PR #36 (2026-12-05 15:10) and a second change

- Test 1 ("Hi Jarvis" during the greeting, then a question):
  - `STT is still listening; the wake word resumes when it is done`
    appeared for both `tts_speaking_end` and `idle_guard`, so the change
    worked.
  - The wake-word listener still heard the question while STT recorded it
    (15:10:55). The idle handler in `jarvis.ts` opened the follow-up window
    (`context_active`), and `wakeWords.py` `_activate_context_capture` turns
    the capture on.
  - Only one answer came, because STT's Google fallback failed on its copy.
    Had it worked, the question would have been answered twice again.
- Change (`jarvis.ts`, same purpose as the approved change):
  - `core/listenSession.ts`: new `sttRecording()`, used by
    `resumeWakeWordWhenFree` too.
  - `jarvis.ts`: the idle handler does not open the follow-up window while
    STT records.
- `tests/sttWakeOverlapTest.ts`, section 7: 6 more checks.
  - Before the change, 2 failed.
  - After it, all 29 passed.
- Full CI (Linux, `tests/runAll.ts --ci`): 295 passed, 0 failed, 9 skipped.
  Typecheck clean.
- Test 2 (a follow-up sentence with a pause) was not tried on the PC yet.
