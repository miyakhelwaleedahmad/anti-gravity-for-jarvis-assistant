# 2026-12-02 — Memory intelligence foundation (first domain: story preferences)

> Owner request 2026-12-02: the foundation of an autonomous memory system that
> reuses the Obsidian second brain, so that JARVIS learns, updates, retrieves
> and forgets memories from normal conversation. The first domain is story,
> poem and joke preferences (step 2 of the story plan; step 1 was PR #22).
> This replaces the earlier plan in this file, which proposed a separate store
> (`story_preferences.json`) and a change to `core/deterministicRoutes.ts`; the
> owner rejected both.

## Protected-file approvals

- `core/toolCatalog.ts`: approved by the owner on 2026-12-02 ("I approve the
  previously discussed change to `core/toolCatalog.ts` for the required memory
  actions"). The change adds three `memory_brain` actions: `learn` (risk 1),
  `forget` (risk 1) and `recall` (risk 0).
- `memory/secondBrain.ts`: approved by the owner on 2026-12-02 in answer to a
  question. The investigation report had wrongly called this file unprotected,
  and the question corrected that. The change is the 4 lines in `search()` that
  skip notes whose status is `superseded` or `forgotten`.
- Not changed: `core/deterministicRoutes.ts` and `core/orchestrator.ts` (owner
  instruction), and every other protected file.

## 01 Intake and audit

| Component | Role today | In this design |
|---|---|---|
| `memory/vault.ts` | Uses only the folder in `JARVIS_OBSIDIAN_VAULT`. Writes only JARVIS-managed notes under `<vault>/JARVIS/`, atomically. | Unchanged; every write goes through it. |
| `memory/secondBrain.ts` | Spaces `00 Index … 09 Templates` (including `03 Preferences`), `remember()`, `search()` and `retrieveForTask()`. | Reused for spaces, indexes and search. `search()` now skips retired notes. |
| `memory/unifiedContextBuilder.ts` | Gives up to 4 vault notes to every planning call. | Unchanged; it now never sees retired notes. |
| `memoryManager` (`jarvis_memory.json`), vector index, `agentMemory` | Facts that fade over time, and their embeddings. | Unchanged. Preferences are **not** copied there. |
| `userMemory.json` | Read by no code. | Unchanged. |
| `core/tools/secondBrainTool.ts` (`memory_brain`) | The owner's memory commands. | Gains the `learn`, `forget` and `recall` actions. |

Problems confirmed with a probe against a temporary vault:

- A changed preference was lost. "I like scary stories now" was taken as a
  repeat of "I do not like scary stories", because "like" and "not" are
  ignored when notes are compared.
- Nothing could be forgotten.
- "Tell me a story" retrieved no story preference: "story" does not match
  "stories" in the word search.
- A natural sentence ("I like funny stories") reached no memory tool.

### Vault check

`JARVIS_OBSIDIAN_VAULT` is not set in the cloud environment where this was
built (there is no `.env`); the vault is on the owner's PC. No location was
invented: the code uses only `checkVault()`. Everything was tested against
temporary vaults.

On the owner's PC (2026-12-02), read-only:
- `.env` has `JARVIS_OBSIDIAN_VAULT="W:/Jarvis Memory/Jarvis memory"`;
- that folder holds `.obsidian`, so it is a vault `checkVault()` accepts;
- it also holds a `JARVIS` folder, so the second brain is already set up there.

A live conversation on the PC has not been tested yet.

## 02 Architecture

```
owner's words
  → core/planningToolSelection.ts   detectMemory() finds something for memory
                                    → the planner is offered memory_brain
  → planner model                   calls memory_brain learn with the owner's words
  → core/tools/secondBrainTool.ts   learn / forget / recall
  → memory/memoryIntelligence.ts    DETECT → EVALUATE → CLASSIFY → STORE/UPDATE → VERIFY
  → memory/vault.ts                 writes a JARVIS-managed note in <vault>/JARVIS/03 Preferences
  → core/verifiers.ts               reads each reported note back (status as claimed)

"tell me a story"
  → core/creativeRequest.ts         preferenceContext('story'): the active likes and
                                    dislikes, wrapped as data, added to the instruction
every planning call
  → unifiedContextBuilder → secondBrain.retrieveForTask → search()   (retired notes skipped)
```

Obsidian is the only store for these memories. The module has no database, and
writes nothing to `jarvis_memory.json` or the vector index (test 9 checks this).

### Note format (one note per preference)

`JARVIS/03 Preferences/Likes funny stories.md`:

```
---
jarvis_kind: memory
category: preferences
type: preference
memory_domain: creative
subject: story              # story | poem | joke | creative (all three)
stance: like                # like | dislike
topic: funny                # matching key; "" for the subject in general
phrase: funny stories       # readable form
status: active              # active | superseded | forgotten
confidence: 0.9
source: owner
created: …
supersedes: …               # when it replaced an earlier note
superseded_by: …            # when a later note replaced it
jarvis_managed: true
jarvis_id: pref-…
---
# Likes funny stories
The owner likes funny stories.
**Owner's words:** "I like funny stories"
## History
- …: saved
- …: said again: "…"
- …: superseded by [[Dislikes funny stories]]: the owner said "…"
## Related
- [[Likes adventure stories]]
```

## 03 Memory lifecycle (`memory/memoryIntelligence.ts`)

| Stage | What happens |
|---|---|
| DETECT | `detectMemory()` is pure: no vault, no model. It turns a sentence into `save`, `recall`, `forget`, `ask` or `none`. It understands "I like / love / enjoy / prefer …", "I dislike / hate / don't like … (anymore)", "no more …", "remember that I …", "what are my story preferences", "what kind of stories do I like", "forget my story preferences" and "forget that I like …". These are **not** memories: requests ("I'd like a funny story"), feedback on one piece ("I liked that story", "I like the story you told"), questions, and other subjects ("I like pizza"). |
| EVALUATE | Each candidate gets a confidence: 1.0 when asked explicitly, 0.9 with a noun, 0.75 for a genre without one. Hedged or mixed words ("kind of", "not sure", "like and dislike") turn into a question to the owner, and nothing is saved. |
| CLASSIFY | The domain names its second-brain space (`preferences` → `03 Preferences`). No new folder is created; spaces still come from the second brain's own bounded discovery. |
| STORE | One readable note per preference, written by `vault.writeManaged`. Each note is read back; a reply says "Noted" only if every note checks out. The space indexes are refreshed with `secondBrain.initialize()`, which can safely be repeated. |
| UPDATE | Saying the same thing again adds a "said again" history line; no new note. The opposite stance creates a new note, marks the earlier one `superseded`, links them both ways, and points other notes' Related links to the new note. Unrelated notes keep their content. |
| RETRIEVE | `preferences(subject)` and `preferenceContext(subject)` use active notes only. They include the domain's general notes, and a specific note wins over a general one on the same topic. A story gets story and general preferences, never poem ones. The result is wrapped as data. |
| MAINTAIN | `maintain()` retires a duplicate in favour of the newest. Two active notes that disagree are used by neither and reported; JARVIS asks, never guesses. "Organize your memory" runs it. |
| FORGET | Notes are marked `forgotten` and kept; nothing is deleted. Links to them are dropped from other notes. The reply says how to delete them for good in Obsidian. |

Manual Obsidian edits count at once, because every read goes back to the
notes. A deleted note, or a changed status or stance, is honoured. The owner's
own notes (those without `jarvis_managed`) are never changed.

## 04 Autonomy boundaries

JARVIS may do these on its own:

- save, update, supersede, link and mark forgotten its own preference notes;
- refresh indexes;
- retrieve preferences.

JARVIS asks first, or does not do it at all:

- **Asks:** an unsure or mixed statement, or two notes that disagree.
- **Not done; the owner does it in Obsidian:** permanently deleting a note.
  "Forget" only marks a note forgotten.
- **Unchanged rules:** a change to its code, protected files, the memory
  architecture or security rules. These still go through the existing approval
  rules (`core/codeRepair.ts`, the protected-file list).

## 05 Extension points

- **A new domain** (communication, entertainment, work knowledge, programming
  preferences, goals) is a `MemoryDomain` entry in `DOMAINS`. It names its
  space, subjects and general topics. The statement grammar (stance verbs,
  remember, recall, forget, hedges, changes) is shared.
- **A non-preference memory** (decisions, facts, experiences) would add its own
  note type next to `type: preference` and use the same STORE, UPDATE,
  RETRIEVE and FORGET steps.
- **Detection** stays deterministic and testable. A domain's patterns can grow
  without changing the lifecycle.

## 06 Verification

- `tests/memoryIntelligenceTest.ts`: 109 checks against temporary vaults. They
  cover detection, store, update and history, recall, forget, manual edits,
  conflicts and duplicates, an unset or unreachable vault, retrieval
  (instruction, planning, search), the single store, and the tool, catalog,
  verifier, planner and existing route.
  - Written before the code: 82 of 96 failed when the module did not exist.
  - Two checks were corrected while writing:
    - the tool-description check was too loose, so it was tightened;
    - "an unrelated note is untouched" became "keeps its content and status;
      its Related link follows the retired note", because link maintenance
      was asked for.
  - A probe on everyday sentences found 4 more wrong cases. Each was added as
    a failing check (4 failed), then fixed:
    - "I enjoy writing stories" and "I love reading stories to my kids" were
      saved as tastes; they describe what the owner does, not a taste;
    - "I dont want any more horror stories" got the topic "more horror";
    - "do you remember my story preferences?" was not a recall.
- Review finding on PR #23 (Graphify): a preference followed by an action
  could block the action. Reproduced:
  - "I like funny stories and open notepad" and "I like funny stories, open
    notepad" were offered only `memory_brain`. The voice clean-up drops the
    comma, and the note's topic became "funny and open notepad".
  - "I love science fiction and play some music on youtube" missed the
    preference.

  Fix: one shared clause splitter (`splitClauses`), used by the detector and
  the planner. It splits at a comma, "then", or "and" before an action word.
  The planner splits the owner's words, not the cleaned-up text. With the old
  code, 4 of the new checks failed (the `open_app` ones depend on the platform:
  it is Windows-only); all 109 pass now.
- Existing tests still pass: `secondBrainTest` 108/108,
  `secondBrainIntegrationTest` 50/50, `creativeRequestToolsTest` 21/21,
  `storyLengthTest` 27/27, `routeGoldenTest` 441/441,
  `boundaryDoublesTest` 58/58. Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 283 passed, 0 failed, 9 skipped. The skipped tests need Windows, Redis or a live API. The new test is counted.

## 07 Limitations

- **The hand-off needs the planner model.** `core/deterministicRoutes.ts` and
  `core/orchestrator.ts` were not changed, so a memory sentence reaches
  `memory_brain` because the planner offers that tool and the model calls it.
  When every model is down, nothing is saved. If the model answers without
  calling the tool, nothing is saved either; the tool description forbids
  claiming otherwise, but the reply itself is not checked.
- **The generic `remember()` lost-change bug remains** for preferences outside
  this domain. Changing that function needs a protected-file approval.
- **`forget_memory` does not reach Obsidian.** It still does not remove the
  vault copy of a `jarvis_memory.json` fact. That is unchanged and out of
  scope.
- **Only story, poem and joke preferences are detected.** Other domains are
  extension points, not implemented.
- **No write while the vault is unreachable.** Preference writes are not
  queued in the outbox, because a read-then-write cannot be replayed safely.
  JARVIS says nothing was saved.
- **Not yet tested on the owner's PC:** a live conversation (the vault itself
  is checked).
