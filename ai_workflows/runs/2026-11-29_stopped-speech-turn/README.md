# 2026-11-29 — A stopped reply ends the speaking turn

> Owner request 2026-11-29: "now fix the problem that is next". Short-form
> record, filled in stage by stage. Protected file: `bridge/nodeBridge.ts`
> (`_config/RUNTIME_PROTECTED_FILES.md`); the diagnosis and plan are written
> here before the change.

## 01 Intake

Owner's PC logs, 2026-11-29, after a barge-in ("Jarvis" said while JARVIS speaks):

```
[NodeBridge] 🛑 Stop command for TTS received. Clearing pendingTTS queue.
[TTS] Sent speaking_end (queue_empty).
[NodeBridge] speaking_end for replies no longer in flight (tts-1) — ignored.
...
[ConvBus] ⚠️ Speaking timeout (12000ms) — auto-resetting isSpeaking. TTS speaking_end was never received.
[JARVIS] 🔉 TTS Finished — Resuming mic.
```

The same at 18:46 with `Speaking timeout (40300ms)`: from 18:46:58 to 18:47:18
the wake word stayed paused (`Received pause command` … `Received resume
command`), so JARVIS could not hear its name for 20 s after the barge-in.

## 02 Diagnosis

- `bridge/nodeBridge.ts` `sendToRole('tts', stop)` clears the replies in
  flight (`_inFlight.clear()`) but does not end the speaking turn.
- tts.py then reports `speaking_end` with the stopped reply's id. That id is
  no longer in flight, so `handleSpeakingLifecycleSignal` ignores the message
  ("no longer in flight — ignored") and `closeSpeakingTurn()` never runs.
- `conversationBus` stays "speaking" until its guard timer (12 s, or the
  allowance for the queued speech, 40 s here). Only then does `speaking:end`
  fire, which resumes the wake word (`jarvis.ts`) and drains the voice queue.

The "ignored" rule is right for a late `speaking_end` of an old reply while a
newer reply is in flight (that must not close the newer reply's turn). It is
wrong when the reply was stopped and nothing newer is in flight.

## 02b Reproduction

`tests/stoppedSpeechTurnTest.ts`, written before the change.

## 03 Patch plan

- On stop, remember the ids that were in flight (`_stoppedIds`).
- On `speaking_end` whose ids are all stopped ones, with nothing else in
  flight: close the speaking turn (as for a normal end). The stopped ids are
  forgotten.
- Unchanged: a late `speaking_end` of an old reply while a newer reply is in
  flight is still ignored; the stop itself still records "cancelled" and
  calls `noteSpeechFinished()`.

## 04 Implementation

`bridge/nodeBridge.ts`: the stop path records the ids it clears in
`_stoppedIds` (at most 32 kept); `handleSpeakingLifecycleSignal` ends the turn
(`closeSpeakingTurn`) for a `speaking_end` whose ids are all stopped ones when
nothing else is in flight, and logs `speaking_end for stopped reply (…) —
speaking turn ends.` Other ids are still ignored as before.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before (`tests/stoppedSpeechTurnTest.ts`) | 4 passed, 2 failed: the bus stayed "speaking", `speaking:end` did not fire; the log line matched the PC's (`… no longer in flight (tts-1) — ignored.`) |
| Pass-after | 6 passed, 0 failed |
| Related tests | ttsSpeakingLifecycleTest 8/8, speakingWatchdogQueueTest 16/16, ttsRetryWatchdogTest 14/14, speechTimingUrlsTest 32/32, boundaryDoublesTest 54/54 |
| Typecheck | clean |
| Full CI (Linux) | 269 passed, 0 failed, 9 skipped |

On the PC: to check by voice — say "Jarvis" while JARVIS speaks (for
example during "JARVIS version 2 is online"); the console should show
`speaking_end for stopped reply … — speaking turn ends.` and no
`Speaking timeout … speaking_end was never received`.

## 07 Closure

Status: implemented and Linux-verified; PC check pending. 05b review: no
separate review session.
