# 2026-12-07 — Which research questions get a GitHub search

> **Found** during the PR #42 work: the word "tool" made any research question
> search GitHub (e.g. "best tools for notes").
>
> **Plan approved by the owner** (2026-12-07), with one change: "library" and
> "framework" count on their own. `core/agents/behaviors/research.ts` is
> protected and was changed with that approval.

## 01 Root cause

`isCodeQuestion()` matched letters anywhere in the question:
`github|repo|project|librar|framework|open source|package|sdk|tool`. So
"weather **repo**rt", "best **tool**s for taking notes", "holiday
**package**" and "best **project** management apps" all got a GitHub search.
The same check filters the model's own research plan, and a GitHub search
that found nothing could answer "I could not find GitHub projects for …".

## 02 The change

1. **Whole words only.** "report" is not "repo"; "projector" is not "project".
2. **On their own:** GitHub, GitLab, repo/repository, open source, SDK, npm,
   PyPI, API, source code, library, framework.
3. **Only with a code word in the same question:** tool, toolkit, package,
   project, plugin. Code words: code, programming, developer, software,
   Python, JavaScript, TypeScript, Node.js, Rust, Java, React, C++, C#, CLI,
   Git, Docker, Linux, DevTools, machine learning, computer vision, face or
   speech recognition, TTS/STT, LLM, JARVIS.

Unchanged: the web search, the JARVIS-fit judge (still only for a code
question about JARVIS), and how the plan is filtered.

Known effect of the owner's choice: "library opening hours" still gets a
GitHub search as well as the web search.

## 03 Verification (Linux)

- New `tests/researchCodeQuestionTest.ts` (no network, no model): 3 passed,
  4 failed before the change; 7 passed after.
- Deliberate-bug checks, each caught: weak words on their own (2 fail); no
  whole-word check (2 fail); "library" not on its own (2 fail); C# not a code
  word (1 fails).
- The 20 other tests that use the research agent pass, including
  `researchQuestionFitTest` (17).
- Typecheck clean; full CI suite: 304 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 04 What is left

- Not checked on the PC. A research question such as "best tools for taking
  notes" should now show no GitHub Research Agent in the log.
- A code question that uses only tool/package/project/plugin and none of the
  code words gets the web search only.
