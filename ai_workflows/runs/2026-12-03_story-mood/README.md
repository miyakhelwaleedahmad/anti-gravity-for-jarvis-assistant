# 2026-12-03 — Stories ignore the owner's mood and situation

> Owner request 2026-12-01: stories should follow "my mood … according to the
> situation". Step 3 of 3. Step 1 (length) was PR #22; step 2 (remembered
> likes and dislikes) was PR #23. Short-form record.

## 01 Intake

"I'm sad, tell me a story", "I can't sleep, tell me a story" and "tell me a
story for my kids" get the same kind of story as "tell me a story".

## 02 Diagnosis

- The planner already sends the recent conversation (`trimmedHistory` in
  `core/orchestrator.ts` `planPhase`), so the model can see earlier words.
  But nothing tells it to fit a story to the owner's mood or situation.
- The story instruction (`core/creativeRequest.ts`) carries the length and
  the saved preferences only.

## 03 Plan (no protected file)

- `core/creativeRequest.ts`: find mood and situation cues in the request, or
  in the owner's last few messages of the past 20 minutes (read from
  `memoryManager.getShortTerm`, read only). Add one line to the instruction
  saying how to fit the story.
  | Cue | How the story fits |
  |---|---|
  | sad or low | gentle, with a hopeful ending |
  | stressed | calm and reassuring |
  | tired, can't sleep, bedtime | soothing, no cliffhanger |
  | bored | lively, with a twist |
  | happy | upbeat |
  | frustrated | light and funny |
  | for children | child-friendly, nothing frightening |
  | driving | easy to follow by ear |

  A negated cue ("I'm not sad") is ignored.
- A mood is temporary: it is never saved to memory or the vault.
- `tests/storyMoodTest.ts`: fails on today's code first.

## 04 Implementation

- `core/creativeRequest.ts`: `moodOf(input, recent, now)` finds mood and
  situation cues: in the request itself, or else in the owner's latest message
  with a cue from the last 20 minutes. Only the owner's words count, never
  JARVIS's. A cue in the request wins over an earlier one.
  - A cue must be about the owner ("I'm sad", "I had a bad day", "I'm
    driving"), not the story ("a sad story", "a story about driving
    lessons").
  - A cue after "not", "never", "no longer" or "don't" is ignored.
  - `creativeLength()` adds one line to the instruction: "The owner's mood or
    situation: … (they said "…")."
- Nothing is saved: `moodOf` reads `memoryManager.getShortTerm(8)` and writes
  nothing.

## 05 Verification

- `tests/storyMoodTest.ts`: 29 checks.
  - Written first: 22 of the first 24 failed on today's code. The 2 that
    passed ("not a story", "nothing saved") already hold.
  - Two loose cues were then found: "a story about driving lessons" and "a
    dog in the car" counted as driving. They were added as failing checks
    (2 failed), then fixed.
  - It now passes 29/29.
- `storyLengthTest` 27/27, `memoryIntelligenceTest` 109/109,
  `creativeRequestToolsTest` 21/21. The typecheck is clean.
- Full CI (Linux): 284 passed, 0 failed, 9 skipped (they need Windows, Redis or a live API).
