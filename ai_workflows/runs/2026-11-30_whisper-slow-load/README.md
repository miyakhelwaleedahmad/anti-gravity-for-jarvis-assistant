# 2026-11-30 — Whisper loads slowly at start

> Owner request 2026-11-30: "fix the wisper slow loading problem". Short-form
> record, filled in stage by stage.

## 01 Intake

Owner's PC, 2026-11-30, third `pnpm start` of the morning:

```
[STT] [STT] Starting STT module...                      (08:40:55)
[STT] [STT] faster_whisper imported in 49.2s
[STT] [STT] Whisper model loaded on cpu (int8) in 4.2s
[STT] Background init complete in 53.7s
```

Earlier readings of the same import on this PC: 123 s (BUG-17), 119 s, and
14.8 s on a second start.

## 02 Diagnosis (so far)

- What the owner notices is limited already: a command spoken while Whisper
  loads waits at most `STT_MODEL_WAIT_S` (5 s), then Google STT transcribes it
  (`voice/stt.py` `_transcribe_while_loading`, BUG-17). In this run, Whisper
  finished about when the 5 s ran out, so Whisper answered.
- Import structure (faster-whisper 1.2.1, measured here with
  `python -X importtime -c "import faster_whisper"`): `faster_whisper.audio`
  imports PyAV (`av`, about 130 MB with its FFmpeg libraries) at the top of the
  module, and it accounts for about 65% of the import time here (110 ms of
  169 ms; `av` alone 54 ms). `av` is used only by `decode_audio()`, which
  `transcribe()` calls only when the audio is a file path or a stream.
  `voice/stt.py` passes a NumPy array (OPT-STT-4), except in a file-path
  fallback. `onnxruntime` is not imported at import time.
- At the same moment, `memory/vectorMemory.py` loads `sentence_transformers`
  (and with it PyTorch) in the background, and TTS, wake word and vision
  start, all reading from the W: drive.
- Measured on the owner's PC with JARVIS closed (one run):
  `av 0.3 ctranslate2 9.1 rest 0.1 total 9.5` (seconds). On its own the
  import takes 9.5 s; during `pnpm start` it took 49.2 s. So about 40 s comes
  from loading at the same time as the other services. Skipping PyAV would
  save 0.3 s: not done.
- The largest load running at the same time is `memory/vectorMemory.py`
  (sentence-transformers and PyTorch). Its model was still loading when the
  owner stopped JARVIS, 53 s after the start.

Protected file: `memory/vectorMemory.py` (`_config/RUNTIME_PROTECTED_FILES.md`).
The owner's request above is the approval; diagnosis and plan are written
here before the change.

## 02b Reproduction

`tests/python/test_vector_background_load.py`, written before the change,
with a stand-in kernel32 and a stand-in sentence-transformers. On the old code:
9 passed, 4 failed (no background-mode call at all).

## 03 Patch plan

- On Windows, `vectorMemory.py` enters background processing mode
  (`SetPriorityClass(GetCurrentProcess(), PROCESS_MODE_BACKGROUND_BEGIN)`)
  just before it loads the embedding model, and leaves it
  (`PROCESS_MODE_BACKGROUND_END`) as soon as the load ends, also when it fails.
- Source checked: Microsoft's SetPriorityClass page (MicrosoftDocs/sdk-api,
  `nf-processthreadsapi-setpriorityclass.md`): BEGIN `0x00100000` "lowers the
  resource scheduling priorities of the process (and its threads)", END
  `0x00200000` restores them; both only for the current process; nonzero
  return on success. The page says processes doing background disk work
  should use these values rather than the `*_PRIORITY_CLASS` ones.
- Whole process, not one thread: the page warns of priority inversion when a
  background thread shares locks with normal threads, and every thread in a
  Python process shares the GIL.
- If Windows refuses BEGIN, the model loads as before and no END is sent.
  Not Windows, or `JARVIS_VECTOR_BACKGROUND_LOAD=false`: nothing changes.
- Effect: the vector service may take longer to become ready. Until then,
  memory search runs without the vector search, as it already does in the
  first minute ("Vector DB failed, semantic search bypassed").
- The supervisor restarts the service only when its process exits, so slower
  answers while loading do not cause a restart.

## 04 Implementation

`memory/vectorMemory.py`: `_set_background_mode()` (typed `kernel32` calls,
`HANDLE` and `DWORD`), used around the model load in
`_load_model_in_background()`; log lines
`Windows background mode on while the model loads` and
`Windows background mode off after N s`.
`tests/python/test_vector_background_load.py` added and listed in
`.github/workflows/ci.yml` (python-checks).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 9 passed, 4 failed |
| Pass-after | 13 passed, 0 failed |
| Other vector tests | service_startup 23/23, persistence 23/23, access 33/33, logs 5/5 |
| `compileall` | clean |
| Typecheck | clean |
| Full CI (Linux) | 269 passed, 0 failed, 9 skipped |

Not verified yet: the owner's PC. On the PC, `pnpm start` should log
`Windows background mode on while the model loads`, then `faster_whisper
imported in N s` with N well below 49 s, and `Windows background mode off
after N s` once the vector model has loaded.

## 07 Closure

Status: implemented and Linux-verified; PC check pending. 05b review: no
separate review session.
</content>
</invoke>
