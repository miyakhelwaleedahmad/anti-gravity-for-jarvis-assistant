# JARVIS: the whole brain in Rust

One mission file. It joins the owner's mission text of 2026-12-28 with what is
known about JARVIS from the code and from the owner's PC. It is both the plan
and the prompt: whoever works on this reads the whole file first.

**State: phase 0 is done (report: `ai_workflows/runs/2026-12-28_rust-brain-phase-0/`).
Phase 1 is built (`tests/recordings/`, `pnpm run measure`); its numbers from the owner's
PC are open. Phases 2 and 3 are built: `interface/base`,
`interface/brain` and `interface/guard`. Phase 4 is built in `interface/core`, `interface/models` and `interface/tools`, without the shadow
(`ai_workflows/runs/2026-12-28_rust-brain-phase-4/`). Phase 5 is built in `interface/memory`; the
comparison on a copy of the owner's memory is open. Phase 6 is built in `interface/hands` and `interface/pc`
(`ai_workflows/runs/2026-12-29_rust-brain-phase-6/`); the owner has not tried the tools yet. Phase 7 is built in
`interface/agents`, `interface/goals`, `interface/health`, `interface/door`, `interface/voice` and `interface/repair`, and the program in
`interface/brain` puts all of it together (`ai_workflows/runs/2026-12-29_rust-brain-phase-7/`). `JARVIS_BRAIN_ENGINE=rust` starts it; the owner
has not tried it. Phase 8 is begun: the search by meaning runs in JARVIS itself (`interface/memory`), and the screen program is not
needed; JARVIS can speak itself with Windows' voices (built, off); which voice, and hearing, wait for the owner (`ai_workflows/runs/2026-12-29_rust-brain-phase-8/`). A few camera checks on the owner's PC go on beside it. When everything is finished and confirmed, this file is
deleted (section 14).**

---

What is not Rust, why, and how it goes: [NOT_RUST.md](NOT_RUST.md) (the owner's rule of 2026-12-31).

## 1. When this starts

Not before all of these are true:

1. The camera pull requests are merged, and their new parts were tried on the owner's PC: naming things, near or far, "where is my bottle?", the live view, "take my picture", and the three models with their switch.
2. What failed in that test is fixed.
3. The owner's face (camera step 5.5) is built and tried, or the owner says it can wait.
4. The owner says: "Start the Rust brain, phase 0."

The phone as a camera (step 5.6) does not block this. It needs JARVIS on the phone first, which is a later feature.

## 2. The goal

JARVIS keeps everything it can do today, and its own code is Rust.

| | At the end |
|---|---|
| Decisions, planning, agents, model choice, tools, permissions, memory, self-awareness, repair, start and stop | Rust |
| Speech, wake word, screen capture, vector memory (Python today) | Rust |
| Windows control (PowerShell scripts today) | Rust, through Windows' own functions |
| The window, the self-aware layer, the camera | Rust already |
| Node.js, TypeScript, Python | Not needed to run JARVIS |

**"Pure Rust" means JARVIS's own code.** These are not JARVIS's code and stay what they are: the AI models behind their web addresses, Windows, Chrome, Redis, Neo4j when switched on, Obsidian's notes, and the Obscura browser, which has its own repository and is not touched.

**Not good enough:**
- a Rust program that starts the TypeScript brain and passes messages on
- Node.js or Python inside the Rust program, also through a bridge such as PyO3
- a decision that is still made in TypeScript or Python after its phase is called finished

A slice may talk to the old brain while the move is under way (section 8). That is a step, never the end.

## 3. What was decided, and what the owner still has to decide

The mission text and earlier decisions differ in a few places. This is how they are read here. Phase 0 puts the open ones to the owner.

| Question | Reading |
|---|---|
| "Supporting services may stay in Python" or "no thing should be left"? | The owner's last words count: nothing is left. The brain moves first, the Python services after it (phase 8). If one cannot run well in Rust on this PC, the owner sees the measurement and decides |
| New features while the brain moves? | **Open.** Proposed: only repairs go into the old brain. The gaps A to C and the features 1 to 8 (`JARVIS_NEXT_FEATURES.md`) are built once, in Rust, afterwards. Otherwise each is built twice |
| RAM: 16 GB? | JARVIS's own log on the PC shows about 12 GB. Phase 0 measures it |
| Change the window? | No. It is Rust and stays as it is. It must not notice which brain answers |
| Who works on it | The owner names the model when the work starts. It checks its own identity where it can, says it, and is never swapped silently |

## 4. JARVIS today, as counted in the code on 2026-12-28

Counted without tests and old copies. Phase 0 counts again; numbers in this section grow old.

| Language | Files | Lines | What |
|---|---|---|---|
| TypeScript | 317 | 73,800 | the brain, tools, memory, security, Windows control |
| Rust | 67 | 14,100 | window, self-aware layer, camera (with their tests and examples) |
| Python | 6 | 3,900 | speech recognition, speech, wake word, vector memory, small language model, screen capture |
| PowerShell | 5 | 770 | windows, mouse and keyboard, screen elements |
| Tests (TypeScript) | 388 | 65,000 | |

Where the TypeScript is: `core/` 36,300 lines, `control/` 6,100, `memory/` 5,700, `bridge/` 4,300, `tools/` 3,500, `security/` 3,400, `self_healing/` 2,900, `perception/` 2,900, `system/` 2,400, `monitoring/` 1,600. The largest files: `core/orchestrator.ts` 2,500, `tools/devTools.ts` 2,100, `core/agents/agentManager.ts` 1,400, `memory/memoryManager.ts` 1,400, `core/toolRegistryV2.ts` 1,300, `core/goalRuntime.ts` 1,200, `jarvis.ts` 1,100.

### The way of one request

```
microphone ─► voice/wakeWords.py ─► voice/stt.py
                     │ WebSocket, port 9000, with a token
                     ▼
typed text ─► jarvis.ts ─► bridge/nodeBridge.ts
                     │
                     ▼
        core/orchestrator.ts
          1 fixed commands            core/deterministicRoutes.ts
          2 context                   memory/unifiedContextBuilder.ts
          3 plan by a model           bridge/modelRouter.ts ─► Gemini ─► backup
            no model answers          core/offlinePlan.ts
          4 task graph                core/taskGraphEngine.ts
          5 each step                 core/toolRegistryV2.ts
               risk ─► question to the owner ─► run ─► check the effect
               security/riskEngine.ts  approvalGate.ts  core/verifiers.ts
          6 answer, only what was checked   core/actionHonesty.ts
                     │
                     ▼
              voice/tts.py ─► loudspeaker

window (Rust) ◄─ port 7790, with a login ─► system/controlCenter.ts
self-aware layer (Rust) ◄─ port 7790, its own key ─► system/mindFeed.ts
vector memory ◄─ port 8000 ─► memory/vectorMemorySupervisor.ts
Redis 6379 · health 9001 · JARVIS's own Chrome through its debugging port
```

### Seen on the owner's PC

Windows 10 (19045), a 2010 iMac, no AVX, a mechanical disk, an AMD HD 5000 graphics card. From the logs of 2026-12-28, **not yet a baseline**:

| What | Seen |
|---|---|
| Core start | 0.6 s to 4.1 s |
| Until JARVIS can be spoken to | about 10 s warm, 50 s after a cold start |
| Memory of the Node process | 130 to 220 MB, without the Python programs |
| Planning with the small Gemini model | mostly 1 to 3 s, the longest 6.8 s: the internet, not the brain |
| Offline camera model, in Rust | 263 ms for a picture |

The last line matters: Rust with `tract` already runs a real model on this PC without AVX.

## 5. What must not be lost

Phase 0 turns this into a table with one line for every single ability, its state today (works, works partly, not connected, missing, old, outside), and the Rust part that takes it over. Nothing may be left out because it is hard to move.

| Part | Must stay |
|---|---|
| **Tools** | All 90: 64 built in, 26 from skills. Each with its risk, its check afterwards, its time limit |
| **Planning** | Task graph with dependencies, retries, cancelling, no silent failure, "still working" after 8 s |
| **Fixed commands** | Answers without a model. 441 recorded routes and 32 recorded replies are in `tests/fixtures/` |
| **Without any model** | What `core/offlinePlan.ts` can do |
| **Models** | Gemini for talking and planning, its backup, Jev for decisions, GPT and Claude where they are switched on, the camera's three. Never another model without a word. The owner's choices in `data/models/model-selection.json` |
| **Agents** | JARVIS and its seven specialists with their workers. Limits: depth 4, 5 children, 20 active, 4 at once, 2 model calls at once, and the budgets in `core/agents/config.ts` |
| **Goals** | Background goals that survive a restart |
| **Permissions** | Risk levels 0 to 4, sessions, the owner's question by voice or console, the typed code for level 4, `JARVIS_LEVEL2_POLICY=trust`, the owner's-own-words rules, the audit logs |
| **Memory** | The fact store (`memory/jarvis_memory.json`), agent memory, vectors, Redis as a cache only, Neo4j when switched on, the Obsidian vault, "a new value replaces the old one", "forget" |
| **Self-awareness** | All ten phases of `docs/SELF_AWARE_LAYER.md` |
| **Repair** | Problem list, limits, "repair only when asked", protected files, crash limits |
| **Honesty** | "Done" only when it was checked. Unknown is said as unknown |
| **Voice** | Wake words, follow-up window, no hearing its own voice, interrupting, the offline voice when the internet is away |
| **PC, browser, files, git** | As today, with the same refusals |
| **Camera** | Everything from the camera plan |
| **Switches** | Every setting in `.env.example` keeps its name and meaning |

## 6. Rules

### From the owner's mission
1. No ability is removed silently.
2. Not started again from zero: every part is moved from what is there.
3. The AI providers stay, unless the owner says otherwise.
4. The window is not changed as part of this.
5. Memory keeps its owner and its form. No second database.
6. Approvals are never weaker. There is never a second permission system.
7. No background program without need.
8. New packages (Rust crates) only after the owner's yes; phase 0 brings one list.
9. Protected files (`ai_workflows/_config/RUNTIME_PROTECTED_FILES.md`) only after the exact lines were shown and approved.
10. The old brain is deleted only after the last acceptance and the owner's yes.
11. Tests never touch the owner's memory or real data.
12. No commit, push or merge without permission. The owner may give it for a whole phase at once.
13. Compiling is not proof. What is unfinished is said.

### From the work so far
- PostgreSQL data is never deleted and no database is reset.
- `.env` is never edited and no key is ever shown or logged. The owner adds settings.
- Tests come first. No test is made weaker. An unexpected failure stops the work and is reported.
- The owner's own files that git does not know are not touched.
- No GPU is needed. No program is built for processor features this PC does not have (no AVX).
- No setting, port, file form or message changes its meaning on the way.
- Commands for the owner name CMD or PowerShell, one step at a time, with what they should see.
- Reports say four things apart: built, tested by itself, tested together, tried on the owner's PC.

## 7. The shape in Rust

A proposal for phase 0, not a decision. It continues the Rust workspace that exists. Few large crates with clear borders, each testable alone:

| Crate | Holds | Takes over from |
|---|---|---|
| `jarvis-brain` | start, stop, one brain at a time, the console | `jarvis.ts`, `system/` |
| `jarvis-core` | request, state machine, planning, task graph, events | `core/orchestrator.ts`, `taskGraphEngine.ts`, `agentStateMachine.ts`, `conversationBus.ts` |
| `jarvis-models` | providers, routing, limits, costs, streaming | `bridge/` without the voice bridge |
| `jarvis-guard` | risk, permissions, approvals, secrets, paths, audit | `security/`, `control/permissionSession.ts` |
| `jarvis-tools` | registry, checks, all tools, skills | `core/toolRegistryV2.ts`, `core/tools/`, `tools/`, `skills/` |
| `jarvis-agents` | specialists, workers, goals | `core/agents/`, `core/goalRuntime.ts` |
| `jarvis-memory` | facts, vectors, cache, vault, context | `memory/`, `rag/` |
| `jarvis-self` | health, self-picture, problems, repair | `self_healing/`, `monitoring/`, `core/self*.ts`, `interface/mind` |
| `jarvis-windows` | windows, input, screen, processes, Chrome | `control/`, `perception/`, the PowerShell scripts |
| `jarvis-voice` | wake word, hearing, speaking | `voice/`, port 9000 while Python is still there |
| `jarvis-door` | the Control Center on port 7790, exactly as today | `system/controlCenter.ts`, `interfaceFeed.ts`, `interfaceViews.ts` |

- `jarvis-guard` depends on nothing but plain types, and nothing runs a tool without going through it. The compiler enforces that: a tool can only be run with a permit that only the guard can make.
- Every queue has a limit. Every task can be cancelled. A crash in one part is caught and reported.
- `unsafe` only in the Windows parts, each place with its reason, as in `interface/` today.

**Packages to judge in phase 0**, by licence, size, whether they build for this PC, and whether they are needed: `tokio`, `serde`, `reqwest` with `rustls`, `axum` or something smaller, `tracing`, `windows`, `redis`, `tokio-tungstenite`, and `tract-onnx` and `ureq`, which are already used.

## 8. The phases

Each phase ends at a gate: a short report with proof, and the owner's yes. Inside an approved phase the owner is not asked about routine work. They are asked about protected files, new packages, anything that deletes, and anything that leaves the PC.

### Phase 0: the truth (reading only)
No file is created, changed or deleted, nothing is installed, no commit. The report has:

- A. a picture of how a request really runs, followed through the calls
- B. every important file by language
- C. what each part of the brain is responsible for
- D. what depends on what
- E. **the table of every ability** and the Rust part that takes it over (section 5)
- F. every approval, permission and limit, with the test that proves it today
- G. how the starting point is measured
- H. the shape in Rust, the messages between the parts, the package list
- I. what can break, and what protects against it
- J. the order of the slices, their tests, and the way back

**Stop. Wait for the owner's yes.**

### Phase 1: the starting point
- Record what the old brain does with fixed inputs, as files any language can read. The recorded routes and replies in `tests/fixtures/` are the beginning. Added are plans, model choices, risk decisions, approval questions, context, memory reads and writes, agent limits, refusals, the answers on ports 7790 and 9000, start and stop.
- Outside things are stand-ins. No test clicks, sends, deletes, buys or calls a paid model.
- Measure on the owner's PC: start, memory at rest and at work, processor at rest, time inside the brain for a request, for a tool, for a memory search, stopping, coming back after a crash. The internet's time is measured apart.
- The owner approves the numbers the new brain must reach. Proposed: at rest, at most half the memory of the old brain with its Python parts, and no more processor; never slower than the old one in any row; ready to be spoken to at least as soon.

**Gate:** the recordings run against the old brain, twice, with the same result.

### Phase 2: the foundation
The workspace, the plain types, errors, settings (all of `.env.example`), logs without secrets, events, cancelling, an orderly stop, one brain at a time. CI builds it for Windows without AVX.

**Gate:** it starts, does nothing, and stops cleanly on the owner's PC.

### Phase 3: the guard
First of all real parts, because everything goes through it: risk levels, refusals, paths, secrets, sessions, questions and answers, audit.

**Gate:** every recorded risk decision and refusal is the same. Tried and refused: a forged approval, a used one, an old one, one for another action, an answer from a web page.

### Phase 4: thinking
Models and routing with their limits and costs; fixed commands; what works without a model; planning; the task graph; the honest answer.

**Gate:** the same routes, replies, plans and graphs as recorded. It runs as a shadow (section 9) beside the old brain for the owner's normal days.

### Phase 5: memory and context
Facts, forgetting, agent memory, the vault, the cache, the context for a model. It reads and writes the same files in the same form, so that the old brain can go on with them. Always on a copy first; a full backup before the first real use.

**Gate:** on a copy of the owner's memory both brains answer every recorded search the same, and the old brain can still read what the new one wrote.

### Phase 6: hands
The registry, then the tools in groups: reading ones first; then files, git and projects; browser; windows, mouse and keyboard; the camera; skills. The PowerShell scripts end here.

**Gate per group:** the recorded calls, refusals and checks are the same, and the owner has tried the group on the PC.

### Phase 7: agents, goals, self-awareness, repair, and the door
The specialists and their limits, background goals, health, the self-picture, speaking first, problems and repair, and port 7790 for the window. The repair part must now repair Rust code: its rules stay, its tools for building and testing change. That is planned on its own.

**Gate:** the window and the self-aware layer work unchanged with the new brain. **Node.js is no longer needed.**

### Phase 8: the Python parts
One at a time, each measured on the PC against the old one:

| Part | Now | To be examined |
|---|---|---|
| Speaking | `edge-tts`, offline Windows' own voices | the same service over WebSocket; Windows' voices directly |
| Wake word and hearing | Google's recognition, offline Whisper | the same service; a Whisper that runs in Rust without AVX. **The largest risk on this PC** |
| Vector memory | a small model through FastAPI, port 8000 | the same model through `tract`, inside the brain; the same vectors |
| Screen capture | `mss`, OpenCV, Tesseract | Windows' own capture and text recognition |

A part that hears or speaks worse than today is not switched over.

**Gate:** Python is no longer needed.

### Phase 9: the change-over
The new brain becomes the normal one, first for some days that the owner chooses, with the old one a setting away.

**Gate:** the acceptance table in section 10, each line with its proof.

### Phase 10: clean and quick
Measure, then improve: start, copies in memory, waiting, writing to the slow disk. No check or useful log line is removed for a better number. Only now, and only after the owner's yes, are the old brain, Node.js, Python and their packages removed, and the documents rewritten.

## 9. Two brains, and the way back

`JARVIS_BRAIN_ENGINE` in `.env`:

| Value | What happens |
|---|---|
| `legacy` | the old brain. Stays the normal one until phase 9 |
| `shadow` | the old brain works. The new one gets the same input and only writes down what it would do |
| `rust` | the new brain works |

- **The shadow does nothing:** no tool, no message, no write to memory, no question to the owner, no speech, and no paid model call. It gets the model answers the old brain received.
- What it writes down has no more private content than JARVIS's logs have today. The differences are counted and shown to the owner in plain words.
- Never two brains that act at once. A lock makes sure of it.
- The way back is `JARVIS_BRAIN_ENGINE=legacy` and a restart, with nothing lost. It is tried in every phase from 5 on.

## 10. When it is finished

| What | Finished when |
|---|---|
| Brain in Rust | Every decision is made in Rust, and JARVIS runs on a PC without Node.js and Python |
| Abilities | Every line of the phase 0 table is proved, or the owner struck it out |
| Models, tools, agents, goals | Same as recorded |
| Approvals and permissions | Same or stricter; every attack in phase 3 is refused |
| Memory | Nothing lost or changed; checked against the backup |
| Self-awareness and repair | Same as today, tried on the PC |
| Window, camera, self-aware layer | Work without knowing which brain answers |
| Going wrong | Tested: no internet, a model that is busy, slow or without credit, no Redis, no vector memory, nonsense from a tool, a tool that hangs, a crash in the middle, a broken settings or memory file, a "no", no answer to a question, the same failure again and again |
| Speed and memory | The numbers approved in phase 1 are reached, measured on the owner's PC |
| Way back | Tried, and it worked |
| Documents | Say what is there |

Kinds of tests: each part alone, parts together, the messages on the ports, the recordings, old against new, many things at once, things going wrong, attacks, Windows builds, start and stop, speed. A test that could not run is called that. It is never counted as passed.

**The four words for the state:** COMPLETE (every line above is proved), PARTIALLY COMPLETE, BLOCKED, READY FOR ACCEPTANCE. COMPLETE is not used while anything is missing.

**The last report has:** what changed; the picture of the new brain; what is in which language and why; old against new for every ability; the measurements; the security proof; the test commands and their results; packages gone and kept; how to go back; what is left; one of the four words.

## 11. What is known to be difficult

| Risk | What protects against it |
|---|---|
| It is large: 73,800 lines, with many small rules that came from real mistakes on this PC | Slices. The comments and the run records in `ai_workflows/runs/` say why a rule is there; they are read before the part is moved |
| 388 tests are written in TypeScript and test inner functions | The recordings of phase 1 are files that both brains can be held against. A test is retired only when its rule is proved in Rust |
| Hearing in Rust without AVX may be slow or worse | Tried early, in phase 0 or 1, as a small experiment, not at the end |
| Some services have no official description (`edge-tts`, the free Google recognition) | The Python code shows how they are spoken to. They can change at any time, today as well |
| Gemini needs a part of its answer sent back unchanged with tool calls | A recorded exchange is a test |
| Two brains and one memory | The lock, and the shadow never writes |
| A mechanical disk | Few small writes; measured on the PC, not on a fast machine |
| The window reads JARVIS's state in one fixed form | `interface/tests/views.json` is a test for both sides |
| JARVIS can repair its own TypeScript code | Planned on its own in phase 7 |
| Features would be built twice | The pause proposed in section 3 |

## 12. How it is reported

Before each step, one sentence on what comes next. Then a short note when a phase starts, something important is decided, a long build or test starts, something blocks, a slice is finished, or the plan changes. In simple English, without repeated questions.

## 13. The sentence that starts it

> Read `docs/implementation/JARVIS_RUST_BRAIN.md` completely. Check the start conditions in section 1 and tell me which are not met. If all are met, do phase 0: read only, change nothing. Bring me the report A to J and the open questions of section 3, then stop and wait for my yes.

## 14. The last step: this file is deleted

The owner's decision (2026-12-28): when the plan is complete and everything is confirmed, this file goes. In this order:

1. Every line of the table in section 10 is proved, and the state is COMPLETE.
2. The owner has used the new brain on the PC and says that it works.
3. What must stay known is moved to a lasting document, `docs/RUST_BRAIN.md`: the shape of the brain, the last report, how to go back, and what was decided.
4. The owner is asked one last time, and says yes.
5. This file is deleted, and the line that points to it in `JARVIS_NEXT_FEATURES.md` too.

It is not deleted earlier: not when a phase is finished, not when only the tests pass, and not when something is still open.
