# What the brain decides, recorded

Phase 1 of the Rust brain (`docs/implementation/JARVIS_RUST_BRAIN.md`). Today's brain got fixed inputs, and its answers are
here as plain files. The brain in Rust must give the same answers. An answer that differs is a mistake, or a change the
owner knows about.

One line of JSON for each input: `{"in": …, "out": …}`.

| File | Answers | What it holds | Compared on |
|---|---|---|---|
| `patterns.jsonl` | 1,438 | every word rule (regular expression) of JARVIS, and what it finds in every text the tests know, as a sum | every system |
| `settings.jsonl` | 86 | how the lines of an `.env` file, numbers and switches are read | every system |
| `words.jsonl` | 3,962 | every sentence the tests know: cleaned, fixed command, tools offered, 25 other rules about words | every system |
| `moments.jsonl` | 374 | sentences whose meaning depends on the moment: an open offer, the last reply, the browser in use, the mood, the time zone | every system |
| `commands.jsonl` | 520 | commands: class, hidden meaning, allowed, asked, refused | Windows |
| `addresses.jsonl` | 365 | web addresses and names of apps, by who asks | Windows |
| `labels.jsonl` | 213 | what the words on a button make of a click | every system |
| `paths.jsonl` | 1,038 | paths: approved folders, protected, secret, programs | Windows |
| `risk.jsonl` | 668 | every tool and action, and calls whose arguments change the level | Windows |
| `questions.jsonl` | 31 | the question before a risky action, shown and said, and what may answer it | every system |
| `answers.jsonl` | 79 | spoken words as yes, no or neither | every system |
| `covered.jsonl` | 22 | whether a yes also answers a question inside the same call | every system |
| `secrets.jsonl` | 54 | keys and passwords in a text | every system |
| `remote.jsonl` | 30 | a request from another device (switched off today) | every system |
| `requests.jsonl` | 61 | whole requests, 250 sentences: what the model is asked, which tools run, what the owner is asked, what is said, through which states, what becomes of the goal | every system |
| `plans.jsonl` | 60 | plans: which steps wait, how they run, how a failure is read and what is done about it | every system |
| `replies.jsonl` | 432 | what may be said: a claim held against the steps, a reply spoken in pieces, results in words | every system |
| `tools.jsonl` | 91 | every tool as a model sees it, what JARVIS knows about it, which arguments are refused | every system |
| `registry.jsonl` | 28 | every way a call of a tool can go, with made-up tools: refused, asked about, tried again, given to another tool, too slow, checked, counted | every system |
| `facts.jsonl` | 112 | facts: which one replaces which, how well one answers a question, preferences in a sentence | every system |
| `memory.jsonl` | 14 | a life of facts: remembered, found, faded, forgotten; and the memory put before a model | every system |
| `notes.jsonl` | 52 | notes in an Obsidian vault: where one goes, what the file holds, what is found again | every system |
| `vault.jsonl` | 173 | whole lives of a vault, with every file after every step: new spaces, a drive that is away, the owner's own notes, lessons, likes and dislikes | every system |
| `agents.jsonl` | 287 | which tools each kind of agent may use, when work is split, the limits | every system |
| `goals.jsonl` | 144 | goals: allowed changes, what a failure leads to, plans refused, when something runs again | every system |
| `research.jsonl` | 21 | what agents write down for each other, and who waits for a place | every system |
| `delegated.jsonl` | 70 | tasks for the specialists, from the first plan to the report, with made-up tools and models | every system |
| `pursued.jsonl` | 45 | goals from the owner's words to their end, on a clock that is turned by hand | every system |
| `health.jsonl` | 42 | what becomes of a failure: written down, looked into, healed, solved, or shown as something to repair | every system |
| `related.jsonl` | 60 | which problems belong together, and what may be behind them | every system |
| `now.jsonl` | 17 | the picture of the PC and the task, and when JARVIS speaks first | every system |
| `door.jsonl` | 17 | the port for the window and the self-aware layer: who gets in, and every answer | every system |
| `voice.jsonl` | 388 | JARVIS's own voice coming back, how long a text takes to be said, the voice from the internet | every system |
| `repair.jsonl` | 167 | what a repair of JARVIS's own code may change, and how its patch is judged | every system |
| `meaning.jsonl` | 53 | a text in the pieces the small model knows, and what it means in numbers; made by `tests/record/meaning.py`, by hand | every system |
| `doing.jsonl` | 179 | tools at work: files, the web with a stand-in server, what the hands are told, settings | every system |
| `thinking.jsonl` | 244 | calculations and small analyses, the tasks of a day, the tools that remember, find and forget, comparing two texts | every system |
| `looking.jsonl` | 125 | what the PC has and shows, project scripts, commands, why an application does not work | not on Windows (its commands ran in a Unix shell) |
| `browsing.jsonl` | 101 | JARVIS in a real Chrome on fixed pages: reading, clicking, typing, choosing, tabs, files (`tests/brainBrowserTest.ts`) | where there is a Chrome |
| `watching.jsonl` | 18 | YouTube in JARVIS's own Chrome, with a stand-in that has real videos of silence | where there is a Chrome |
| `searching.jsonl` | 247 | a search on the owner's screen, Obscura (a stand-in), the everyday Chrome, the default browser | not on Windows (its stand-ins ran on a Unix system) |
| `steering.jsonl` | 388 | windows, apps, programs, keys and files on desktops that are made up: which window a name means, what is asked, what is refused, what is opened | not on Windows (its desktops were made up on a Unix system) |
| `eyes.jsonl` | 134 | the camera tools with a camera program and online models that are made up: what is said, what is asked, what is sent | everywhere |
| `rest.jsonl` | 68 | documents in pieces, taken in and found; the models of the specialists; what JARVIS can do | not on Windows (its folders were read on a Unix system) |
| `git.jsonl` | 27 | git in a small repository of its own | where there is git |
| `outside.jsonl` | 75 | **the whole program from outside** | every system |
| `models.jsonl` | 73 | which model is asked, who answers when one fails, the exact text sent to each provider | every system |

`phrases.json` and `inputs.json` are the inputs, collected from the tests that existed on 2026-12-28; `texts.json` has the
texts for the word rules that no sentence looks like.

The Rust brain is held against these files by its own tests: `interface/base/tests/`, `interface/guard/tests/`,
`interface/core/tests/`, `interface/models/tests/`, `interface/tools/tests/`, `interface/memory/tests/`,
`interface/hands/tests/`, `interface/agents/tests/`, `interface/goals/tests/`, `interface/health/tests/`, `interface/door/tests/`, `interface/voice/tests/`, `interface/repair/tests/` and `interface/brain/tests/`.
`memory-file.json` is no recording: it is one memory file that both brains read and go on with (`tests/rustMemoryFileTest.ts`).

## How to read them

- `<work>`, `<home>`, `<tmp>` stand for the JARVIS folder, the user's folder and the temp folder; `<time>` for a clock time;
  `<id>` and `<code>` for a request's number and its code.
- What is not in an answer was "no" or nothing.
- `risk.jsonl`: `alone` is a call nobody asked for. `owner`, `repair` and `agent` are there only when the answer was different.
  `session`, `ask` and `trust` are the three settings of `JARVIS_LEVEL2_POLICY`; each has the answer at session level 0, 1 and 2.
- `requests.jsonl`: `turns` is the script: what is said, what the model answers, what the tools give, what the owner says to a
  question. `happened` is what JARVIS did with it, in order. `<system prompt>` stands for the text in its first line. `unused`
  counts the model's answers nobody asked for.
- Waiting times between two tries are shortened in `requests` and `plans`; the times themselves are in `core/taskGraphEngine.ts`.
- `secrets.jsonl`: a text in pieces; `["aB3", 35]` is "aB3" repeated to 35 letters. No whole key is in any file, not even an invented one.

## The whole program from outside

`tests/brainOutsideTest.ts` starts a copy of JARVIS in an empty folder, as the owner starts it, and connects stand-ins for
hearing, wake word and speaking to its port. It plays every situation of the voice (`tests/record/scenes.ts`): "Jarvis" alone,
words over the voice, a yes too early, a lost connection, a stranger at the port. Then come the window's port and the end.
Before this, the voice handling in `jarvis.ts` had no test. Nothing in it knows how JARVIS is made, so the Rust brain can take
the same test:

```
set JARVIS_BRAIN_UNDER_TEST=["C:\\path\\to\\jarvis-brain.exe"]        (CMD)
npx tsx tests/brainOutsideTest.ts
```

## Compare and record

```
npx tsx tests/brainRecordingsTest.ts            compare
npx tsx tests/brainRecordingsTest.ts risk       only one
npx tsx tests/brainRecordingsTest.ts --record risk
npx tsx tests/brainOutsideTest.ts               the whole program (45 seconds)
```

Record again only for a change of behaviour that is meant, and look at the difference first. The Windows files are recorded on Windows.
Nothing is opened, clicked, sent or deleted, and no model is asked. The model, the tools, the owner's answers and the
providers' servers are written down in the script of a case; the network is switched off, and the folder is an empty one of its own.

## Mistakes of today's brain, recorded as they are

A recording says what the brain does, not what it should do. The Rust brain copies these only until the owner decides:

- Asked for the weather in two places, JARVIS says only the first.
- A refused command is explained with the pattern that caught it ("/format\s+[a-z]:/i"), read aloud.
- The owner's sentence goes to the model twice: as the last line of the talk and as the question.
- "What does the config say?" with a long file ends in "Done, sir. The result is in the console."
- What JARVIS hears within half a second after it starts to speak is thrown away as its own echo, a real question too.
- A fact from the web that says the opposite of the owner's own word is kept beside it, more than once.
- "JARVIS is online" is written a few milliseconds before the port is open.
- `streamDirectChat` in `core/orchestrator.ts` is never reached: a fixed command answers every greeting before it.
- A model's hidden thinking is spoken in part when its first letters arrive in two pieces ("<thinkswer is 4, sir."). The Rust
  brain does not copy this one.
- A goal for "2027-02-30" is planned for 2 March, without a word about it.
- A model that answers nothing, or only thinks, leaves JARVIS silent: the owner hears nothing at all. The Rust brain says that it
  has no answer, and does not copy this one.
- The same sentence within a minute gets the memory as it was the first time, without what was said since
  (`memory/unifiedContextBuilder.ts`; `invalidateSession` is never called).
- "Write me a poem" ends with a poem and a failed goal: "write" is taken as work, and no tool ran.
- A call of a tool that was not offered, written as text by a model, is read aloud: "{"name":"run command", …".
- After "no" to a question, the goal is kept as one to try again.
- A long talk is summarised again with every new sentence until the next start, so the summary grows and repeats itself
  (`memory/memoryManager.ts`, `addMessage`). The Rust brain does not copy this one.
- A task that goes well at once is not in the diary: "what did I do yesterday" does not know it. The Rust brain writes it down.
- A liking with quotes in it ("I like "dark" stories") is never confirmed, and each time a new note is made. A note of the owner over
  256 KB at a place where JARVIS writes is taken for a missing one and written over. A damaged line among the notes that wait for the
  vault holds back all of them. The Rust brain copies none of the three.
- Three facts of the form "User LIVES_IN …" make a memory space with the name "User", because the word comes up three times.
- `git commit` looks for keys in the first hundred changes only, and not into a folder that is new or into the first commit: a `.env` in
  a new folder is committed. `explain_code` gives a private key (`id_rsa`) to the model. The Rust brain copies neither.
- `run_command` cuts away the first space of an answer: `git status --short` then says "M file" for " M file", which means "ready to
  commit". The Rust brain keeps it.
- A project script gets 20 seconds, although its own setting says ten minutes, and it is not ended then. The Rust brain gives it five
  minutes, the most a tool may have, and ends it with all it started.
- After Enter in a form that puts its fields into the address, the address with a typed password goes to the model
  (`control/browserAgent.ts`). The Rust brain writes `[hidden]` there.
- "Pause the video" on a page without one says "paused", and that it was checked. A search for "python" on YouTube reads the older tab of
  "python tutorial" (`control/youtubeControl.ts`). The Rust brain does neither.
- Only Enter, Escape, Tab, W, F4 and single letters and digits are pressed. For every other key (Delete, Space, Page Down, F5, "esc") JARVIS
  says "Pressed" and presses nothing (`control/win_automate.ps1`). The Rust brain knows them, and refuses a key it does not know.
- When an app is closed to start it again and the start fails, it is closed a second time (`control/actionQueue.ts` tries everything twice).
  Deleting a file that is not there asks the owner twice, and deleting a folder that is not there is told as "Deleted". Moving a window
  makes it 800 x 600, and resizing it moves it to 100, 100. The Rust brain does none of it.
- "F4, Alt" closes a window without the question that "Alt, F4" gets: the order of the keys decides. In the Rust brain it does not.
- Read in the code, and not tried on a PC: a mouse click may fail always (`-Double $false` reaches PowerShell as a text), and so may
  scrolling down (a number below 0 for one that has no sign).
- Words of three letters are not searched in the notes: "tea" finds nothing.
- "Learned" is taken for an answer to "do you recognise me?" (`core/tools/faceTool.ts`). One document that is refused gives no reason, and
  links in a folder of documents are followed (`rag/`). The Rust brain does none of the three.
- A task for a specialist that ended at the limit of its steps is told as "has finished". A goal that did not reach what was asked, and is
  resumed, fails again at once without new work (`core/goalVerifier.ts`). "Open notepad" as a goal without the screen goes to the research
  specialist, who cannot do it.
- A self-repair that is stopped leaves its problem "REPAIRING" for ever, and no later success closes it. "Duplicate" without the name of
  the other problem is refused and done all the same (`core/issueStore.ts`). With only refusals written down, "self-heal now" says that no
  issue is recorded. The Rust brain does none of the three.

## Not in here yet

The timing of an approval (two channels, waiting, the clock) is checked by `approvalGate*`, `voiceApproval*` and
`nestedApprovalTest`. Which branch `git_push` goes to is only recorded for a project without a branch.

What only Windows itself can answer is not a recording: the window list, buttons in other programs, the clipboard, screenshots
(`control/uiAutomation.ts`, `control/desktopControl.ts`, `control/helper.ts`). Their tests with stand-ins stay
(`windowsToolsTest`, `browserContractsB2Test` and others); the Rust parts are tried on the owner's PC.
