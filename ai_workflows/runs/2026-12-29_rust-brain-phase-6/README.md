# Rust brain, phase 6: hands

## 01 Request

The owner, 2026-12-28: complete each phase and merge it when it is done. Phase 6 is what JARVIS does: the tools behind the registry
(`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8). **Nothing changes for JARVIS as the owner uses it.** The old brain still
uses its own tools.

It comes in groups: 1 files, git, the web and memory; 2 what the PC looks like and project servers; 3 the browser; 4 windows, mouse
and keyboard; 5 the camera, the skills and the rest.

## Piece 1: files, git, the web, memory (`interface/hands`)

| Part | Tools | Takes over from |
|---|---|---|
| `files` | `files` | `tools/fsTools` |
| `texts` | `read_file`, `write_file`, `explain_code` | `tools/fileTool`, `skills/coding` |
| `git`, `run` | `git`, `git_push`, `git_overview`; another program with a time limit and without JARVIS's keys | `tools/gitTools`, `perception/gitProbe`, `system/childEnv` |
| `web`, `github`, `weather` | `web_search`, `news_search`, `youtube_trending`, `github_search`, `github_repo`, `get_weather` | `tools/webSearchTool`, `webResearchTools`, `githubTools`, `skills/weather` |
| `data` | `data_tools` | `dataTools` |
| `history` | `action_history` | `historyTool` |
| `remember`, `notes` | `search_memory`, `save_relation`, `forget_memory`, `memory_brain` | `memoryTool`, `secondBrainTool` |

A tool gets its work only from the guard's permit. The tests call each tool through the real guard too.

### Checked

- `doing.jsonl`: the 43 cases with files, 27 with the web and 15 with single files are the same. `git.jsonl`: all 27.
- `thinking.jsonl` is new, with 244 cases: calculations, small analyses, the tasks of a day, the memory tools, which signs a question can
  show, and 45 comparisons of two texts. All the same.
- 28 tests in the new crate. 14 of them are for what a recording does not show: links that lead out, silence, "stop", two calls about
  one fact at once, a forged note in the trash, a text in another writing.
- Rules broken on purpose: 71. The tests noticed 49 at once and 8 more after new tests. The other 14 are second nets: with one of them
  gone, the guard or a check before it still refuses.

### Different on purpose

- **A commit looks at every file.** The old brain looked at the first hundred changes only, and not into a folder that is new: a `.env`
  in a new folder would have been committed without a word. Before the first commit it did not look into staged files either.
- `explain_code` does not read files that hold keys. The old brain refused only `.env`, and gave a private key to the model.
- `read_file`, `write_file` and `explain_code` do not follow a link out of JARVIS's folder.
- `files` does not change a part of a text that is not in UTF-8. The old brain damaged every "é" in such a file.
- In the trash the note is written before the file is moved, so that what lies there can always be brought back.
- A failed web search says the number of the failure ("HTTP 500").
- The question before a fact is kept has as much time as every other question. The old one had 20 seconds.

### Not in it yet

- `find_error`, `lessons` and `unresolved` of `memory_brain`: the list of errors comes with phase 7. Until then the tool says so.
- **Not tested:** the owner's PC, the real web, GitHub's real answers. Nothing uses these tools yet.
