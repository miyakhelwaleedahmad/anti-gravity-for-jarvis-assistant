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

## Piece 3a: JARVIS's own Chrome (`interface/hands/src/browser`)

| Part | Does | Takes over from |
|---|---|---|
| `chrome` | finds, starts and closes JARVIS's own Chrome, and knows it from every other browser | `control/jarvisChrome`, `perception/chromeProfile` |
| `line`, `page` | speaks to Chrome (the DevTools protocol), only on this PC, with fixed scripts | `perception/cdpClient`, `perception/cdpScripts` |
| `tabs`, `refs` | what is open, which tab is meant, what a page says, names for its elements | `perception/browserState`, `tabResolver`, `browserRefs` |
| `act` | go, click, type, choose, scroll, tabs, pictures, files; each looks before and after | `control/browserAgent` |
| `choice` | which browser a request is for | `core/browserChoice` |
| `tools` | `browser_state`, `browser_read_page`, `browser_page_structure`, `get_browser_tabs`, `is_tab_open`, `browser_navigate`, `browser_tab`, `browser_click`, `browser_type`, `browser_select`, `browser_scroll`, `browser_screenshot`, `browser_download`, `browser_upload`, `control_browser` | `core/tools/browserTools`, `browserActionTools`, skills |

The scripts that run in a page are the same words as before. `tests/brainBrowserTest.ts` compares them, so that a change on one side
is noticed.

### Checked

- `browsing.jsonl` is new: 100 steps in a real Chrome on fixed pages, made with today's tools. The Rust tools do the same steps and
  answer the same, but for the differences below. They need 7 seconds, today's tools 17 (most of both is waiting for Chrome).
- Tests for what the recording does not show: JARVIS uses only its own Chrome and says so; two requests at once start one Chrome; the
  last tab; a sensitive tab and the whole Chrome only after a yes; a web page that sends JARVIS on to a router at home; no Chrome, a
  Chrome that ends at once, one that does not answer; another browser on the port of JARVIS's Chrome; a line that leads away from
  this PC.
- The whole test program 54 times, six at a time on a busy PC: no failure.
- Rules broken on purpose: 71. The tests noticed 36 at once and 28 more after new tests. The other seven: five second nets behind
  another check, one that only a busy PC shows, and one that gives Chrome its own way of downloading back.

One weakness came up there and is gone: Chrome answers before its first tab is on the screen, and JARVIS then asked "Which tab, sir?"
instead of opening the page. On a slow PC that would have happened often.

### Different on purpose

- **What was typed into a password, code or card field is not told to a model when a form puts it into the address.** The old brain
  gave `?pw=…` to the model after Enter in such a form.
- The choice of the browser counts for reading too. The old brain read JARVIS's own Chrome when the owner's everyday Chrome was meant,
  and could answer "no" to "is YouTube open?" from the wrong browser.
- `control_browser` with "close" and no name does nothing. An empty name matched the tab on the screen.

### Not in it yet

- YouTube, a search on a site, pages in the everyday Chrome, Obscura and the setting for the default browser (piece 3b).
- **Not tested:** the owner's PC and real web pages.

## Piece 3b: searches on the screen, YouTube, the everyday Chrome, Obscura (`interface/hands`)

| Part | Tools | Takes over from |
|---|---|---|
| `browser/search`, `browser/everyday` | `site_search`, `youtube_search`, `browser_settings`; showing a page in the owner's own Chrome | `core/tools/youtubeTools`, `core/everydaySearch`, `control/everydayChrome`, `core/tools/browserSettingsTool` |
| `browser/youtube` | `youtube_play`; results, the best one, whether it really plays | `control/youtubeControl` |
| `obscura` | `obscura_browse`, `obscura_read`, `obscura_wait`, `obscura_view`, `obscura_tabs` | `control/obscura/*`, `core/tools/obscuraBrowserTools` |

Obscura is spoken to directly, with lines of JSON, and without another package. Its 22 reviewed tools are data now
(`obscura/allowed.json`); a test holds them against the list of Obscura v0.2.9. It runs in a cage, so it ends with JARVIS.

### Checked

- `searching.jsonl` is new, with 247 cases: Obscura's tools with the stand-in of today's tests, what goes wrong with it, searches in
  the everyday Chrome, addresses, names of results, the setting. All the same but for the differences below.
- `watching.jsonl` is new: 18 steps with a stand-in for YouTube that has real videos of silence, in a real Chrome.
- Tests for what the recordings do not show: Obscura ends after a while without work, stays off after three crashes, does not end by
  itself, answers nonsense, is not there; an agent shows the owner no page; no key goes to Chrome or Obscura.
- Rules broken on purpose: 50. The tests noticed 34 at once and 9 more after new tests. The other seven are second nets, or the same
  thing written in another way.
- On GitHub's Windows the browser works in a real Chrome. Two things came up only there: Windows takes two seconds to say that nobody
  is on a port, so a Chrome that had ended was taken for a busy one; and Chrome does not take a folder written with "/". Both are gone.

### Different on purpose

- "Pause" on a page without a video says so. The old brain said "paused", and that it had checked it.
- After a search on YouTube the results are read from the new tab. The old brain looked for the tab by the words, and read the tab of
  "python tutorial" for "python".
- When Obscura stops in the middle of a search, the owner hears why, without the words "TIMEOUT (outcome unknown)".
- Chrome has 45 seconds to start and not 20.

### Not in it yet

- **Not tested:** the owner's PC, the real YouTube, the real Obscura.

## Piece 4: windows, apps, keyboard, mouse, programs, files (`interface/hands/src/steer`, `interface/pc`)

| Part | Tools | Takes over from |
|---|---|---|
| `steer/apps`, `steer/app`, `steer/open` | `control_app`, `open_app` | `control/appMatch`, `control/appController`, `skills/automation` |
| `steer/window` | `control_window` | `control/windowController` |
| `steer/input` | `control_keyboard`, `control_mouse` | `control/keyboardController`, `control/mouseController` |
| `steer/process`, `steer/system` | `control_process`, `control_system` | `control/processController`, `control/systemController`, `control/adminController` |
| `steer/file` | `control_file` | `control/fileController` |
| `steer/elements`, `steer/picture` | `ui_elements`, `ui_action`, `screenshot`, `clipboard` | `control/uiAutomation`, `control/uiRefs`, `control/desktopControl` |
| `pc/{desk,input,clip,programs,picture,elements}` | none; what Windows itself is asked and told | `control/*.ps1` |

No PowerShell is started any more, but for a command of the owner in PowerShell. Whether something may be done is the guard's to say,
before the call. A tool asks only what the owner could not see then: which windows, which program.

### Checked

- `steering.jsonl` is new, with 388 cases on made-up desktops: 180 names, 168 calls, 31 times `open_app`. All the same but for the
  differences below.
- Tests for what the recording does not show: whether it worked is looked at afterwards (gone, hidden, still open, in front, running);
  the owner's yes is asked for once, and again when the call did not show which window or program it is; keys in any order; a key that
  is not known; passwords in other programs; what a link leads to; a command that fails or is stopped.
- Under Wine, and on GitHub's Windows: a window of the test's own is moved, closed, clicked, typed into and photographed; a program is
  started and ended. The buttons of a window (UI Automation) are missing in Wine: only GitHub's Windows tries them.
- Rules broken on purpose: 86. The tests noticed 69 at once and 16 more after new tests. The last one is a second net behind another
  check.

### Different on purpose

- An app that is closed to be started again is closed once, also when the start fails.
- A window of an unknown program is asked about also when it was named by its title. It may be a browser.
- `control_process` asks again when the program has another name than the one that was said ("note", and Notepad runs).
- Nobody is asked about a file that is not there. A folder that is not there is not "deleted", and `delete_folder` deletes no file.
- Moving a window leaves its size, and resizing leaves its place.
- Many more keys are known. One that is not known is refused: the old brain said "Pressed" and did nothing. A key combination is
  dangerous in any order and also with "control" for "ctrl"; Ctrl+F4 is one too.
- A place that is on no screen is refused. A small number for the wheel means its steps.
- A command that ends with a fault is a failure. The old brain said "success" and gave the fault as text.
- A launcher that fails is said by `control_app` too.
- `network_status` no longer tells the hardware addresses of the network cards to a model.
- `restart_jarvis` says that it cannot do it. The program has no parts to restart until everything is in one (phase 10).

### Not in it yet

- **Not tested:** the owner's PC, and real programs.

## Piece 5: the camera, documents, models, JARVIS itself, and all tools together (`interface/hands`)

| Part | Tools | Takes over from |
|---|---|---|
| `eyes` | `look_through_camera`, `take_photo`, `owner_face` | `core/tools/cameraTool`, `photoTool`, `faceTool`, `core/onlineEyes` |
| `documents` | `ingest_documents`, `search_documents` | `rag/` |
| `own` | `list_capabilities`, `model_settings`, `deep_search`, full control mode, what the PC and JARVIS are like now | `capabilityTool`, `modelSettingsTool`, `skills/*` |
| `models/selection` | none; which model each specialist uses, and the owner's command for it | `core/modelSelection` |
| `all` | every tool of the list in one registry, and what the guard is told of them | `core/toolCatalog` |

80 of the 91 tools are in Rust now. The other 11 belong to parts of phase 7: the agents, the goals, the self-picture and the repair. A
model is not offered a tool that is not there.

### Checked

- `eyes.jsonl` is new, with 134 cases of the camera program and the online models, both made up: no camera, no cost. `rest.jsonl` is
  new, with 68: documents in pieces, taken in and found; the models shown, chosen and reset; what JARVIS can do.
- Tests for what the recording does not show: two questions at once are one look; no agent, goal or repair turns the camera on; no
  rule of the owner sends a picture; a key in the answer of a model is not said and not written down; a document that is too large,
  a stop in the middle, a list from another time.
- Rules broken on purpose: 130. The tests noticed 78 at once and 41 more after new tests. The other 11 are second nets, or cannot be
  tried here (Chrome ends while it is asked for its tabs).
- Under Wine: all of it but the camera itself.

### Different on purpose

- "I learned your face" is no answer to "who is it?". The old brain took it for one.
- One document that is refused says why. The old brain said "nothing could be ingested".
- A link in a folder of documents is not followed: it can lead out of JARVIS's folder.
- `model_settings` only shows. Choosing a model is the owner's own command and never a model's.
- More time for full control mode needs a new yes.
- "Cancel" says when nothing is running.
- The state of the PC is read when it is asked for. The addresses in it are without what was typed into a form. Windows that could not
  be read are said to be not read, not "none".

### Not in it yet

- **Not tested:** the owner's PC and its camera with the Rust brain, and online models.
- Nothing uses the registry yet. The brain program gets it with phase 7.
