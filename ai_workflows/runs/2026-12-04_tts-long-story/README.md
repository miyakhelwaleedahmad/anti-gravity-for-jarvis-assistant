# 2026-12-04 — A long story was read by the offline voice

> Owner's PC, 2026-12-04 09:33:49–09:34:50. Short-form record.

## Protected-file approval

`voice/tts.py` is listed in `_config/RUNTIME_PROTECTED_FILES.md`. Owner
approval: 2026-12-04, "fix that issue", in answer to "This needs your
approval. The fix is in `voice/tts.py`, which is a protected file."

## 01 Intake (owner's log)

```
[TTS] Speaking: A small night train moved slowly along a quiet line, …
[TTS] TTS synthesis timeout on attempt 1/2 (5.0s). Retrying...
[TTS] TTS synthesis timeout on attempt 2/2 (4.0s). Giving up.
[TTS] edge-tts gave no audio; trying the offline voice pyttsx3.
```

The bedtime story ("I can't sleep, tell me a story") had 6 sentences, about
650 characters. edge-tts did not finish within 5 s or 4 s, so the story was
read by the offline voice. Speech ended about a minute later.

## 02 Diagnosis

- An edge-tts attempt has a fixed limit: 5 s (`JARVIS_TTS_EDGE_TIMEOUT`), and
  4 s on the retry. It is the same for one short sentence and a whole story.
- edge-tts returns the audio for the whole text at once. Short phrases took
  1.7–2.4 s on the PC (2026-11-30 record); a long text takes longer.
- How long the story needed was not measured: the log gave only the limit.

## 03 Plan

- A long text gets more time. At the normal limit the attempt is not
  cancelled (the same way as the first phrase of a run, 2026-11-30). JARVIS
  is told the speech needs the extra time (`speaking_delay`,
  `synthesis_long_text`), and the attempt runs on.
- An attempt's limit is the normal limit + `JARVIS_TTS_EDGE_S_PER_100_CHARS`
  (default 2 s) for every 100 characters beyond
  `JARVIS_TTS_EDGE_LONG_FROM_CHARS` (default 150), at most
  `JARVIS_TTS_EDGE_LONG_MAX` (default 30 s) in total. The 650-character story
  gets 15 s on the first attempt.
- The retry gets the same extra time.
- Short replies keep 5 s and 4 s.
- The first phrase of a run takes the longer of its own limit and this one.
- The success log gives the time taken and the limit
  (`Synthesis OK on attempt 1 in 6.3s (limit 15.0s)`), so the setting can be
  tuned from the owner's logs.
- The defaults are an estimate, not a measurement.
- Files: `voice/tts.py`, `.env.example`, `.github/workflows/ci.yml`.
- Test: `tests/python/test_tts_long_text.py`.

## 04 Implementation

- `voice/tts.py`:
  - the three settings;
  - `_long_text_limit(text, base)`;
  - in `_synthesize_with_retry`, the extension at the normal limit is the
    longer of the long-text and first-phrase limits;
  - the success and timeout lines give seconds to one decimal place.
- The JARVIS side needs no change. `speaking_delay` already extends the
  SPEAKING watchdog (`noteSpeechDelayed`, up to 30 s a message).

## 05 Verification

- `tests/python/test_tts_long_text.py`: 13 checks.
  - With the old code, 8 fail: the 350-character text timed out at the
    normal limit and was retried, and no extra time or timing was logged.
  - With the fix, all 13 pass.
- Other TTS tests still pass:
  - `test_tts_first_phrase` 8/8
  - `test_tts_retry_delay` 12/12
  - `test_tts_fallback` 20/20
  - `test_tts_edge_skip` 8/8
  - `test_tts_audio_device` 11/11
  - `test_tts_pkg_resources_warning` 3/3
  - `test_tts_windows_voice` skips on Linux (Windows CI job).
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`): 285 passed,
  0 failed, 9 skipped (Windows, Redis or a live API).
- Owner's PC, 2026-12-04 12:20: a 775-character story. `Long text (775
  characters): edge-tts still working after 5.0s; waiting up to 17.5s in
  total.`, then `Synthesis OK on attempt 1 in 6.6s (limit 17.5s).` It was
  spoken in the normal voice; before the fix it would have timed out at 5 s.

## 06 Limitations

- A long story still waits for its whole audio before it starts: up to 30 s
  of silence for the longest. Speaking it sentence by sentence would start
  sooner, but changes playback and interruption; not done here.
- When edge-tts hangs rather than failing, a long text now waits longer
  before the offline voice: the 650-character story up to 15 s, then 14 s
  on the retry. A refusal (HTTP 403) or a connection error still fails at
  once.
