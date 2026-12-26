# JARVIS self-aware layer: combined prompt and phases

Temporary file. It joins the owner's mission prompt (2026-12-26) with what was
learned while working on JARVIS. **It is deleted when phase 9 is accepted.**
The evidence is in the owner's phase 0 report, which is kept outside this project.

- Status: phase 1 started (owner, 2026-12-26: "Start phase 1").
- Status words: Planned / Built / Unit tested / Tested with real JARVIS / Seen
  working on the owner's PC. A phase is done only at the last one.

---

# Part A. The combined prompt

## A1. Mission

Give the existing JARVIS an operational self-aware layer. JARVIS must know,
from evidence, what it is, what works, what is broken, what it cannot do, what
is happening on the owner's PC, what the owner is working towards, how sure it
may be, when to speak and when to stay quiet, and it must improve only in a
controlled way. This is not consciousness, and JARVIS never claims it is.

**One JARVIS.** No second orchestrator, memory, event bus, scheduler, tool
registry, model router, approval system or dashboard.

## A2. The owner's decisions

| Topic | Decision |
|---|---|
| Language | **The self-aware layer is pure Rust** (2026-12-26) |
| What stays TypeScript and Python | The existing JARVIS. It gets a small connector, and its own faults are repaired where they are |
| Order | In phases, step by step, each phase finished before the next |
| This file | Deleted when the work is complete |
| Phase 0 | Reading only |

## A3. What JARVIS must be able to do

1. **Know itself:** parts, services, models, tools, permissions, limits, recent failures, tested and untested abilities.
2. **Know the situation:** which allowed app is in front, whether the owner is there, whether a moment is good, which facts are old.
3. **Know the owner's context:** goals, projects, decisions, deadlines and preferences, with facts kept apart from guesses.
4. **Judge itself:** can do; can do but must check; needs information; needs another tool; needs another way; needs permission; cannot.
5. **Speak first when it helps,** and otherwise stay quiet.
6. **Improve under control:** find repeated failures, propose, test apart, compare, ask, undo.
7. **Prove what it did:** requested, planned, approved, started, done, checked, failed and partly done are different words.

## A4. Rules added from what we know about this JARVIS

These were missing from the first prompt or were different in reality.

1. **Repair the facts first.** Parts of JARVIS report wrong things about JARVIS. A self-aware layer on top would repeat them with more confidence. Phase 1 comes before any new layer.
2. **There is already a Rust program.** Reuse its login, connection, one-program rule and Windows calls. Show the self-picture in that window and orb. Build no other dashboard.
3. **JARVIS must work without the layer.** If the Rust program is missing, slow or stopped, every request works as today.
4. **The layer has fewer rights than the owner.** It gets its own key, which can read facts and send suggestions. It cannot send commands, answer approvals, change permissions or shut JARVIS down.
5. **Hard limits live in JARVIS, not in the layer.** JARVIS checks idle, quiet mode and the daily limit again before it speaks.
6. **The real PC:** Windows 10 (19045), 2010 iMac hardware, hard disk, about 12 GB of memory (the owner may add 4), AMD Radeon HD 5000, no AVX. Starting PowerShell is slow there. So: Windows events in Rust, no PowerShell for each reading, few disk writes.
7. **The real numbers:** 86 tools (60 built in, 26 skills), 7 specialists, depth 4, children 5, active 20. Old counts (66, 79) are out of date.
8. **LowDB is the authority for saved facts, not Obsidian.** The first prompt says Obsidian. The code and `ARCHITECTURE.md` say LowDB. Changing it is an owner decision (part D).
9. **Research and chat models:** the research model (GPT) is listed but not connected; Jev judges goals only and is off. The self-picture must say so.
10. **Chrome and Obscura:** JARVIS's Chrome is a separate profile, which is right. The owner's everyday Chrome is not observed and stays that way. Obscura is reached through its own connection; its project is not touched.
11. **Never use a model's own percentage as proof.** Use counted, checked results.
12. **"No data" is an answer.** Unknown, old and never tested are shown as such.
13. **No screenshots, microphone, camera, key presses or location** in this layer.
14. **Never print or read secrets. Never edit `.env`.** Settings that need `.env` are added by the owner.
15. **Do not delete PostgreSQL data or reset any database.**
16. **Protected files** (`ai_workflows/_config/RUNTIME_PROTECTED_FILES.md`) need a written diagnosis, a plan, the owner's yes, and a check afterwards.
17. **Tests first.** Never weaken a test. Tests run through the runner (`pnpm test -- --only=…`).
18. **No commit, push or merge without the owner's yes.** Small PRs, one subject each. No `git clean`, `reset --hard` or `checkout -- .`.
19. **Say what was only built, only tested here, and seen on the PC.** Never call something done without proof.
20. **Commands for the owner** name CMD or PowerShell, one step at a time, with what they should see.
21. **Stop at a surprise** and report it, instead of working around it.

## A5. Limits to stay inside (targets, to be measured)

| What | Target |
|---|---|
| Memory of the Rust layer | at most 15 MB |
| Processor while nothing happens | at most 0.3% of the whole processor, average over 10 minutes |
| AI model calls for ordinary events | 0 |
| Extra Windows processes | 1 |
| Unasked speech | at most 3 a day at first, none in quiet mode |
| Delay added to a request | none: nothing in a request waits for the layer |
| Kept on disk | counted results only, at most 5 MB |

---

# Part B. The shape

```
JARVIS (TypeScript, in charge)            jarvis-mind.exe (Rust, new)
  tools, tasks, agents, memory,   facts → self-picture, world, evidence,
  voice, approvals, health                judgement, attention
        ▲        │                                  │
        │        └── small connector ◄── suggestions ┘
        │            (Control Center, own key)
        └── speaks, asks, runs: only by JARVIS's own rules
                     │
                     └→ JARVIS window and orb (Rust, exists) show the self-picture
```

Folders: `interface/` becomes a Rust workspace with `link/` (the connection,
taken out of the window so both programs share it) and `mind/` (the new layer).

---

# Part C. The phases

Each phase: tests first, build, check, show the owner, then the next one.
S / M / L is the size of the work.

| # | Phase | Main result | Language | Size |
|---|---|---|---|---|
| 0 | **Read and plan** | This file and the report | none | done |
| 1 | **True facts** | JARVIS stops telling itself wrong things | TypeScript repairs | L, 8 small PRs |
| 2 | **Self-picture** | "How are you?", "what can you do?", "which model?" answered from evidence | Rust and connector | L, 3 PRs |
| 3 | **Eyes on Windows** | Knows the app in front, whether you are there, whether you are busy | Rust | M, 2 PRs |
| 4 | **World and goals** | One picture of now, with age and source, shown in the window | Rust | M, 2 PRs |
| 5 | **Self-judgement** | Says honestly what it can, may or cannot do | Rust and one hook | M, 2 PRs |
| 6 | **Speaking first** | Useful, rare, well-timed messages; one off switch | Rust and one gate | M, 2 PRs |
| 7 | **Better memory** | Knows when facts were true, says when it does not know | mostly JARVIS's memory | L, 4 PRs |
| 8 | **Controlled improvement** | Finds repeated failures, proposes, tests, compares, asks | Rust and the existing repair | L, 3 PRs |
| 9 | **Final check** | Report, owner's test, this file deleted | none | S |

Later, only if the owner asks: a phone companion, looking at the screen, camera.

## Phase 1. True facts

| PR | What | Files (P = protected) | Done when |
|---|---|---|---|
| 1.1 | Opening an app follows one rule: `control_app open` uses the same allowed list as `open_app` | `security/openAppPolicy.ts`, `control/appController.ts`, `security/riskEngine.ts` P | PowerShell, regedit and program paths are refused or asked, by every way |
| 1.2 | A tool counts as successful only after its effect was checked | `core/toolRegistryV2.ts` P | A failed check never closes an issue or adds a success |
| 1.3 | One truth about health: the health ledger. Speech is not called healthy because a port listens. All model clients report to it | `self_healing/*`, `monitoring/*`, `bridge/anthropicProvider.ts` P, `bridge/openaiProvider.ts` | A failed voice stays "failing" until something was really spoken |
| 1.4 | "How are you?" reads the facts | `core/deterministicRoutes.ts` P | It says what is wrong when something is wrong |
| 1.5 | Old window lists keep their real time | `perception/windowsState.ts`, `perception/systemStateObserver.ts`, `core/worldState.ts` | Old data shows its age; "could not read" is not "nothing open" |
| 1.6 | Spoken warnings wait until JARVIS is quiet and do not repeat because a number changed | `self_healing/alertManager.ts`, `self_healing/selfHealingManager.ts` P | The same warning is spoken once in its time |
| 1.7 | Facts the owner confirmed come "from you" and are never deleted by age | `memory/memoryManager.ts` P, `core/tools/memoryTool.ts` | A confirmed fact is still there after a simulated year |
| 1.8 | The question shows when a command was cut, and a second try is counted for the right request | `security/approvalRequest.ts` P, `security/riskEngine.ts` P, `core/orchestrator.ts` P | Nothing is approved unseen; the same request works again after two failed plans |

Undo: each PR can be reverted alone. No stored data changes shape, except 1.7,
which only adds a field.

## Phase 2. Self-picture

1. **Connector** (`system/mindFeed.ts`, `system/controlCenter.ts`): facts out, picture and suggestions in, own key with few rights.
2. **`jarvis-mind.exe`**: connects, keeps the state of each part, counts checked results on disk, gives the picture back.
3. **Answers and screen**: self-questions use the picture; the window shows it on System health. Without the layer, `self_check` answers as today.

Done when: a stopped service, a removed key, a disabled tool and a never-used
tool are each named correctly on the owner's PC, and JARVIS works the same with
the layer closed.

## Phase 3. Eyes on Windows

1. **Events**: window in front, owner present or away, locked, screen off, full screen. Asked once before speaking: is this a good moment?
2. **Privacy filter in the same file**: only the program name by default; titles only for apps on the owner's list; never for password managers, banks or private windows; nothing stored.

Done when: the right app is shown on the PC, private windows never leave a
title anywhere, and the measured cost is inside A5.

## Phase 4. World and goals

One picture: what is happening, how old each fact is, where it came from,
observed or guessed; the owner's open goals and deadlines beside it. The
planner gets a short text of it. `worldState` stays the place JARVIS reads.

## Phase 5. Self-judgement

From counted results for each tool and action: enough proof, little proof, none.
Before a request runs, JARVIS says so when a part is missing, broken or never
worked. High success never replaces an approval.

## Phase 6. Speaking first

Fixed rules decide, not a model: how important, how sure, is the owner there,
is it a good moment, was it said already. One quiet switch in the window and by
voice. Every message is counted as useful, ignored or unwanted. It starts in a
"show only, do not speak" mode for two weeks.

## Phase 7. Better memory

From when to when a fact was true, where it came from, what replaced it; "I
don't know" when nothing fits; ranking repaired; past events can be recalled.
Forty private test questions run at each change. No new database.

## Phase 8. Controlled improvement

The Rust layer finds repeated failures and writes a proposal. The existing
repair makes a change apart from JARVIS. New: a fixed test set the repair
cannot change, a comparison with the version before, and a look afterwards
whether it really helped. The owner approves and merges; JARVIS never does.

## Phase 9. Final check

Full tests, owner's test, report with pass / fail / not tested, then delete
this file. Next is `JARVIS_NEXT_FEATURES.md`: remind the owner of it.

---

# Part D. Decisions the owner still has to make

| # | Question | Recommended | Needed for |
|---|---|---|---|
| 1 | Which store is the authority for facts: LowDB or Obsidian? | **LowDB, with Obsidian as the readable copy (owner, 2026-12-26)** | phase 7 |
| 2 | May JARVIS know the names of the programs you use? Titles only for apps you choose? | **Yes: names (owner, 2026-12-26).** No titles until the owner names apps | phase 3 |
| 3 | How many unasked messages a day, and which quiet hours? | **3, and 22:00 to 08:00 (owner, 2026-12-26)** | phase 6 |
| 4 | May "what I learned about myself" be saved on disk (counts only)? | **Yes (owner, 2026-12-26)** | phase 2 |

---

# Part E. Log

| Date | Phase | Result |
|---|---|---|
| 2026-12-26 | 0 | Done, reading only, at commit `941c1d4`. Six read-only helpers; the main findings checked again in the code. arxiv.org, OWASP, Microsoft Learn and Chrome pages could not be opened directly from the cloud machine |
| 2026-12-26 | 1.1 | Built and tested on the cloud machine (run record `2026-12-26_one-open-app-rule`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.2 | Built and tested on the cloud machine (run record `2026-12-26_count-after-check`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.3 | Built and tested on the cloud machine (run record `2026-12-26_true-health`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.4 | Built and tested on the cloud machine (run record `2026-12-26_how-are-you`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.5 | Built and tested on the cloud machine (run record `2026-12-26_real-window-age`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.6 | Built and tested on the cloud machine (run record `2026-12-26_quiet-warnings`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.7 | Built and tested on the cloud machine (run record `2026-12-26_owner-facts-stay`). **Waiting for the owner's PC** |
| 2026-12-26 | 1.8 | Built and tested on the cloud machine (run record `2026-12-26_whole-question`). **Waiting for the owner's PC** |
| 2026-12-26 | 2.1 | The connector is built and tested on the cloud machine (run record `2026-12-26_mind-connector`). Nothing uses it before 2.2 |
| 2026-12-26 | 2.2 | `jarvis-mind` is built and tested on the cloud machine (run record `2026-12-26_mind-program`). It keeps its counts in memory until question 4 of part D is answered. **Waiting for the owner's PC** |
| 2026-12-26 | 2.3 | "Check yourself", "what can you do?" and the window use the picture (run record `2026-12-26_self-picture-shown`). **Phase 2 is built; it is done only after the owner's PC check** |
| 2026-12-26 | 1, 2 | **The owner's PC check passed** (six steps; what was not seen yet is listed in run record `2026-12-26_mind-remembers`). Phases 1 and 2 are done |
| 2026-12-26 | 3.1 | The counts are kept on disk; built and tested on the cloud machine (run record `2026-12-26_mind-remembers`). **Waiting for the owner's PC** |
| 2026-12-26 | 3.2 | The eyes are built and tested on the cloud machine (run record `2026-12-26_eyes-on-windows`): names only, no titles. **Waiting for the owner's PC** |
| 2026-12-26 | 3 | **The owner's PC check passed**: program in front, full screen, locked. Phase 3 is done |
| 2026-12-26 | 4 | The picture of now is built and tested on the cloud machine, in one PR (run record `2026-12-26_picture-of-now`). The AI model gets the name of the program in front only for a question about it (owner). **Waiting for the owner's PC** |
| 2026-12-26 | 5 | Self-judgement is built and tested on the cloud machine, in one PR (run record `2026-12-26_self-judgement`). **Waiting for the owner's PC** |
| 2026-12-26 | 6 | Speaking first is built and tested on the cloud machine, in one PR (run record `2026-12-26_speaking-first`). **Waiting for the owner's PC** |
| 2026-12-26 | 7 | Better memory is built and tested on the cloud machine, in one PR (run record `2026-12-26_better-memory`). **Waiting for the owner's PC** |
| 2026-12-26 | 8 | Controlled improvement is built and tested on the cloud machine, in one PR (run record `2026-12-26_controlled-improvement`). **Waiting for the owner's PC** |
