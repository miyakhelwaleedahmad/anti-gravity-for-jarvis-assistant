# 2026-12-07 — A research command at the start is not part of the question

> **Owner's PC, 2026-12-07 18:27.** "Jarvis, research the best tool for
> taking notes" was answered with note apps for researchers (Flexnote,
> Zotero, Amanote).
>
> **Plan approved by the owner** (2026-12-07): remove research command words
> only at the beginning of the request; keep "research" when it is part of
> the question. `core/agents/behaviors/research.ts` is protected (under
> `core/agents/`) and was changed with that approval.

## 01 Root cause

The whole sentence, command word included, is the Research Agent's question.
The search words come from `keywords()` (`core/agents/behaviors/common.ts`),
which drops filler such as "find", "the", "best", "search", but not
"research". So the web search was "research tool taking notes", and the
final answer was asked for "research the best tool for taking notes".

## 02 The change

`researchQuestion()` removes a research command at the start: "research",
"research on/about/into", "please research", "do (some) research
on/about/into". It is applied in two places:

- where the Research Agent reads the request (the plan, the final answer,
  and the question its sub-agents get);
- where sub-agent work reads the request (`questionOf`). This is needed: when
  the Research Agent does a part itself instead of starting a sub-agent, that
  part reads the original request. A first, smaller version without it failed
  the test (the search still had "research"), so it was put back.

Unchanged: "research" inside the question ("best research tools",
"researchers"), a request that is only the command, the router
(`core/agentRouting.ts`), `keywords()`, and the GitHub rule from PR #47.

## 03 Verification (Linux)

- New `tests/researchCommandWordTest.ts` (stand-in model and web search):
  1 passed, 3 failed before the change; 6 passed after. Its end-to-end check
  gave the PC's exact search before the fix: "research tool taking notes".
- Deliberate-bug checks, each caught: not anchored at the start; the Research
  Agent's question not cleaned; sub-agent work not cleaned; no guard for a
  bare command; "research on/about/into" not covered.
- Related tests pass: `researchCodeQuestionTest` (7), `researchQuestionFitTest`
  (17), `recursiveResearchExampleTest` (32), `agentSpecialistsTest` (31),
  `jarvisAgentIntegrationTest` (50), `routeGoldenTest` (441).
- Typecheck clean; full CI suite: 305 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 04 What is left

- Not checked on the PC: "Jarvis, research the best tool for taking notes"
  should give general note apps.
- Other command words ("look up", "find out about") are not removed; none was
  seen causing a problem.
