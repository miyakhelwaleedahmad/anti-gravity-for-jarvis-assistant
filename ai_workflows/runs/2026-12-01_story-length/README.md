# 2026-12-01 — Stories were cut at 3 spoken sentences

> Owner request 2026-12-01: stories "should be according to my niches like my
> mood, how much I want … if I need a full story or a small story", then "yes
> start step one" (step 1 of 3: the length follows the request). Short-form
> record.

## Protected-file approval

`core/orchestrator.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-01, "yes start step one", in answer to the plan
whose step 1 said "This changes the protected file core/orchestrator.ts →
needs your OK … reply 'yes, start step 1'. That also gives your OK to change
core/orchestrator.ts for step 1."

## 01 Intake

Owner's PC, 2026-12-01 21:43: "tell me a story about the moon" was answered
with a long story (title, separators, about 25 sentences, an offer of a
sequel). JARVIS spoke the first three sentences and then "I have printed the
full details to the console, sir." (`SPOKEN_MAX_SENTENCES` = 3, owner's rule
of 2026-10-28 for every reply.)

The owner wants the length to follow what they ask: a full story, a small
story, and so on. Steps 2 (remembered likes and dislikes) and 3 (mood and
situation) follow separately.

## 02 Diagnosis

- `core/orchestrator.ts` `spokenForm()` cuts every spoken reply after
  `SPOKEN_MAX_SENTENCES` (3) and adds `CONSOLE_NOTE`.
- The planner gets no instruction about a story's length, so the model chose
  one (here about 25 sentences, with a title, separators and a sequel offer).

## 02b Reproduction

`tests/storyLengthTest.ts`, written before the change: 1 passed, 10 failed
(no length read from the request; no instruction to the model; a "full
story" spoken for 3 sentences with the console note).

## 03 Patch plan

- `core/creativeRequest.ts` (new): `creativeLength(input)` reads the length
  from a creative request (the same `CREATIVE_REQUEST` as the tool
  selection, now exported): "in N sentences/lines" (1–40) → exactly N,
  spoken up to N+2; short/quick/little/tiny/brief/small/mini, or a joke,
  riddle, limerick, haiku or rhyme → 2–4 sentences, spoken up to 6;
  full/long/complete/whole/entire/detailed/big → a complete story up to about
  25 sentences, spoken up to 30; otherwise medium 5–8, spoken up to 10. Its
  instruction tells the model the length and to write plain sentences to be
  read aloud (no title, headings, lists, separators, emphasis, sequel offer).
- `core/orchestrator.ts`: the request context carries `maxSpoken`;
  `planPhase()` adds the instruction as a system message before the request;
  `spokenForm()` uses `maxSpoken`, else `SPOKEN_MAX_SENTENCES`.
- Every other reply: unchanged (3 sentences, then the console note).

## 04 Implementation

As planned. `tests/storyLengthTest.ts` added; listed in
`tests/boundary-doubles.json` (it uses `installFakeTts`).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 1 passed, 10 failed |
| Pass-after | 11 passed, 0 failed |
| Related tests | creativeRequestToolsTest 21/21, routeGoldenTest 441/441, replyGoldenTest 32/32, spokenTextTest 16/16, browserRefusalSpokenTest 7/7, planningStillWorkingTest 6/6, weatherLlmDownTest 7/7, supersededRequestTest 13/13, registryRepairHonestyTest 34/34, boundaryDoublesTest 58/58 |
| Typecheck | clean |
| Full CI (Linux) | 280 passed, 1 failed: browserObservationTest (below), not touched by this change |

### browserObservationTest in that run

`FAIL: refused: another port on this PC (Could not open tab X: Unexpected
server response: 500)`; 43/43 when run alone. Cause, in the test:
`closedPort = await freePort()` (line 148) gives its port back, and
`startChromium()` then calls `freePort()` again and can be handed the same
number; check 8's "another port on this PC" was then Chrome's own port, so the
connection went to Chrome instead of being refused. Confirmed by forcing
`otherPort = chrome.port` in a copy of the test: the same failure, word for
word. Fix (test only): check 8 uses a port that differs from Chrome's. After:
43/43.

## 06 Review findings on PR #22 (Graphify)

1. **A length word in the subject set the length: real, fixed.** "a story
   about a little girl" was short, "a poem about a big storm" full.
   Reproduced: 4 new checks (1b: little girl, big storm, long journey,
   small town) failed on 3548bd7. A length word now counts only when it is
   said of the story: next to the noun with at most two words between
   ("a short funny story", "a long bedtime story"), "a long one", or
   "keep/make it short". The 5 checks in 1c keep those working. All 20
   checks pass; creativeRequestToolsTest 21/21.
2. **"in 10 sentences" can speak 12: kept, by design.** The spoken count
   splits at every ". ", so "Mr. Moon" counts as two sentences. Check 6: a
   10-sentence answer with "Mr." in it. With the suggested `maxSpoken =
   asked` it fails (9 of the 10 sentences spoken, then the console note: the story
   loses its end, the problem this run fixes); with `asked + 2` all 10 are
   spoken. A comment at the line says why. Replied on the review thread.
3. **Some number words were not counts: real, fixed.** "thirteen",
   "seventeen", "forty" fell back to a medium story, and "twenty five" was
   read as 5. Reproduced: 5 of 6 new checks (1a) failed on a416bd5. Every
   count from 1 to 40 is now read, in digits or words, including
   "twenty-five", which normalizeVoiceInput turns into "twentyfive". Over
   40 ("forty one", "50") stays a medium story, as before. 27/27 checks
   pass; creativeRequestToolsTest 21/21.
