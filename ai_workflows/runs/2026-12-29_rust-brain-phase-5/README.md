# Rust brain, phase 5: memory

## 01 Request

The owner, 2026-12-28: complete each phase and merge it when it is done. Phase 5 is the memory: facts, forgetting, the diary, the
notes in the Obsidian vault, and what a model is told of all this (`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8).
**Nothing changes for JARVIS as the owner uses it.** The old brain still answers, and only it writes the memory.

## 02 What was built (`interface/memory`)

| Part | What it does | Takes over from |
|---|---|---|
| `store` | facts and the talk in `memory/jarvis_memory.json`: remembering, replacing, fading, forgetting, the archive | `memory/memoryManager` |
| `rules`, `polarity` | which fact replaces which, how well one answers a question, yes and no | `factRules`, `factPolarity` |
| `index` | the search by meaning, still the Python program on port 8000 | `vectorMemorySupervisor`, the client part |
| `diary` | what happened, `data/episodes.jsonl`; the tasks of a day | `agentMemory` |
| `vault` | reading and writing notes in Obsidian, and what waits while the drive is away | `vault` |
| `notes`, `spaces` | where a note goes, new spaces, lessons, the log of a day, search | `secondBrain` |
| `likings` | likes and dislikes in stories, poems and jokes | `memoryIntelligence`, the keeping part |
| `context`, `keeper` | what a model is told, and the memory as a request sees it | `unifiedContextBuilder` |

- The files are the same, in the same form. What this version does not know in a file is kept. Before the first writing a copy is made
  once (`jarvis_memory.json.before-rust`). A broken memory file stops the start and is not touched.
- `jarvis-brain memory <question>` shows what the new brain finds. It works on a copy that is thrown away and changes nothing.
- One approved package is new here: `sha2`, for the numbers of the notes.

## 03 Checked

- `facts.jsonl` (112) and `memory.jsonl` (14 lives) are the same, but for the talk that is too long (below).
- `notes.jsonl` (52) is the same. It showed only the simplest ways, so `vault.jsonl` is new: 14 lives of a vault in 173 steps, with
  **every file after every step**: new spaces, a drive that is away, the owner's own notes, lessons, likings. All steps are the same
  but for one life (below).
- `tests/rustMemoryFileTest.ts`: the old brain goes on with a file the new one wrote.
- 29 tests for what a recording does not show: a power cut, a broken file, a link that leads out of the vault, a note that is too large.
- 95 rules broken on purpose. 55 were noticed at once, 27 have a new test and are noticed now, 4 were not needed and are
  gone. 9 are a second net behind another rule (a second look at a link, a limit another limit already keeps).
- The tests also ran as Windows programs under Wine.

## 04 Different on purpose

- A long talk is put into the summary once. The old brain keeps the whole of it in its memory and adds a summary of the same lines again with
  every new sentence, until the next start.
- The same question within a minute gets the memory as it is now, and not as it was the first time.
- A task that went well at once is in the diary too, so "what did I do yesterday" knows it.
- A liking with quotes in it ("I like "dark" stories") can be read back. The old brain says that it could not confirm it, and makes a new
  note each time.
- A note that is too large to read is left alone. The old brain takes it for a missing one and writes over it.
- A damaged line among the waiting notes does not hold back the others.
- An answer waits two seconds at most for the notes.

## 05 Not in it

- **The owner's own memory was not used.** To compare both brains on a copy of it needs the owner's PC (the gate of this phase).
- Redis: the old brain uses it only as a short-lived copy of what is in the file. The new one works without it. The package `redis` is
  not approved, and I see no need for it.
- Neo4j: switched off by default today. Relations are kept as facts. The owner decides whether it is wanted.
- The questions to the owner before a relation is kept, and the tools `search_memory`, `forget_memory`, `save_relation` and
  `memory_brain`: with the hands (phase 6).
