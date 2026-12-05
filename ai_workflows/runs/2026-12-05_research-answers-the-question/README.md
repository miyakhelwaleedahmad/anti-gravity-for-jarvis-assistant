# 2026-12-05 — Research answered with GitHub projects for JARVIS, not the question

> Owner's PC, 2026-12-05, background goal "find the three best free
> note-taking apps for Windows and recommend one". Short-form record.
> `core/agents/behaviors/research.ts` is protected (`core/agents/`); changed
> with the owner's approval (2026-12-05).

## 01 Intake (owner's PC log)

First run:

```
[Agents] + GitHub Research Agent (by Research & Intelligence Agent, depth 2): GitHub projects are the core of the request
[Agents] + Architecture Research Agent (…): each candidate must fit JARVIS (Node/TypeScript, Windows, CDP)
[GoalRuntime] goal_completed: … the top projects are genspark-ai/genoffice, nimbalyst/nimbalyst, and marswaveai/ColaMD. … It fits JARVIS because it uses the same runtime of Node/TypeScript …
```

Second run, with the right apps: "… As JARVIS, an AI assistant, Microsoft
OneNote and Joplin would fit well for organizing extensive data …"

## 02 Diagnosis (`core/agents/behaviors/research.ts`)

- **Planning.** The model is told it is "the Research Agent of JARVIS, a
  voice assistant written in Node.js/TypeScript …" and offered a GitHub
  agent, a web agent and a JARVIS-fit judge. Its plan was used as given. The
  rule fallback already limits GitHub to code questions, but the model's plan
  was not checked against that rule.
- **Web search.** Every web query had "open source" added: "three free
  note-taking apps windows open source".
- **Final answer.** The prompt always asked for "the top projects in order,
  why each, how it would fit JARVIS", even with no GitHub candidates.
- **Without the model.** A question with no GitHub candidates got "I could
  not find GitHub projects for …", even when the web had answered it.

## 03 Plan and implementation

- `isCodeQuestion()` is the existing rule's word test (github, repo, project,
  library, framework, open source, package, sdk, tool).
- `asksJarvisFit()` is the existing fit words, now with word boundaries, so
  "benefits" no longer counts as "fit".
- `allowedParts(question, parts)` is applied to every plan, the model's
  included:
  - GitHub only for a code question;
  - the fit judge only when fit is asked;
  - web research if nothing is left.
- Web search: "open source" is added only for a code question.
- Final answer:
  - **With GitHub candidates:** the project answer as before. "How it would
    fit JARVIS" (and the fit notes) only when fit is asked.
  - **Otherwise:** answer exactly what was asked from the web evidence, and
    don't talk about JARVIS, projects or repositories unless the request
    does.
  - **Without the model:** "From the web: …" when there are web findings.
    "I could not find GitHub projects" stays only for code questions.

## 04 Verification (Linux)

- `tests/researchQuestionFitTest.ts`: 17 checks. The model is scripted to
  propose GitHub and fit for every request, as on the PC.
  - Before: 5 failed. GitHub was searched for the note-apps question, the
    query had "open source", the answer prompt asked for projects and fit,
    and without the model the reply was "I could not find GitHub projects".
  - After: 17 passed.
  - Control: "find the best GitHub library for adding a Chrome DevTools
    Protocol client to JARVIS" still searches GitHub, and its answer prompt
    still covers fit.
- All 21 tests that touch the research agents pass, including
  `recursiveResearchExampleTest`, `agentSpecialistsTest`,
  `backgroundResearchTest`, `sevenAgentTest` and the goal tests.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 296 passed, 0 failed, 9 skipped
  (the usual 9).

## 05 What is left

- The owner's PC: the same background goal, to see a web-only research run
  and an answer without "projects" or "fit JARVIS".
- "tool" still counts as a code word (the existing rule), so "best free tool
  for editing PDFs" also gets a GitHub search. The answer then answers the
  request and only adds fit when asked.
