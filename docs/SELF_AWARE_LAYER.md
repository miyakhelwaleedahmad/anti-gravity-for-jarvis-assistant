# The self-aware layer

What JARVIS knows about itself, what happens on the PC, and when it should
speak. It is not consciousness, and JARVIS does not claim it is: it is
counting, watching and fixed rules. No AI model is asked by it.

Built in ten phases from 2026-12-26; each has its run record in
`ai_workflows/runs/` (the names are in the table below).

## The shape

```
JARVIS (TypeScript, in charge)          jarvis-mind.exe (Rust, interface/mind)
  tools, goals, problems, memory  ──►   counts, watches, judges by fixed rules
              ▲     system/mindFeed.ts               │
              └───────  advice only  ◄───────────────┘
```

- The layer has a key of its own (`data/security/mind_key`). With it, it can
  read facts and send advice. It cannot run a tool, answer an approval, change
  a permission or stop JARVIS.
- What goes out: names of JARVIS's own tools, fixed words, ids, counts and
  times. What comes in: the same, and the plain name of the program in front.
  No request, reply, window title, error text, key press, picture or sound.
- Every hard limit is in JARVIS. It checks them again, whatever the layer says.
- Without the layer JARVIS works the same.

## What it does

| What | Where in JARVIS | Where in the layer |
|---|---|---|
| Which part and tool works, fails, was never tried | `core/selfPicture.ts` | `judge.rs`, `keep.rs` |
| Which program is in front, is the owner there | `core/scene.ts` | `eyes.rs`, `looking.rs` |
| What happens now, goals and their time | `core/nowPicture.ts` | the eyes |
| "This tool has failed before", said before it starts | `core/selfJudgement.ts` | the counts |
| Speaking first: at most 3 a day, none from 22:00 to 08:00 | `core/firstWords.ts` | `attention.rs` |
| Facts: a new value replaces the old one, "I don't know" | `memory/factRules.ts` | not needed |
| What to improve, and whether a repair helped | `core/improvements.ts` | `improve.rs` |
| A repair compared with the version before | `core/compareVersions.ts` | not needed |

## Switches

| Switch | What it does |
|---|---|
| `JARVIS_EYES=off` in `.env` | It does not look which program is in front |
| "Be quiet until I ask" / Notifications in the window | JARVIS does not speak first |
| "Forget …" | Also removes what was true before |

On disk, in `data/mind/`: counts, ids, times, the switch and the owner's
verdicts. A written proposal (`data/mind/proposals/`) has the recorded error
texts, without keys.

## Final check

| Check | Cloud machine | The owner's PC |
|---|---|---|
| Phases 1 to 3: facts, self-picture, eyes | pass | **pass** (2026-12-26) |
| Phase 4: what happens now (`2026-12-26_picture-of-now`) | pass | **pass** (2026-12-27): the "Now" card; "what am I working on" named the program in front |
| Phase 5: doubt before it starts (`2026-12-26_self-judgement`) | pass | not seen yet: no tool with a bad record was asked for in the test |
| Phase 6: speaking first (`2026-12-26_speaking-first`) | pass | the card and its switch: **pass** (2026-12-27); JARVIS speaking first by itself: not seen yet |
| Phase 7: memory (`2026-12-26_better-memory`) | pass | **pass** (2026-12-27): blue, then green; only green is known. "I found nothing about that" for the blood group |
| Phase 8: improvement (`2026-12-26_controlled-improvement`) | pass | the list: **pass** (2026-12-27); a written proposal and a repair: not tested |
| Whole test suite (2026-12-27) | 375 passed, 0 failed; 3 blocked, 5 environment, 3 skipped | not run |

The memory and improvement tests on the PC ran while no AI model answered
(Gemini busy, no credit at OpenRouter), so they also show that JARVIS answers
these by itself.

## Found by the PC test

| What | State |
|---|---|
| Tests wrote made-up notes into the owner's Obsidian vault, and JARVIS believed one | repaired (PR 125); the owner still has to look at the old notes (PR 128) |
| Questions for opening an app, for looking at the screen and for "remember that" | repaired (PR 126, 131); on the PC only "remember that" was tried again |
| No answer when no AI model could be reached | repaired for what JARVIS knows itself (PR 124) |
| `control_app` said "done" and nothing had happened; it came back 4 times after it was solved. JARVIS named this itself | **open** |
| "What **we** should improve" is not understood without an AI model; "what **you** should improve" is | **open** |
| After saving a fact JARVIS reads out "Saved relation: (User)-[FAVOURITE COLOUR]->(green)" | **open** |

Measured for ten minutes with 88 tools, 40 recorded problems and a tool call
every 6 seconds (Linux, release build, 4 cores, eyes closed):

| What | Target | Measured |
|---|---|---|
| Memory of the layer | at most 15 MB | 3.4 MB |
| Processor | at most 0.3% | 0.005% for the layer, 0.05% for JARVIS's side |
| AI model calls | 0 | 0: it has no way to make one |
| Kept on disk | at most 5 MB | 9 KB |

With the eyes open, on Windows, it is not measured.

## Known limits

- It counts for each tool, not for each of its actions.
- A request JARVIS answers without a plan ("open notepad") starts without a
  doubt being said first.
- The rules for new facts know English words.
- Whether a repair helped is known after a week of use, unless it clearly did
  not. It is seen by the id in the commit message, or when the owner says so.
- The comparison with the version before is made after the patch is on its
  branch: a bad result is told, and the branch stays.
- What agents say at the end of a task does not wait for a good moment.
- Reminders at a set time, a calendar and mail are not part of it
  (`docs/implementation/JARVIS_NEXT_FEATURES.md`).
