# 2026-12-10 — The owner chooses each specialist's model (model selection, Phase 1)

> **Approved by the owner** (2026-12-10): "approve the plan", after the Gate 0
> audit and the five-phase plan were shown: manual and voice model selection,
> no OpenRouter Auto Router and no model call deciding difficulty. This is
> Phase 1 only: the selection core and the CMD commands.
> Protected files changed, as approved for Phase 1: `jarvis.ts` (the CMD line
> and its import), `core/agents/permissions.ts` (one deny entry).
> Not changed: `bridge/modelCategories.ts` (planned for Phase 1, not needed),
> `bridge/modelRouter.ts`, `core/toolCatalog.ts`, `core/orchestrator.ts`,
> `core/toolRegistryV2.ts`, the risk engine, the approval gate, Jev, and
> Gemini's backup (`JARVIS_FALLBACK_MODEL`, Qwen).

## What the owner asked for

- Gemini talks, Claude codes, GPT researches, Jev decides; Qwen stays
  Gemini's backup, unchanged.
- Each specialist has a default model and the owner can change it: for one
  task, or until changed again; in settings, CMD, voice and the Control
  Center (Phases 1 to 4).
- A specialist's role never changes silently; strict failure stays.

## Change

- **`core/modelSelection.ts` (new):** the specialists and their approved
  models, the saved choices, and the owner check.
  - conversation (Gemini): `gemini-3.5-flash`, `gemini-3.5-flash-lite`;
    research (GPT): `openai/gpt-6-luna`, `openai/gpt-6.1-terra`,
    `openai/gpt-6.2-sol`; coding (Claude): `anthropic/claude-haiku-5.5`,
    `anthropic/claude-sonnet-5.5`, `anthropic/claude-opus-5.5`. Ids from
    OpenRouter's catalogue of 2026-12-09; no "-pro", `:batch`, Astra or Fable.
    `JARVIS_MODEL_CHOICES_<SPECIALIST>` replaces a list; an entry of another
    family or a `:variant` is left out with a warning.
  - A choice is written into the same setting `.env` uses
    (`JARVIS_MODEL_CONVERSATION`, `JARVIS_MODEL_AGENT_RESEARCH_AGENT`,
    `JARVIS_MODEL_CODING` + `JARVIS_MODEL_AGENT_CODING_AGENT`). `routeFor()`
    reads the settings on every call, so every model call follows the choice
    with no second router and no change to `bridge/modelCategories.ts`.
    Layers: choice, then the `.env` value, then the built-in route; reset
    restores the `.env` value exactly.
  - Saved in `data/models/model-selection.json` (temporary file, then rename;
    ignored by git). A damaged file means the defaults, is reported, and is
    left as it is until the next choice moves it aside. A choice that cannot
    be saved is not used.
  - Research and coding are listed but cannot be chosen until their
    OpenRouter clients exist (Phase 2). A model of the wrong family is refused
    first, with the family rule.
  - Jev and Qwen are shown as fixed; asking to change them says where they
    are set.
- **`core/tools/modelSettingsTool.ts` (new):** the registry tool
  `model_settings` (status, list at risk 0; set, reset at risk 1), with its
  own metadata (no `core/toolCatalog.ts` change) and its own after-action
  check (the saved file read again, and the route). A set or reset is refused
  unless it runs inside `asOwner()`: `core/reflectionEngine.ts` and
  `self_healing/healthChecker.ts` offer every registered tool to a model, so
  denying agents alone was not enough. The owner's mistakes come back as
  `ok: false`, never as a tool failure, so they open no issue.
- **`core/modelCommands.ts` (new):** `model status | list | set | reset | help`
  (also `models`). Other sentences that start with "model" go to the
  orchestrator.
- **`core/tools/index.ts`:** applies the saved choices before any model call,
  and registers the tool.
- **`jarvis.ts`:** typed text goes through the model commands after the
  self-healing commands, before the orchestrator.
- **`core/agents/permissions.ts`:** `model_settings` is never given to an agent.
- `.env.example`, `.gitignore`, README tool count 79 → 80.

## Verification (Linux)

**New test, `tests/modelSelectionTest.ts`:**

| Code | Result |
|---|---|
| Before the change | 3 passed, 6 failed (the modules and the tool did not exist) |
| After | 63 passed, 0 failed |

**Deliberate breaks, each caught:** the owner check removed; the family check
removed from the owner's lists; research and coding made choosable now; a
choice used when saving failed; the parser taking any sentence starting with
"model"; agents given the tool.

**Existing tests changed (the tool count only, an intended change):**
`tests/fixtures/reply-golden.json` (1 reply) and
`tests/fixtures/route-golden.json` (3 replies): "79 tools" → "80 tools". The
rest of each reply is unchanged, as are the group count (9) and the high-risk
count (9). No check was removed or loosened.

**Full suite (`pnpm test -- --ci`):** 314 passed, 0 failed, 2 blocked, 9
skipped; typecheck clean. The two blocked tests (`geminiVoiceHandoffTest`,
`realTtsHandoffTest`) need a Python with pygame, which this Linux machine does
not have. The first run, before the count and the after-action check were
fixed, was 310 passed and 4 failed: the three tool-count checks and "no action
tool without a check". `package.json` and `pnpm-lock.yaml` are unchanged.

## What is left

- Not checked on the PC.
- Phase 2: the OpenRouter clients (GPT research, Claude coding, Bearer token),
  research strict, code review's own setting apart from Jev's goal checks.
- Phase 3: voice commands, and a model for one task ("… using Sol").
- Phase 4: the Control Center's Models panel. Phase 5: reported cost and the
  daily research limit.
