# 2026-12-26: The self-aware layer, a Rust program

> No protected file changed. Phase 2, part 2 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> Built while the owner was away ("do the work from my side", 2026-12-26).

## 03 Change

- `interface/` is now a Rust workspace. `link/` holds what both programs share (finding JARVIS, plain HTTP to this PC, one
  copy at a time); it was taken out of the window, whose behaviour is the same. `mind/` is the new program.
- `jarvis-mind.exe` asks JARVIS how its own parts and tools did and answers with one word for each: works, worked before,
  fails, blocked, off, never tried. The rules are fixed and in one file (`mind/src/judge.rs`): one failure of a tool that
  has worked does not make it broken, two in a row do; something never used is called neither good nor bad.
- JARVIS starts it with its window (`system/mindProgram.ts`; the shared part of `interfaceWindow.ts` is now
  `system/ownProgram.ts`). `JARVIS_MIND=off` keeps it off. When the program is not there, that is one line in the log.
- The GitHub job `interface` also checks and builds the new program. No check was removed or made weaker.

It uses no AI model, reads its key and nothing else, writes only a lock file, and ends a minute after JARVIS is gone.

## 05 Verification

| Check | Result |
|---|---|
| Rust tests (`cargo test`), lint, format | all pass on Linux, 14 of them new |
| `tests/mindProgramTest.ts` (new), `interfaceWindowTest`, `controlCenterTest`, `mindFeedTest` | pass on Linux |
| The real program with JARVIS's real connector, two minutes | a picture came back, a second copy ended at once, and it ended by itself about a minute after JARVIS closed |
| Cost while nothing happens (Linux) | 3.1 MB of memory, less than 10 ms of processor time in one minute |
| Windows | by the GitHub job only |
| The owner's PC | **not run yet**. The program has to be put into `interface\dist` first |

## Known limits

- What it counted is forgotten when it ends. Keeping it on disk waits for the owner's answer (plan, part D, question 4).
- Nothing shows or says the picture yet: that is part 3.
