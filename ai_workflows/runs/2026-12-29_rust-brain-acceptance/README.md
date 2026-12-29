# Rust brain: how far it is from "finished"

The table of section 10 of `docs/implementation/JARVIS_RUST_BRAIN.md`, line by line, as it stood on 2026-12-29. It is the gate of phase 9.
**State: PARTIALLY COMPLETE.** Nothing here was tried on the owner's PC. The old brain is the one that works.

| What | Proved | Missing |
|---|---|---|
| Brain in Rust | Every decision of the brain is made in Rust, and the program runs without Node.js | Speaking, hearing and the wake word are Python programs. The owner's choice is open (phase 8) |
| Abilities | All 91 tools, and the 65 other abilities of the phase 0 table but for the ones below | Trying them on the PC |
| Models, tools, agents, goals | The same as recorded, but for the differences that the records of phases 3 to 8 name | Real models: only `jarvis-brain models` and the owner can show that |
| Approvals and permissions | The attacks of phase 3 are refused (`interface/guard/tests/attacks.rs`); JARVIS's own voice approves nothing | An approval by voice on the PC |
| Memory | Read, written, and read again by the old brain, with invented facts | The comparison on a copy of the owner's memory |
| Self-awareness and repair | The same as recorded; a repair with the real `git`, `cargo` and `tsc`, the model played | Trying it on the PC; a repair by a real model |
| Window, camera, self-aware layer | The 17 pages of the window have the fields they had | The window itself with the new brain |
| Going wrong | See below | |
| Speed and memory | Development machine: ready after 0.5 s instead of 3 to 4 s, 23 MB instead of 216 MB | The numbers are not approved yet, and nothing is measured on the PC |
| Way back | Tried on the development machine: nothing lost | On the PC |
| Documents | The mission file and the records | They are rewritten in phase 10 |

## Abilities that are not in it

- Neo4j (switched off today) and the port for other agents (A2A, switched off today): the owner decides whether they are wanted.
- `control/rollbackManager.ts`: nothing ever called it. The trash of the file tools is the undo.
- Redis: today only a short-lived copy of what is in the file. The Rust brain works without it.
- A skill that somebody adds as a TypeScript file is not loaded. The skills that are there today are Rust tools.

## Going wrong

"Whole" means the finished program, started as the owner starts it, with stand-ins for the voice and the model.

| Case | Test |
|---|---|
| No internet | whole: `killed_in_the_middle_and_then_without_internet` |
| A model that is busy, slow or without credit | `models/tests/behaviour.rs`, `internet.rs` |
| No Redis, no search by meaning | whole: every scene of `outside.rs` runs without them |
| No voice programs yet | whole: every scene begins before they are there; they leave and come back in the recorded scenes |
| Nonsense in a call of a tool | `tools/tests/registry.rs` |
| Nonsense *from* a tool | **no test of its own.** An answer is text and stays text; whether it worked is looked at afterwards |
| A tool that hangs | `tools/tests/registry.rs`: `a_reading_tool_is_told_to_stop_after_25_seconds` |
| A tool that crashes | `base/tests/broken.rs` |
| Killed in the middle | whole: `killed_in_the_middle_and_then_without_internet` |
| A broken settings or memory file | whole: `damaged_files` |
| A "no", and no answer | `guard/tests`, whole: scenes of `outside.jsonl` |
| The same failure again and again | `tools/tests/requests.rs`, `goals/tests/parts.rs`, `pursued.rs` |

## Found while this was written, and better than today

- JARVIS said "I will remember, sir", and wrote it up to two seconds later. Ended by force in between, the fact was gone. Today's brain
  waits as long. The Rust brain writes first and then says it.
- Two writes of the memory at the same moment could end in the wrong order. Now one waits for the other. No test shows this one: it
  was seen by reading.
- A damaged file of the memory or of the goals stops the start, as today, and is not touched. Now the message says how a copy is brought back.
