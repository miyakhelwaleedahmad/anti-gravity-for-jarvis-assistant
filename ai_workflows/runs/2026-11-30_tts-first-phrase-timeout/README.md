# 2026-11-30 — The greeting's edge-tts synthesis times out at start

> Owner request 2026-11-30: "if this problem is don move to next problem".
> Short-form record, filled in stage by stage. `voice/tts.py` is protected
> (`_config/RUNTIME_PROTECTED_FILES.md`); no change is made before the
> diagnosis below is complete.

## 01 Intake

Owner's PC, 2026-11-30, `pnpm start` runs (the greeting "JARVIS version 2 is
online, sir." is the first phrase of each run):

| Run | edge-tts attempt 1 (5 s) | attempt 2 (4 s) | Spoken by |
|---|---|---|---|
| 08:39 | timeout | OK | edge-tts |
| 08:40 | OK | — | edge-tts |
| 09:40 | timeout | timeout | pyttsx3 (offline), about 12 s after the greeting was queued |

Later phrases in the same runs ("tell me about Pakistan") were synthesized on
attempt 1.

## 02 Diagnosis (so far)

- `voice/tts.py` `_synthesize_with_retry()`: each attempt is a new
  `edge_tts.Communicate(...).save()` (a new connection to Microsoft's speech
  service), limited to `JARVIS_TTS_EDGE_TIMEOUT` (5 s), then
  `JARVIS_TTS_EDGE_RETRY_TIMEOUT` (4 s). A timed-out attempt is cancelled and
  the retry starts again from nothing.
- In the 09:40 run both attempts (09:40:02–09:40:12) overlapped the Whisper
  import (finished about 09:40:13); in the 08:40 run the greeting succeeded
  while Whisper and PyTorch were both loading. So load on the PC alone does not
  explain it.
- Measured on the owner's PC with JARVIS closed, three syntheses of the
  greeting in a row, each a new connection: `seconds: [3.7, 1.7, 2.4]`. The
  first is close to the 5 s limit on a quiet PC; at start, with the other
  services loading, it goes over. The retry starts from nothing with 4 s.
  Later phrases fit the limits.

## 02b Reproduction

`tests/python/test_tts_first_phrase.py`, written before the change (stand-in
edge-tts with set delays). On the old code: 4 passed, 3 failed, then an error
(no `TTS_EDGE_FIRST_TIMEOUT`): the first phrase was cancelled at the normal
limit and started again.

## 03 Patch plan

- The first edge-tts phrase of a run (attempt 1 of the first synthesis) is not
  cancelled at `JARVIS_TTS_EDGE_TIMEOUT`: tts.py sends `speaking_delay`
  (reason `synthesis_first_phrase`, extra = the remaining time) and waits up to
  `JARVIS_TTS_EDGE_FIRST_TIMEOUT` (default 10 s) in total. After that, the
  retry and the offline voice work as before.
- Every later phrase keeps 5 s and 4 s. A first-phrase limit not above the
  normal limit turns the extra wait off.
- NodeBridge already accepts `speaking_delay` with any reason and extends its
  speaking watchdog by `extra_ms`.

## 04 Implementation

`voice/tts.py`: `TTS_EDGE_FIRST_TIMEOUT`; `TTSEngine._edge_first_phrase`; in
`_synthesize_with_retry()` attempt 1 of the first phrase waits on past the
normal limit as planned (log line `First phrase: edge-tts still working after
5.0s; waiting up to 10.0s in total.`).
`tests/python/test_tts_first_phrase.py` added and listed in CI
(python-checks). `tests/python/test_tts_retry_delay.py` now sets
`JARVIS_TTS_EDGE_FIRST_TIMEOUT` to its normal limit, so it keeps testing the
retry alone.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 4 passed, 3 failed, then an error |
| Pass-after | 8 passed, 0 failed |
| Other TTS tests | retry_delay 12/12, fallback 20/20, edge_skip 8/8, audio_device 11/11 |
| `compileall voice` | clean |
| Full CI (Linux) | 271 passed, 0 failed, 9 skipped |

On the PC: the greeting should be spoken by edge-tts, with at most a line
`First phrase: edge-tts still working after 5.0s; waiting up to 10.0s in total.`
instead of `TTS synthesis timeout on attempt 1/2`.

## 07 Closure

Status: implemented and Linux-verified; PC check pending. 05b review: no
separate review session.
