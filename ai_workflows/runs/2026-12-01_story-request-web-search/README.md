# 2026-12-01 — "Tell me a story about the moon" was answered with a web search

> Owner request 2026-12-01: "now if you can work on a secound problem and
> that it cnat affect the commit so then work on it" (problem 3 of the
> 2026-11-30 log review). Worked in a separate worktree from `main`.
> Short-form record.

## 01 Intake

Owner's PC, 2026-11-30 20:02–20:03 local:

```
[Orchestrator] Processing input [voice]: "tell me a story about the moon"
[ModelRouter] gemini failed (...); answered by the fallback "openai".
[Orchestrator] 🔧 LLM requested tools: web_search
[TaskGraph]   ✅ Node "task_1_web_search" done (2096ms)
🤖 JARVIS: Sir, as the evening sky clears and temperatures drop to 37 degrees,
the moon quietly watches over Washington, DC, shining down through the partly
cloudy night.
```

A story was asked for; JARVIS searched the web and read out night-time
weather for the place of an earlier question.

## 02 Diagnosis

- `core/planningToolSelection.ts` `selectPlanningToolNames()` offers the
  planner tools by words in the request. "tell me a story about the moon"
  matches none, so the default set is offered: `list_capabilities`,
  `web_search`, `get_system_info`. The model called `web_search`; the
  synthesis turned the search result into the reply.
- "write a poem …" is worse: "write" offers the file tools, and "rain" in
  "a poem about rain" offers `get_weather`.
- Not protected: `core/planningToolSelection.ts` is not in
  `_config/RUNTIME_PROTECTED_FILES.md`.

## 02b Reproduction

`tests/creativeRequestToolsTest.ts`, written before the change: 3 passed,
6 failed (default set or file/weather tools offered; end to end, the search
result "partly cloudy, 37 degrees" was spoken instead of the story).

## 03 Patch plan

In `selectPlanningToolNames()`, first: a request to tell, write, make,
compose, create, sing, recite, give or read a story, poem, joke, riddle,
song, limerick, haiku, tale, fable or rhyme is offered no tools, unless it
also names something a tool does (a file, saving, a search, the web, a site,
an app, email, the clipboard). The model then answers in text. Nothing else
changes.

## 04 Implementation

- `core/planningToolSelection.ts`: `CREATIVE_REQUEST`, `CREATIVE_NEEDS_TOOL`
  and the early `return []`.
- `tests/fixtures/route-golden.json`: re-recorded (`--record`) for this
  intended change; exactly two entries changed, "write a poem about the sea"
  and "tell me a joke", both now `"tools": []`.
- `tests/creativeRequestToolsTest.ts` added; listed in
  `tests/boundary-doubles.json` (it uses `installFakeTts`).

Not changed: spoken replies stay capped at `SPOKEN_MAX_SENTENCES` (3), with
the rest printed to the console (owner, 2026-10-28), so a ten-sentence story
is spoken in part.

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 3 passed, 6 failed |
| Pass-after | 9 passed, 0 failed |
| Related tests | every test that uses the tool selection passes: routeGoldenTest 441/441 after the re-record, plannerDesktopToolSelectionTest, capabilityA5eTest 51/51, closeByNameTest 88/88, routingA3Test 89/89, jarvisChromeTest 130/130 and 12 more |
| First full CI | 278 passed, 1 failed: boundaryDoublesTest (new test not listed); entry added, 57/57 |
| Typecheck | clean |

## 07 Closure

Status: implemented and Linux-verified. PC check: "Jarvis, tell me a story
about the moon" is answered with a story, no web search in the log.
05b review: no separate review session.

## 06 Review finding (PR #19, Graphify bot, 2026-12-01)

"Creative requests can suppress tools needed for a second action"
(`planningToolSelection.ts`). Verified: "tell me a joke and then close
notepad", "tell me a story and what is the weather in london" and "write a
poem and take a screenshot" were each offered no tools.

- Reproduction: `tests/creativeRequestToolsTest.ts` checks 6, added before
  the change, with the bot's own examples (close chrome, run the tests):
  11 passed, 5 failed.
- Fix: the request is split at "and", "then", "also", "after that",
  "plus", commas and semicolons; the creative parts are dropped and the rest
  picks its tools as usual, without the default set (so "a story about salt
  and pepper" still gets none).
- After: 16 passed, 0 failed. routeGoldenTest 441/441 (no fixture change),
  plannerDesktopToolSelectionTest, capabilityA5eTest 51/51, closeByNameTest
  88/88, routingA3Test 89/89, boundaryDoublesTest 57/57. Typecheck clean.
- Full CI (Linux) with this fix: 280 passed, 0 failed, 9 skipped. The two
  checks with the bot's examples were added after that run; the test alone:
  16 passed, 0 failed.

## 06c Second review finding (PR #19, Graphify bot, 2026-12-01)

"A story topic can make the planner offer action tools". Verified:
`CREATIVE_NEEDS_TOOL` matched single words, so "a story about a door that
would not open" got `open_app`, "a poem about google" got `web_search`, and
"kids who play" fell back to the default set with `web_search`.

- Reproduction: `tests/creativeRequestToolsTest.ts` checks 7, added before
  the change: 18 passed, 3 failed.
- Fix: `CREATIVE_NEEDS_TOOL` matches phrases, not topic words: "save / send /
  email / copy / paste / print it", "to / in / into / from / on a file,
  folder, document, desktop, clipboard, notepad", a file name with an
  extension, "search for / the / online / on / google", "look up", "on / from
  the web, internet, google, youtube", "online".
- After: 21 passed, 0 failed. routeGoldenTest 441/441,
  plannerDesktopToolSelectionTest, capabilityA5eTest 51/51, closeByNameTest
  88/88, routingA3Test 89/89, boundaryDoublesTest 57/57. Typecheck clean.
- Full CI (Linux) with this fix: 280 passed, 0 failed, 9 skipped.
