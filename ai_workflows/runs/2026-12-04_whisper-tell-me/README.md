# 2026-12-04 — Whisper heard "tell me a story" as "10 mi story"

> Owner's PC, 2026-12-03 20:24. Short-form record. `core/voiceInput.ts` is
> not a protected file.

## 01 Intake (owner's log)

```
[STT] [STT] Processing audio with duration 00:02.159
[JARVIS] Normalized voice input: "i cant sleep 10 mi story" (raw: "i can't sleep 10 mi story")
[Orchestrator] Processing input [voice]: "i cant sleep 10 mi story"
```

The owner said "I can't sleep, tell me a story" after the wake word alone, so
Whisper (`voice/stt.py`) transcribed it.

## 02 Diagnosis

- A story is recognised by a verb before the noun (`CREATIVE_REQUEST` in
  `core/planningToolSelection.ts`: tell, write, make …). With "tell" heard as
  "10", the request was not a story.
- That cost the story rules (`core/creativeRequest.ts`):
  - the length;
  - the mood ("can't sleep");
  - the saved preferences;
  - plain spoken sentences;
  - speaking it in full: the reply fell back to the 3-sentence limit.
- Google STT, which hears a command said with the wake word, heard the same
  sentence correctly in three later tests. Only Whisper misheard it, once.

## 03 Plan and implementation

- `core/voiceInput.ts`, `normalizeVoiceInput`: "10" or "ten", then "mi", "me"
  or "ma", is read as "tell me", but only just before a story, joke, poem,
  riddle, tale, limerick, rhyme or song. Up to two words may come between
  ("10 mi short story").
  - "a" is added before a singular noun: "10 mi story" becomes "tell me a
    story".
  - Before a plural noun, "a" is not added: "tell me funny stories".
  - An article already said is kept.
- A distance or a count is left alone: "10 mi away", "10 minutes", "show me
  10 stories".
- Not changed: `voice/stt.py` (protected). Giving Whisper a prompt of common
  commands could make it hear them better. But it can also make it invent the
  prompt's words in silence, and it would need the owner's approval. With one
  case seen, the narrow correction comes first.

## 04 Verification

- `tests/voiceMishearingTest.ts`: 20 checks.
  - With the old code, 10 fail: the text was not corrected, and the request
    was not a story. With the fix, all 20 pass.
  - While writing it, one expectation was changed: a plural noun gets no "a"
    ("tell me funny stories", not "tell me a funny stories").
- Existing tests still pass:
  - `routeGoldenTest` 441/441
  - `routingA3Test` 89/89
  - `voiceYouTubeIntegrationTest` 37/37
  - `storyLengthTest` 27/27
  - `storyMoodTest` 29/29
  - `creativeRequestToolsTest` 21/21
  - `boundaryDoublesTest` 58/58
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`): 288 passed,
  0 failed, 9 skipped (Windows, Redis or a live API). The new test is counted.
- Not yet tested on the owner's PC.

## 05 Limitations

- Only this mishearing is corrected. Others ("tail me", "tell me" heard as
  something else) are not known yet. Each new one seen in a log can be added
  to the same rule, with a test.
