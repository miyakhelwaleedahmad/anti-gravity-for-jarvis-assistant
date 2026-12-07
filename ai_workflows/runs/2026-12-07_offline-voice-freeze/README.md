# 2026-12-07 — An offline voice that froze is skipped for a while

> **Owner's PC, 2026-12-07 18:28.** edge-tts timed out twice on one phrase
> (the internet had dropped a minute before: `git pull` could not resolve
> github.com). The offline voice pyttsx3 then hung for its full 20 s, and the
> Windows voice spoke after that. The mic was off for 85 s.
>
> **Plan approved by the owner** (2026-12-07). `voice/tts.py` is protected
> and was changed with that approval.

## 01 Root cause

- Each phrase tries edge-tts (5 s, then 4 s), then pyttsx3 (20 s), then the
  Windows voice (20 s; a new PowerShell per phrase).
- After pyttsx3 hit its limit, the next phrase started a new pyttsx3 (12.8 s
  to start on the PC), which could hang again: up to 20 s more per phrase.
  edge-tts has a 10-minute skip after failing (BUG-5); the offline voices had
  none.
- No log showed how long an offline voice takes, so its 20 s limit could not
  be shortened safely.
- Why pyttsx3 hung is not known: it cannot be reproduced on Linux, and it
  worked on the PC on 30 November and 4 December.

## 02 The change

1. An offline voice that **froze** (pyttsx3 not finishing or not starting
   within its limit; the Windows voice's PowerShell timing out) is skipped
   for `JARVIS_TTS_OFFLINE_SKIP_S` (default 600; 0 = off). The next voice
   speaks straight away. Log:
   `Offline voice pyttsx3 froze (took longer than 20s; …); it is skipped for 10 min.`
2. After the skip it is tried again; an answer from it ends the skip. A quick
   failure (an error) is not a freeze and does not start the skip.
3. Each offline voice's time is logged:
   `Offline voice windows-sapi wrote 96 characters in 3.4s.`

Unchanged: edge-tts and its limits, the voice order, the 20 s limit, Gemini
TTS, the mic handling. If every voice is failing or skipped, nothing speaks
(the reply is still on screen), as before when no voice wrote audio.

## 03 Verification (Linux)

- New `tests/python/test_tts_offline_freeze.py` (stand-in voices and
  PowerShell; no speech, no network): 5 passed, 4 failed before the change;
  9 passed after. Added to the CI workflow.
- Deliberate-bug checks, each caught: the skip not checked (3 fail); the
  Windows voice timing out not a freeze (1); any failure a freeze (1); the
  setting 0 ignored (1); no timing line (1).
- Existing TTS tests pass: `test_tts_edge_skip` (8), `test_tts_fallback` (20),
  `test_tts_retry_delay` (12), `test_tts_first_phrase` (8),
  `test_tts_long_text` (13), `test_tts_audio_device` (11).
  `test_tts_windows_voice` runs only on Windows (CI job).
- Full CI suite: 304 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 04 What is left

- **The first freeze still costs the full 20 s** (and edge-tts's 9 s
  before it). Today's slow phrase would have been as slow.
- **The owner's goals for later** (2026-12-07):
  - detect a failed voice quickly;
  - avoid waiting unnecessarily;
  - switch to the next working voice automatically;
  - keep the microphone available whenever possible;
  - never repeatedly try a voice that has already frozen (done here for the
    offline voices, for 10 minutes).
- **Next step for the first failure:** collect the new timing lines from the
  PC for a few days, then set the offline limits from real numbers. Other
  options to weigh then: keep the Windows voice's PowerShell warm (it starts
  a new one per phrase), and start the offline voice while edge-tts retries.
- Not checked on the PC.
