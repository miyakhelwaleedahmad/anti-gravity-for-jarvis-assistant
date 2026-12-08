# 2026-12-08 — Self-healing commands, related errors, manual healing that investigates (Phase 4, step 3)

> **Approved by the owner** (2026-12-08): "Yes, I approve starting Phase 4
> Step 3, including the protected files." Protected files changed with that
> approval: `jarvis.ts`, `core/issueStore.ts`, `core/obsidianMirror.ts`.
> Not changed: `core/deterministicRoutes.ts`, `core/orchestrator.ts`,
> riskEngine, approvalGate, the code-repair safeguards, any existing test.

## What was missing

- No way to see or control self-healing from CMD.
- No switches for idle and during-conversation healing.
- Errors matched only when identical. On 7 Dec an internet drop caused
  edge-tts time-outs and failed calls, and JARVIS could not connect them.
- Each issue's diagnosis fields were never filled.
- "Heal yourself" restarted services without looking at related errors,
  earlier repairs or the owner's notes.

## Change

**Commands** (`core/selfHealCommands.ts`, one parser for typed and spoken
text; `jarvis.ts` calls it before the orchestrator):

| Command | Does |
|---|---|
| `self-heal status` | detection and recording (always on), both modes, open issues, the running and last repair, Obsidian |
| `self-heal now` | manual healing (below) |
| `self-heal issues [<id>]` | open issues with related issues and possible causes; one issue in detail |
| `self-heal history` | earlier repair runs and recently resolved issues |
| `self-heal idle on/off` | healing while the owner is away |
| `self-heal conversation on/off` | healing during a conversation |

- Also accepted: `self heal …`, and `selfheal …` (how voice input arrives).
- Plain phrasings: "turn off idle healing", "enable conversation healing",
  "show your pending issues", "show your repair history", "show your self
  heal status".
- Bare `self-heal` or an unknown word gives the list.
- Asking to switch off detection or recording says they are always on.
- The existing spoken routes are not taken: "heal yourself (now)", "self
  healing", "repair report", "self healing status", "what are your open
  issues", "continue/stop the repair".
- By voice, a mode switch counts only when said with "Jarvis"; from the
  follow-up window nothing changes.

**Modes**:
- Saved in `data/repairs/self-heal-settings.json`, next to the issues.
- **Off by default.** A missing, broken or odd file means off.
- Switching one on says plainly that the mode does not act yet: step 4 builds
  it.

**Manual healing** (`core/selfHealService.ts` `healNow()`, used by
`self-heal now` and by "heal yourself" through `self_repair`) works whatever
the modes are:

1. reads the pending errors (issue store);
2. searches the owner's Obsidian notes through the second brain's existing
   search, read only, skipping JARVIS's own error notes;
3. relates the errors and states possible causes with evidence and
   confidence;
4. lists earlier repair attempts (the repair runs);
5–7. runs the existing repair: restarts of JARVIS's own voice services only,
   with their checks;
8. reports what was fixed and what remains.

The spoken reply of "heal yourself" is as before. A possible cause of medium
or high confidence is added to it.

**Related errors and causes** (`core/issueRelations.ts`, fixed rules, no
model call):
- **Related** means sharing at least one of: the same request, the same
  source file, failures within 5 minutes, or the same component or pipeline.
  An earlier fixed issue of the same component counts too, with how it was
  fixed.
- **Possible causes:**

  | Possible cause | Confidence |
  |---|---|
  | Network or provider outage | 2 parts: medium. 3 or more parts with a connection error: high |
  | One defect in a file | 2 errors: medium. 3 or more: high |
  | Restarts not holding | Medium with earlier restart runs, low without |
  | A missing program or package | Medium |
  | The voice processes failing together | 2: low. 3: medium |

- Refusals are never a fault.
- With nothing in common, no cause is claimed.

**Saved on each issue** (`core/issueStore.ts` `setAnalysis()`):
- `diagnosis.related`, `causes`, `notes`, `attempts`, `analyzedAt`, in the
  existing diagnosis.
- Each investigation replaces the previous one, so nothing piles up.
- Bounded and redacted; still schema version 1.
- `diagnosis.confidence` takes the strongest cause's; causes stay out of
  `facts`.

**Obsidian** (`core/obsidianMirror.ts`): each issue's note gains these
sections:
- **Related errors:** `[[iss-…]]` links.
- **Possible common causes:** each with its confidence and evidence.
- **Notes that may help:** links to the owner's notes. Those notes are never
  written.
- **Previous repair attempts.**

Still one note per issue, redacted, and a note JARVIS did not write is never
overwritten.

No new database or memory: issues stay in the issue store (the authority),
runs in the repair runner, notes in the vault.

## Verification (Linux)

- New `tests/issueRelationsTest.ts` (33 checks; 34 with the review check below) and
  `tests/selfHealCommandsTest.ts` (41 checks). Both failed before the code
  existed (modules missing), and both pass now.
- They cover:
  - the owner's 7 Dec outage case, giving a high-confidence outage;
  - the same failures five hours apart, giving no outage;
  - two unrelated failures at the same time, giving no cause;
  - refusals in one file, giving no fault;
  - secrets kept out of causes and notes;
  - the owner's note left unchanged, byte for byte and by modification time;
  - the follow-up window unable to switch a mode;
  - the `jarvis.ts` wiring order.
- Deliberate-bug checks, each caught:
  - modes on by default;
  - "yes" read as on;
  - the voice "Jarvis" rule removed;
  - "show pending issues" taken without "your";
  - analysis appended instead of replaced;
  - outage always high;
  - the time relation dropped;
  - refusals counted as faults (the test was strengthened first, since its
    refusals matched no rule);
  - the note sections removed;
  - the notes search returning nothing;
  - "heal yourself" bypassing the investigation.
- Existing tests unchanged and passing:
  - `repairRunTest` 82;
  - `repairRecurrenceTest` 20;
  - `issueStoreTest` 81;
  - `secondBrainTest` 108;
  - `secondBrainIntegrationTest` 50;
  - `cliInputTest` 4;
  - `followUpFilterTest` 12;
  - `sourceFileNamesTest` 4;
  - `selfHealingCrashWindowTest` 8.
- Typecheck clean. Full CI suite: 311 passed, 0 failed, 9 skipped (Windows-only or live tests).

## What is left

- Not checked on the PC.
- Step 4 (the idle and during-conversation modes, and queueing disruptive
  repairs until the owner is free) waits for approval. Until then the two
  switches are saved but do nothing.

## Review of PR #55 (Graphify bot), fixed

- **P2: an old confidence stayed after a later investigation found no cause.**
  `setAnalysis()` raised `diagnosis.confidence` but never lowered it. Nothing
  else sets that field, so each investigation now sets it from its own causes:
  `none` without one.
- Check added first and seen failing (33 passed, 1 failed), then 34 passed.
