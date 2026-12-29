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

## Piece 2: what the PC looks like, project servers (`interface/pc`, `interface/hands`)

| Part | Tools | Takes over from |
|---|---|---|
| `pc` (a new crate) | asks Windows itself: windows, programs, ports, processor, memory, disks, network, graphics cards, screens, sound, cameras, installed programs, services; and the cage (a Windows job) for a program and all it starts | `perception/windows_probe.ps1`, `get_windows_state.ps1`, `windowsState`, `windowsProbe`, `systemProbe`, `system/windowsJob`, `processContainer`, `devLauncher.mjs` |
| `looks` | `system_overview`, `get_system_info`, `windows_overview`, `get_open_apps`, `get_active_window`, `is_app_open` | `observationTools`, `windowsTools`, skills |
| `ports` | `dev_status` | `perception/devProbe` |
| `servers`, `dev` | `dev` | `tools/devTools` |
| `diagnose` | `diagnose_app` | `core/diagnosis` |
| `command` | `run_command` | `tools/terminalTool` |

There is no PowerShell in it. The old brain keeps one open and asks it every few seconds, and starts another for each larger question; both
take seconds on a slow PC. Here Windows is asked at the moment of the question. In Wine the longest of these questions took 43 ms; how
long it takes on the owner's PC is **not measured yet**.

`tools/devTools.ts` has 2,099 lines, most of them for a server that is not held together. Here every server is in a cage from before its
first step, so that part is not needed.

### Checked

- `looking.jsonl` is new, with 125 cases: commands, project scripts, ports, pages, last lines, the parts of a PC, open windows, and 22
  pictures of an application that does not work. All the same, but for the differences below.
- Nine tests with real programs in Node: a server started, seen, stopped with all it started and without its neighbour, broken, a port
  of somebody else, "stop" in the middle, a script that is too slow, one that leaves something running, a command. Also as
  Windows programs under Wine, with Windows' own Node.
- The cage: a program and its child end together, by a word, or when the cage is dropped.
- Rules broken on purpose: 67. The tests noticed 35 at once and 18 more after new tests. The other 14: six second nets behind another
  check, five limits of how much is kept or listed, one that only Wine shows, one for a port that closes late, one for colours.

Two mistakes of mine came up there and are gone: a server's output broke the watcher, and a server that had just crashed was told as
"runs but does not answer" on a busy PC.

### Different on purpose

- **A server that cannot be held together is not started.** The old brain starts it all the same and says that it is not protected
  (`JARVIS_DEV_CONTAINMENT=auto`). That was for a package that could be missing. Now it is Windows itself, and the setting is gone.
- `run` gets five minutes, the most a tool may have. In the old brain the call ended after 20 seconds, and the script went on alone.
- Everything a script started ends with it when it is stopped. In the old brain only the first program did.
- `git status --short` keeps its first sign. The old brain cut it away, and "changed" looked like "ready to commit".
- Every window is listed, not one for each program and at most 20. So Store apps are seen (Calculator, Settings).
- A graphics card with more than 4 GB is told as it is. An empty card reader does not hold up the disks.
- `get_system_info` does not tell the names of the PC and its user, as `system_overview` never did. It says the processor instead of
  the version of Node.
- Scripts are listed by name.

### Not in it yet

- `get_system_state`, `get_pc_state` and `get_jarvis_service_status` tell of the browser and of JARVIS's own parts too. They come when
  those are there.
- **Not tested:** the owner's PC. Wine does not say which program holds a port; GitHub's Windows does.
