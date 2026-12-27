# 2026-12-27: When no model answers

> Protected files changed: `core/orchestrator.ts` and `bridge/groqProvider.ts`; the owner saw the exact lines and approved
> them on 2026-12-27.

## 01 Diagnosis (the owner's log, 2026-12-27, 09:24 to 09:29)

- `gemini-3.5-flash` answered 503 "high demand" to every request; `gemini-3.5-flash-lite` answered in the same minutes.
  After a 503 JARVIS asked the busy model again, three times. Only after a 429 did it try the fast one.
- The backup answered 402: its credit is used up.
- "What should you improve" and "what is my blood group" then ended in "I'm experiencing difficulty", though JARVIS knows
  both without a model. The rule-based fallback knew only weather, search and status.
- A specialist's second request got a 400: "Function call is missing a thought_signature". Gemini 3 sends a signature in
  `extra_content` with a tool call and wants it back; JARVIS dropped it.

## 03 Change

- `bridge/groqProvider.ts`: after two server errors the last try asks the fast model (never when an exact model is asked
  for); a tool call keeps its `extra_content`. `bridge/openaiProvider.ts` does not send it to the backup.
- `core/offlinePlan.ts` (new), asked by `core/orchestrator.ts` only after every model failed: facts about the owner, what
  to improve, what is in front, what was asked today, the switch for speaking first, and saving one plain fact, which
  still needs the owner's yes. Everything else still says that no model answers.
- `core/toolNameLists.ts`: the sentence of `improvements` and `speak_first` is said as it is, without a second model call.

## 05 Verification

| Check | Result |
|---|---|
| `tests/noModelAnswersTest.ts` (new) | 30 checks pass; 8 fail without the protected lines |
| First CI run (Windows) | 375 pass, 1 fails: `boundaryDoublesTest`, because the new test was not in `tests/boundary-doubles.json`. Only the related tests had been run before the push. The entry is added |
| The owner's PC | **not run yet** |

## Known limits

- Only the shapes of a question listed in `core/offlinePlan.ts`, in English.
- Whether Gemini takes the signature back is tested with a stand-in, not with Google's service.
- Without credit the backup still does not answer.
