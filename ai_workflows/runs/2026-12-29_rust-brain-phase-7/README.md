# Rust brain, phase 7: agents, goals, self-awareness, repair, and the door

## 01 Request

The owner, 2026-12-28: complete each phase and merge it when it is done. Phase 7 is what JARVIS does without being asked each time, and
what it knows of itself (`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8). **Nothing changes for JARVIS as the owner uses it.**
The old brain still has its own agents and goals.

It comes in pieces: 1 the agents; 2 the goals; 3 health, problems, the self-picture, speaking first; 4 the door for the window (port
7790); 5 repair; 6 all of it together in the brain program.

## Piece 1: the agents (`interface/agents`)

| Part | Does | Takes over from |
|---|---|---|
| `crew`, `task` | makes a specialist or a helper, runs its work within its limits, stops it, puts its work away | `core/agents/agentManager`, `taskManager`, `types`, `events` |
| `roles`, `scope`, `split` | the seven specialists and their helpers, what each may use, when a helper is worth it | `core/agents/specialists`, `permissions`, `spawnPolicy` |
| `limits`, `places` | how much they may use, how many work at once | `core/agents/config`, `semaphore` |
| `board` | what they found, where, and what the sources say differently | `core/agents/workspace` |
| `work/*` | what each kind does: searching, news, numbers, memory, tools, checking another one's result | `core/agents/behaviors/*` |
| `told`, `hand` | what the owner hears, and the three tools (`delegate_task` and the two beside it) | `core/agents/jarvisAgents` |

## Piece 2: the goals (`interface/goals`)

| Part | Does | Takes over from |
|---|---|---|
| `life`, `book` | a goal and its tasks; the same file as before (`data/runtime/goals.json`); fields it does not know stay in it | `core/goalLifecycle`, `goalManager` |
| `run`, `when` | what runs now, what waits, what comes again, what was missed | `core/goalRuntime`, `goalSchedule` |
| `plan`, `check`, `recover`, `learn` | the plan, whether it is reached, what a failure leads to, what is learned | `core/goalPlanner`, `goalVerifier`, `goalRecovery`, `goalLearning` |
| `work`, `hand`, `told` | gives a task to a specialist; `goal_create`, `goal_status`, `goal_control` | `core/goalExecutor`, `goalTools` |

Also new: the name of a failure (`base/signature`) and Jev's yes or no (`models/jev`, off as before).

## Piece 3: health, problems, now, and who speaks first (`interface/health`)

| Part | Does | Takes over from |
|---|---|---|
| `ledger`, `check` | what each part did last, and what JARVIS says to "check yourself", "how are you", "why are you stuck" | `monitoring/healthLedger`, `core/selfCheck` |
| `problems`, `place`, `mirror` | one entry for each problem, where in the code it was, its note in the vault; the same files as before (`data/repairs`) | `core/issueStore`, `sourceLocation`, `obsidianMirror` |
| `relations` | which problems belong together, and what may be behind them | `core/issueRelations` |
| `heal`, `own` | a voice program is started again and tried; the owner's commands; healing in a quiet hour | `core/repairRun`, `selfHeal*` |
| `improve` | what is worth repairing, and whether a repair helped | `core/improvements` |
| `now`, `picture`, `first` | one picture of the PC and the task; what the self-aware layer concluded; when JARVIS speaks first | `core/worldState`, `nowPicture`, `scene`, `selfPicture`, `firstWords` |
| `hand` | `self_check`, `self_repair`, `improvements`, `speak_first` | `core/tools/self*` |

## Piece 4: the door (`interface/door`)

Port 7790, on this PC only: the page of the owner, the native window and the self-aware layer. The same addresses, answers and keys
as `system/controlCenter`, `interfaceFeed` and `mindFeed`. The real window and the real layer were run against it in a test.
`axum` is the web server the owner approved; seven small packages came with it.

## Piece 5: a fix for JARVIS's own code (`interface/repair`)

`propose_code_repair` now also for Rust. The rules stay as they were: only after the owner's **typed** yes, in a copy beside JARVIS's
folder, on a branch of its own, looked at by a second model, never merged.

| Part | Does | Takes over from |
|---|---|---|
| `paths` | what no repair may write to | `core/worktreeExecutor` |
| `patch` | reads the patch; finds ways in which it only makes a test pass | the same, and `core/codeRepair` |
| `copy`, `tries` | the copy, and the tests in it: `tsc` and `runAll` for TypeScript and Python, `cargo test` and `cargo check` for Rust | the same |
| `mend`, `hand` | the steps, at most two tries, and the tool | `core/codeRepair`, `core/tools/codeRepairTool` |
| `compare` | the version before and after, by tests no repair may change | `core/compareVersions` |

- **Protected Rust files.** The owner's list of protected files names files of the old brain. The Rust parts that do the same work are
  protected too (`PROTECTED_RUST` in `paths.rs`): guard, core, models, tools, agents, memory, pc, voice, brain, repair itself, and single files
  of others. Nor may a repair change the recordings in `tests/recordings/`, or a file that says how Rust is built. The owner may shorten
  or lengthen this list.
- **A crash in Rust is now a problem with a place.** Before, it had no kind, and no repair would ever have begun for it. A crash inside a
  tool is a failure of that one call, and JARVIS goes on; before, it would have ended all of JARVIS. Anywhere else JARVIS saves and ends,
  as before, and what broke stands with its problems at the next start.

## Piece 6: all of it together (`interface/voice`, `interface/brain`)

| Part | Does | Takes over from |
|---|---|---|
| `voice/line` | port 9000, where the Python voice programs connect; the token first, and never a web page | `bridge/nodeBridge` |
| `voice/mouth`, `online` | what JARVIS says, one after the other, until each is over; the voice from the internet | the same, `core/conversationBus`, `core/tts` |
| `voice/ear`, `words` | who has the microphone; JARVIS's own voice coming back; a second question without "Jarvis" | `jarvis.ts`, `core/voice*`, `listenSession` |
| `voice/programs` | starts the voice programs, starts them again, and gives up after four breaks | `self_healing/selfHealingManager` |
| `brain/house` | puts all parts together, starts and ends them in order; the typed commands, the screens of the window, port 9001 | `jarvis.ts` |
| `brain/house/rounds` | copies of the memory and the goals, a voice file that was changed, a watch on its own load | `system/backupRestore`, `self_healing/fsWatcher`, `monitoring/resourceMonitor` |

With `JARVIS_BRAIN_ENGINE=rust` in `.env` the Rust program is all of JARVIS but the Python voice programs. **It is not set, and the owner
decides when.** Without it the old brain works, as always. `jarvis-brain copies` and `jarvis-brain back …` list the copies and put one back;
the old brain had no command for that.

## Checked


- `health.jsonl` (42 stories), `related.jsonl` (60 mixes of problems), `now.jsonl` (17) and `door.jsonl` (17) are new recordings of
  today's brain. The Rust parts answer the same, but for what stands below.
- 42 tests in the two crates pass on Linux, and as Windows programs under Wine.
- **All of JARVIS from outside.** `outside.jsonl` plays the whole program: 28 scenes of the voice, the 17 pages of the window, the memory
  and the end. The Rust program is started as it is, with stand-ins for the voice programs and the models, and says, hears and asks the
  same. So it does as a Windows program under Wine.
- **Measured** with `pnpm run measure`, old against new, one after the other on the development machine, three starts each: ready after about 0.5 s
  instead of 3.1 to 4.0 s; at rest 23 MB instead of 216 MB for the brain, and 0.06 % of one core instead of 1.6 %. JARVIS's own part of an
  answer is 1 to 28 ms instead of 5 to 22 ms, so nobody will hear a difference. The voice programs are not counted. **The owner's PC is not measured.**
- **The way back was tried.** Today's brain wrote facts, the talk, a goal and a problem; the Rust program ran on that folder and ended; today's
  brain read all of it again, the same. An unfinished request was "paused", as when today's brain ends. With invented facts, on the
  development machine.
- `voice.jsonl` (388) and `repair.jsonl` (167) are new recordings of today's rules. The Rust parts answer the same, but for what stands
  below.
- A repair was tried with the real `git` and `cargo`, and one of TypeScript with the real `tsc` and `tsx`; only the two models were played.
  The owner's folder stayed as it was each time. **These tests need `git`, `cargo` and JARVIS's packages; under Wine they are not tried.**
- 32 tests of the voice, 15 of the repair and of crashes, 19 of the program. All pass on Linux; under Wine all but the ones named above
  and the ones that need Python.
- **Rules broken on purpose.** Voice: 131 rules, 56 noticed at once, 109 with the new tests, 22 not. Repair and crashes: 73 rules, 59 noticed at
  once, 69 with the new tests, 4 not. Those 4: a second look at a path the first look refuses already; a problem that is marked as waiting twice;
  where `cargo` puts what it builds; and that the link to the packages goes before the copy does. The last one only matters on Windows; the
  test that the packages are still there runs on GitHub's Windows, and the rule was not broken there.
- Found by these tests and repaired: the comparison of two versions took the tests of the first for the second, because of how `cargo` sees
  that a file is new; an old "stop" would have cut off newer words when the voice program came back; with a wrong clock on the PC the
  newest copy of the memory would have been removed as the oldest.
- Rules broken on purpose: in health 147, 92 noticed at once (one of them only because it could not be built)
  and 45 more after new tests; 10 are not noticed. In the door 62, 49 at once
  and 6 more; 7 are not noticed. What is left is a second net: a key is taken out twice, an empty key can never be the right one.
- The first round for health was worth nothing: the unbroken copy failed, because an answer depended on how long the path of the folder
  is. The recording and the test do not depend on it any more, and the round stops when the unbroken copy fails.
- `delegated.jsonl` is new: 70 tasks for the specialists, from the first plan to the report, made with today's agents. The Rust ones say,
  ask and find the same, but for the differences below. The tools and models are made up.
- `pursued.jsonl` is new: 45 goals from the owner's words to their end, on a clock that is turned by hand. The same, but for one
  sentence below.
- `goals.jsonl`: 131 of its 144 answers are held against Rust. The other 13: ten times a rule nobody asks for any more, three times an
  input that Rust cannot be given at all.
- `research.jsonl`: the 14 answers of the board are held against Rust. The other seven are about the order of places (a test of its own),
  Jev's settings and the PC in words; those are not compared.
- 72 tests in the two crates. All of them pass on Linux and as Windows programs under Wine.
- Rules broken on purpose: in the agents 111, 60 noticed at once and 37 more after new tests; one more turned out to do nothing and is
  gone; 13 are not noticed. In the goals 114, 62 at once and 46 more after new tests; 6 are not noticed. What is not noticed is a second net
  behind another check, or a small line in a report ("only the start of the README was read").
- One test took the PC's own time zone for the recorded one. Only Wine showed it. It is fixed.

## Different on purpose

- What the agents wrote to each other as messages and notes is not kept: nobody read it.
- A model with a name that moves ("latest") counts as not known. A check by "another model" is then refused, and no list is loaded for it.
- A task that was stopped still puts away what it had.
- A new lasting goal says "I am starting on it now". The old brain gave a time for the first run that was already over.
- Left out, because nothing uses them: joining two goals, a queue by importance, counts, waking a goal by the name of an event.
- JARVIS does not look whether another JARVIS holds a goal: there is only one, and the brain program sees to that when it starts.

- A repair that is stopped leaves its problem open. The old brain left it "REPAIRING" for ever, and no later success closed it.
- "Duplicate" without the name of the other problem is refused, and nothing changes. The old brain refused it and changed it.
- With only refusals written down, "self-heal now" says that nothing here can be repaired at runtime. The old brain said that no issue is
  recorded.
- A self-check asks Windows itself whether windows can be seen, and not PowerShell.
- "It failed the last time" instead of "1 times in a row", and "?" instead of "undefined" for memory nobody knows.
- An error of the Rust programs has a place in the code too.
- Two subjects proposed at the same moment cannot both be the last of the day.
- Questions the window holds open end when JARVIS ends.

- Orders to the wake-word program are not sent twice.
- While JARVIS still speaks, the time in which no "Jarvis" is needed does not begin.
- When the hearing program goes away while it listens, JARVIS knows at once, and not after 35 seconds.
- `http://127.0.0.1:9001/health` has five parts. Three of the eight were never filled.
- A Python package that is missing is written down as a problem. JARVIS does not install it by itself any more.
- Redis is not used by the Rust brain, and is shown as away.
- Of a patch: removed lines that begin with "--" count too; time limits, tests and `unsafe` are looked at in Rust as well.
- When two versions are compared, a repair that changes Rust is held against every Rust test that was there before.
- "Stop" while a repair waits for a model ends it at once, and nothing half stays.
- The voice file of the screen program (`vision/`) is not watched, as before; a changed file of the brain itself needs a new start.

## Seen in today's brain, and kept until the owner decides

- A task that ended at the limit of its steps is told as "has finished", 0.7 sure.
- A goal that did not reach what was asked, and is resumed, fails again at once without new work.
- "Open notepad" as a goal without the screen goes to the research specialist, who cannot do it.

## Not in it yet

- The door for other agents (`core/agents/a2a`, off by default) is not built. Whether it is still wanted is a question for the owner.
- The shadow (the new brain beside the old one, only writing down what it would do) needs lines in two protected files, and so the owner's yes.
- **Not tested:** the owner's PC, a microphone, a loudspeaker, real models, the real web. A repair of JARVIS's own code by a real model was
  never tried.
