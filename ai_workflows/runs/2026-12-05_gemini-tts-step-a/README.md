# 2026-12-05 — Gemini voice through OpenRouter, Step A (client, chain, listening test)

> Owner's request: a three-level voice, with Gemini 3.8 Flash-Lite TTS, then
> Gemini 3.8 Flash TTS, then the existing voice. Through OpenRouter only.
> Gate 0 (read-only audit) given and approved; the owner kept edge-tts third
> and approved the design. This is Gate 1, Step A: no protected file
> changed, and JARVIS does not speak with Gemini yet.

## 01 Intake: what the owner asked for

- Default order: Flash-Lite → Flash → the offline PC voice. The owner chose
  to keep edge-tts third: Flash-Lite → Flash → edge-tts → offline.
- Two modes: economy (Flash-Lite first) and quality (Flash first). Either
  Gemini model can be turned off, and failover can be turned off.
- Failover per sentence, bounded, with recovery to the preferred model.
- No speech is repeated and no two voices overlap.
- The same voice and style on both Gemini models.
- A listening test in English, Urdu and Pashto.
- Monitoring that stores no keys and no conversation text.

## 02 Audit (Gate 0)

- **Today.**
  - `voice/tts.py` (protected) speaks with edge-tts, then pyttsx3 or Windows
    SAPI.
  - It makes each phrase into a complete file, then plays it with pygame.
    There is one player, a queue, and interruption checks.
  - `bridge/nodeBridge.ts` (protected) `sendTts()` sends each sentence as
    text.
- **Secrets.** `self_healing/selfHealingManager.ts` `voiceServiceEnv()` keeps
  keys away from the Python voice services (SEC-101). So the key stays in
  Node: Node makes the Gemini audio and `tts.py` plays it (approved design).
- **OpenRouter facts.** Read on the owner's PC from OpenRouter's speech model
  API and TTS guide, 2026-12-05, because this session cannot reach
  openrouter.ai.

  | | Flash-Lite | Flash |
  |---|---|---|
  | Model ID | `google/gemini-3.8-flash-lite-tts` | `google/gemini-3.8-flash-tts` |
  | Price | $0.50/M input, $6/M audio tokens | $0.50/M input, $9/M audio tokens |
  | Providers | Google AI Studio, Google Vertex | Google AI Studio, Google Vertex |
  | Formats | `pcm`, `wav` (mp3 refused) | `pcm`, `wav` (mp3 refused) |
  | Voices | the same 30 | the same 30 |
  | Languages | 100+, detected from the text | 130+, detected from the text |

  - Both accept `instructions`.
  - The request is `POST /api/v1/audio/speech` with `{ model, input, voice,
    instructions, response_format, provider }`. The reply is raw audio
    bytes, with an `X-Generation-Id` header; errors are JSON.
  - Gemini reads `input` word for word, so the style goes in `instructions`.
  - No language list is published for either model, so Urdu and Pashto are
    **not verified**. The listening test is how they get checked.

## 03 Implementation (Step A)

- **`config/ttsConfig.ts`: the settings, read on each call.**
  - `JARVIS_TTS_GEMINI` (default off: it costs money).
  - `JARVIS_TTS_MODE` economy or quality.
  - `JARVIS_TTS_GEMINI_FLASH_LITE` / `_FLASH` turn a model off;
    `JARVIS_TTS_FAILOVER` turns failover off.
  - `JARVIS_TTS_GEMINI_VOICE` (one of the 30; default Charon; an unknown
    name falls back to Charon with a note).
  - `JARVIS_TTS_GEMINI_STYLE`, `JARVIS_TTS_ZDR` (default on),
    `JARVIS_TTS_GEMINI_TIMEOUT_MS` (8000), `JARVIS_TTS_RECOVERY_S` (300).
  - The key comes from `OPENROUTER_API_KEY`, else `JARVIS_JEV_API_KEY`.
  - `describeTtsConfig()` gives the order in one line, never the key.
- **`core/tts/openRouterTts.ts`: one request.**
  - It asks for `wav`. Raw PCM (`audio/pcm`) is wrapped in a 24 kHz mono
    16-bit header.
  - Anything else must be a real RIFF/WAVE file with audio in it, or it is
    `bad_audio`. Sizes left open by a streamed WAV are repaired.
  - Error statuses map to failure types; 401/403 and 402 are account-wide.
  - Each model has its own 429 breaker (`ProviderGuard`).
  - Usage is recorded with `recordUsage` (no text).
  - It never throws, and the key is never in a detail.
- **`core/tts/ttsChain.ts`: per sentence, the primary, then the secondary.**
  - One try each.
  - A failed model is skipped for the recovery interval, then tried again on
    a new sentence.
  - An account error pauses Gemini for the run without trying the other
    model.
  - When both fail, the sentence is handed on (to edge-tts / offline, in
    Step B).
  - `status()`: order, next model, last model, fallback count, failure
    counts. No key, no text.
- **`scripts/ttsProbe.ts`: the listening test.**
  - It makes the same sentence in English, Urdu and Pashto with each model,
    saves the WAV files, and prints the time, length, size and cost (from
    OpenRouter's generation record when available).
- **`.env.example`**: the new settings.

## 04 Verification (Linux)

- `tests/geminiTtsChainTest.ts`: 54 checks. A stand-in OpenRouter server and
  stand-in model answers, so no paid calls.
  - Settings, the request body, audio checks, every error status, the time
    limit, cancel, and the 429 breaker.
  - The chain, against the owner's acceptance points 1–8: primary; fallback;
    both fail; quality mode; a model turned off; recovery both ways; no
    retry loop; account pause; failover off; off; cancel; status.
- **Deliberate bugs.** With the account pause and the skip-after-failure
  removed, 7 checks fail.

  With the RIFF check removed, headerless bytes are still refused ("no data
  chunk"), so no check fails. The refusal holds twice over.
- `scripts/ttsProbe.ts`, run end to end against a stand-in server: it writes
  the WAV files, reports a failure, and adds up the cost. With no key it
  stops before sending anything.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 297 passed, 0 failed, 9 skipped
  (the usual 9).

## 05 What is left

- **The owner's PC.** Run the listening test (costs a little), listen to the
  six files, and report on pronunciation, naturalness, speed, pauses and
  clarity, and whether ZDR works with these providers.
- **Step B (needs the owner's go-ahead after listening).**
  - `bridge/nodeBridge.ts`: make the audio before sending, keep order, cancel
    on stop.
  - `voice/tts.py`: play the audio given; report the voice; edge-tts and
    offline as today when none is given.
  - Tests for no repeated speech, no overlap, and STT and the wake word still
    working.
  - Control Center status.

## 06 Follow-up: the first run on the owner's PC

- **Result.** OpenRouter answered `402 Insufficient credits. This account
  never purchased credits.` for both keys on the PC. No audio was made and
  nothing was charged. The Jev judge works because it uses a free model; the
  Gemini voice models are paid. The owner will add credit later.
- **Found.** The owner's `OPENROUTER_API_KEY` is set in Windows, not in
  `.env`. dotenv never overrides a variable that is already set, so that key
  wins over `.env`.
- **Bug fixed in `scripts/ttsProbe.ts`.**
  - After an account error it stopped only the current model and then sent
    one request for the other model. Reproduced against a stand-in server
    that answers 402: 2 requests. After the fix: 1 request, then it stops.
  - The first line now says whether the key came from `.env` or from outside
    it (for example Windows).
  - When no audio was made because of an account error, it ends with what to
    fix instead of "now listen to the files".
  - A run against a stand-in server that returns audio is unchanged: 6 files,
    cost added up, exit code 0.
- Typecheck clean. Full CI (Linux): 297 passed, 0 failed, 9 skipped (the
  usual 9).
