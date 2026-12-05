# 2026-12-05 — Gemini voice through OpenRouter, Step B (JARVIS speaks with it, off by default)

> The owner's go-ahead (2026-12-05), while waiting to add OpenRouter credit:
> "Step B, switched off". The design was approved at Gate 0: Node makes the
> audio (the key stays out of Python, SEC-101), and `voice/tts.py` plays it.
> Both protected files were named in that approval. Gemini stays off until
> the owner has listened (`scripts/ttsProbe.ts`) and sets
> `JARVIS_TTS_GEMINI=on`.

## 01 What changes for the owner

- With `JARVIS_TTS_GEMINI` off (the default), nothing changes: the reply is
  sent as text and tts.py speaks it with edge-tts, then the offline voice.
- With it on, each sentence is spoken by Gemini Flash-Lite. If Flash-Lite
  fails, Gemini Flash speaks it; if both fail, edge-tts or the offline voice
  speaks it as today. Quality mode puts Flash first.
- The health report says which voice spoke the last reply and, when Gemini
  is on, the mode, the next model, how many each model voiced, the average
  time, the last failure and the number of fallbacks. No key and no text.

## 02 How it works

- **`bridge/nodeBridge.ts` (protected).**
  - `speakToClients` now calls `deliverTts`. With Gemini off and nothing
    waiting for Gemini, this is the old `sendTts`, unchanged.
  - With Gemini on, the reply is registered in flight at once, so the
    speaking turn waits for it. Its audio is made with
    `geminiTtsChain.speak()`, one sentence at a time and in order. The
    SPEAKING watchdog is allowed each model's time limit for this.
  - The WAV goes to `%TEMP%\jarvis-gemini-tts\tts-<pid>-<n>.wav`, and the
    message to tts.py carries `audio` and `engine` (`gemini-lite` or
    `gemini-flash`) beside the text.
  - When Gemini makes no audio, the message has only the text, so tts.py
    speaks it as before. Each reply is spoken once, by one voice.
  - Stop: the Gemini request being made is cancelled, so it is not paid for,
    and replies still waiting are dropped. The watchdog giving up, or tts.py
    disconnecting, also drops them, and their audio files are removed.
  - At start, Gemini audio files older than 10 minutes are removed.
- **`voice/tts.py` (protected).**
  - A `tts` message may carry `audio`. tts.py plays it instead of making its
    own audio, then removes it, and reports the `engine` in `speaking_end`.
  - It plays and removes only a file in a folder named `jarvis-gemini-tts`,
    named `tts-<digits>-<digits>.wav`, and not a link. Anything else is
    ignored, with a warning, and the text is spoken with edge-tts.
  - Phrases dropped by a stop leave no audio file behind.
- **`core/tts/ttsChain.ts`.** `willTry()` (how many models the next sentence
  would try), the average time and seconds of audio per model,
  `describeTtsStatus()`, and `geminiEngineName()`.
- **`monitoring/healthManager.ts`.** The TTS line adds the Gemini status
  when Gemini is on.
- **`.env.example`.** It says that `on` makes JARVIS speak with Gemini, that
  this costs money, and that a Windows variable of the same name wins.

## 03 Not done

- **Cost per sentence.** OpenRouter's speech reply does not carry the cost,
  and fetching it would be one more request per sentence. The cost is on
  OpenRouter's Activity page, and the listening test reports it.
- **No live call.** The owner's OpenRouter accounts have no credit yet (402
  on 2026-12-05), so Gemini has not spoken on the PC. Urdu and Pashto
  remain **not verified**.

## 04 Verification (Linux)

- **`tests/geminiVoiceHandoffTest.ts` (new, 33 checks).** The real bridge
  and the real tts.py (pygame on the silent driver), with a stand-in
  OpenRouter server and a stand-in edge-tts.
  - Against the code before the change, 15 of its first 32 checks failed:
    edge-tts spoke and Gemini was never asked.
  - After it, all pass:
    1. Flash-Lite speaks, edge-tts is unused, the file is removed, and JARVIS
       is IDLE again.
    2. Two sentences at once: each is asked for and played once, in order,
       with no overlap.
    3. Flash-Lite fails, so Flash speaks.
    4. Both fail, so edge-tts speaks it, once.
    5. A stop during synthesis: the request is cancelled, nothing is played
       or handed on, and no file is left behind.
    6. Gemini off: edge-tts speaks and OpenRouter is not asked.
    7. A file outside the folder is neither played nor removed.
    8. The health report shows the last voice and the Gemini status, with
       no key and no text.
- **Deliberate bugs.**
  - With tts.py's folder and name check removed, check 7 fails twice.
  - With the stop's cancel removed, the reply was still dropped, because the
    in-flight check caught it. But the paid request kept running. A check
    for that was added, and it fails without the cancel.
- `tests/geminiTtsChainTest.ts`: 62 checks (8 new: `willTry`, the status
  line, audio seconds, engine names).
- The existing voice tests pass unchanged:
  - `realTtsHandoffTest`
  - `ttsFallbackHonestyTest`
  - `ttsDeliveryLifecycleTest`
  - `ttsRepeatDeliveryTest`
  - `ttsRetryWatchdogTest`
  - `stopClearsTtsQueueTest`
  - `nodeBridgeSingletonTest`
  - `speakingWatchdogQueueTest`
  - the Python `tests/python/test_tts_*.py`
  - `compileall`
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 298 passed, 0 failed, 9 skipped
  (the usual 9).

## 05 What is left

- **The owner's PC.**
  1. Add OpenRouter credit, then run the listening test.
  2. If the voices are good, set `JARVIS_TTS_GEMINI=on` in `.env` and
     restart JARVIS.
  3. The Windows `OPENROUTER_API_KEY` (an account without credit) wins over
     `.env`, so either add credit to that account or remove that variable
     first.
- Wake word and STT are untouched by this change. On the PC, check that the
  wake word still works while Gemini speaks.

## 06 Follow-up: the voice's own key (owner: "do all the setup")

- **Why.** The owner's PC has `OPENROUTER_API_KEY` set in Windows, for an
  account without credit. dotenv never overrides a variable that is already
  set, so a key in `.env` under that name would never be used.
- **Change.** `config/ttsConfig.ts` reads `JARVIS_TTS_API_KEY` first, then
  `OPENROUTER_API_KEY`, then `JARVIS_JEV_API_KEY`. Windows does not set that
  name, so the key in `.env` is used.
  - The listening test's messages name it.
  - `.env.example` shows it instead of `OPENROUTER_API_KEY`.
- **Checked.**
  - New checks failed first (the key came from `OPENROUTER_API_KEY`), then
    passed. `tests/geminiTtsChainTest.ts`: 65 checks.
  - The name counts as a secret (`looksSecret`), so `voiceServiceEnv()` keeps
    it from the Python voice services. Run once: given `JARVIS_TTS_API_KEY`,
    `JARVIS_TTS_MODE` and `JARVIS_TTS_GEMINI`, only the last two are passed
    on.
  - Typecheck clean. Full CI (Linux): 298 passed, 0 failed, 9 skipped.
- **The owner's setup.**
  1. `JARVIS_TTS_GEMINI=on` in `.env` now. Until there is credit, the first
     reply after each start waits for a 402 (1 to 6 s on the PC on
     2026-12-05). Gemini then pauses for the run, the health line says so,
     and edge-tts speaks as before.
  2. With credit: `JARVIS_TTS_API_KEY=<a key of that account>` in `.env`,
     the listening test, then a JARVIS restart.
