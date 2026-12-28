# Rust brain, phase 0: the report

2026-12-28. Read only: nothing in JARVIS was created, changed or deleted. Read at commit `ba9c3a5`.

## The result in short

**Yes, it can be done, piece by piece.** The strongest reason is a measurement: JARVIS's 302 running files point almost all in one direction. Of 653 connections between the future Rust parts, only 51 point the wrong way, and each is known by name (part D).

| Question | Answer |
|---|---|
| How much code really runs? | 302 TypeScript files, 72,820 lines, and 6 Python files, 3,882 lines. 57 old files in `_legacy/` never run |
| How many abilities? | 91 tools and 65 other abilities. All are in the table in part E |
| Do the Rust packages work for your PC? | A small test program with them builds for Windows, is 5.9 MB, and ran in Windows' stand-in here. Not tried on your PC |
| Hardest part? | Hearing without internet. Everything else is known work |
| How long? | About 45 pieces of work. **Rough estimate: 90 to 140 hours of my working time**, of which GitHub's checks take a large part, plus your tests on the PC and the days in which both brains run side by side |

### The start conditions

| Condition | State |
|---|---|
| Camera pull requests merged | yes |
| New camera parts tried on your PC | **partly**: learning your face worked. Open: recognising you, YOU on the Camera screen, near or far, how many people, "where is my bottle" |
| What failed is fixed | **no**: "take my picture" cannot save the photo. The cause is still unknown |
| You gave the start sentence | yes |

You started the work anyway, and reading could not harm. The two open points go on beside it. They must be closed before the camera tools move (phase 6e).

---

## A. How a request really runs

| Step | What happens | Where |
|---|---|---|
| 1 | "Jarvis, …" is heard. With internet, Google's free service writes it down; a Whisper model on the PC hears the command when you say only "Jarvis" first | `voice/wakeWords.py:518`, `voice/stt.py` |
| 2 | It comes in on port 9000. Is it an answer to a question of JARVIS? Its own voice? Is JARVIS busy? | `jarvis.ts`, from line 498 |
| 3 | The core orchestrator takes it. A newer request ends the older one | `core/orchestrator.ts:290` |
| 4 | Fixed command? Then it runs at once, without a model | `orchestrator.ts:633`, `deterministicRoutes.ts` |
| 5 | Small talk? Then the model answers directly | `orchestrator.ts:2067` |
| 6 | Camera words? Then straight to the camera | `orchestrator.ts:1286` |
| 7 | Otherwise the plan: up to 8 fitting tools, the memory that belongs to it, the state of the PC, then one call to the model | `orchestrator.ts:1286` to `1630` |
| 8 | No model answers? What works without one | `core/offlinePlan.ts` |
| 9 | The plan is checked, and doubts are said before it starts | `reflectionEngine.ts`, `plannerIntelligence.ts`, `selfJudgement.ts` |
| 10 | The steps run, side by side where they can | `taskGraphEngine.ts` |
| 11 | **Every step goes through one door:** known tool, possible on this PC, permission, right arguments, risk, limit per minute, your yes if needed, run with a time limit, check of the real effect | `toolRegistryV2.ts:703` |
| 12 | Something failed? First a known repair, then a new plan, both with limits | `orchestrator.ts:1223`, `1951` |
| 13 | The answer may only say what was checked | `orchestrator.ts:1696`, `actionHonesty.ts` |
| 14 | It is spoken, at most three sentences, and the window shows it | `voice/tts.py`, `system/interfaceFeed.ts` |

**The orchestrator has five jobs in one file of 2,518 lines:** take the request, plan, run, react to failures, answer. In Rust these become five small parts.

## B. Which language does what

| Language | Runs today | What |
|---|---|---|
| TypeScript | 302 files, 72,820 lines | the brain |
| Python | 6 files, 3,882 lines | hearing, speaking, wake word, search by meaning, screen |
| PowerShell | 5 files, 768 lines | windows, mouse, keyboard, screen elements |
| Rust | 70 files, 15,484 lines, with tests | window, self-aware layer, camera |
| TypeScript, never runs | 57 files in `_legacy/`, and `control/inputController.ts` | left from earlier versions |
| Tests | 401 files, 65,765 lines | 65 of them run whole requests; 319 test inner functions |

## C. What each part is responsible for, and how large it is

| Rust part | Files today | Lines today | Holds |
|---|---|---|---|
| `base` | 29 | 5,309 | plain types, settings, logs, events, child programs, problem records |
| `guard` | 22 | 4,500 | risk, permissions, your yes, secrets, paths |
| `models` | 11 | 4,147 | Gemini, backup, choice of model, costs |
| `memory` | 17 | 5,941 | facts, vault, search, cache, documents |
| `windows` | 41 | 8,193 | windows, input, screen, processes, Chrome |
| `voice` | 11 | 2,276 | hearing, speaking, port 9000 (and the Python parts) |
| `tools` | 71 | 12,064 | registry, checks, all tools, skills |
| `self` | 35 | 8,757 | health, self-picture, problems, repair |
| `agents` | 37 | 11,908 | specialists, workers, goals |
| `core` | 14 | 6,848 | **the core orchestrator:** request, plan, steps, answer |
| `door` | 7 | 1,463 | port 7790 for the window and the self-aware layer |
| `brain` | 7 | 1,414 | start, stop, console |

One part more than in the mission file: `base`. Without it every part would need every other one.

## D. What depends on what

```
brain ─► door ─► core ─► agents ─► self ─► tools ─► voice
                                              │  ─► windows
                                              │  ─► memory
                                              │  ─► models
                                              ▼
                                            guard ─► base      (everyone may use guard and base)
```

There are only two small circles between single files today. The 51 connections that point the wrong way are solved like this:

| Today | In Rust |
|---|---|
| The risk engine asks the browser, the screen elements, git and the project servers for facts (5) | The caller hands the facts over. The guard stays alone |
| The approval gate speaks through the voice bridge (1) | It sends an event; the voice says it |
| Memory, models and voice report their health to the self part (6) | They send an event; the self part listens |
| Tools about JARVIS itself, goals and agents sit among the other tools (13) | They live in `self` and `agents` and register themselves |
| The rest (26) | A shared word list or a small function moves to `base` |

## E. Every ability

"Today" says what is proved: *tested* means automatic tests, *seen on your PC* means one of your logs. "Phase" is when it moves.

### The 91 tools

| Tool | Risk | Checked afterwards | Today | Rust part | Phase |
|---|---|---|---|---|---|
| `disable_full_control_session` | 1 | no | tested | guard | 3 |
| `enable_full_control_session` | 3 | no | tested | guard | 3 |
| `model_settings` | 1 | yes | one test | models | 4 |
| `forget_memory` | 2 | no | tested | memory | 5 |
| `ingest_documents` | 1 | no | one test | memory | 5 |
| `memory_brain` | 1 | no | tested | memory | 5 |
| `save_relation` | 1 | no | tested | memory | 5 |
| `search_documents` | 0 | no | one test | memory | 5 |
| `search_memory` | 0 | no | tested | memory | 5 |
| `action_history` | 0 | no | tested | tools (reading) | 6a |
| `data_tools` | 0 | no | one test | tools (reading) | 6a |
| `dev_status` | 0 | no | tested | tools (reading) | 6a |
| `diagnose_app` | 0 | no | tested | tools (reading) | 6a |
| `explain_code` | 0 | no | tested | tools (reading) | 6a |
| `get_active_window` | 0 | no | tested | tools (reading) | 6a |
| `get_jarvis_service_status` | 0 | no | one test | tools (reading) | 6a |
| `get_open_apps` | 0 | no | tested | tools (reading) | 6a |
| `get_pc_state` | 0 | no | tested | tools (reading) | 6a |
| `get_permission_status` | 0 | no | tested | tools (reading) | 6a |
| `get_system_info` | 0 | no | tested | tools (reading) | 6a |
| `get_system_state` | 0 | no | tested | tools (reading) | 6a |
| `git_overview` | 0 | no | tested | tools (reading) | 6a |
| `is_app_open` | 0 | no | tested | tools (reading) | 6a |
| `list_capabilities` | 0 | no | tested | tools (reading) | 6a |
| `system_overview` | 0 | no | one test | tools (reading) | 6a |
| `windows_overview` | 0 | no | tested | tools (reading) | 6a |
| `control_file` | 3 | no | tested | tools (files, git, projects) | 6b |
| `dev` | 2 | yes | tested | tools (files, git, projects) | 6b |
| `files` | 3 | yes | tested | tools (files, git, projects) | 6b |
| `git` | 2 | yes | tested | tools (files, git, projects) | 6b |
| `git_push` | 3 | yes | tested | tools (files, git, projects) | 6b |
| `github_repo` | 1 | no | tested | tools (files, git, projects) | 6b |
| `github_search` | 1 | no | tested | tools (files, git, projects) | 6b |
| `read_file` | 0 | no | tested | tools (files, git, projects) | 6b |
| `run_command` | 3 | no | tested | tools (files, git, projects) | 6b |
| `write_file` | 2 | no | tested | tools (files, git, projects) | 6b |
| `browser_click` | 1 | yes | tested | tools + windows (browser) | 6c |
| `browser_download` | 2 | yes | one test | tools + windows (browser) | 6c |
| `browser_navigate` | 1 | yes | tested | tools + windows (browser) | 6c |
| `browser_page_structure` | 0 | no | tested | tools + windows (browser) | 6c |
| `browser_read_page` | 0 | no | tested | tools + windows (browser) | 6c |
| `browser_screenshot` | 1 | yes | tested | tools + windows (browser) | 6c |
| `browser_scroll` | 1 | yes | tested | tools + windows (browser) | 6c |
| `browser_select` | 1 | yes | one test | tools + windows (browser) | 6c |
| `browser_settings` | 1 | yes | tested | tools + windows (browser) | 6c |
| `browser_state` | 0 | no | tested | tools + windows (browser) | 6c |
| `browser_tab` | 2 | yes | tested | tools + windows (browser) | 6c |
| `browser_type` | 1 | yes | tested | tools + windows (browser) | 6c |
| `browser_upload` | 3 | yes | tested | tools + windows (browser) | 6c |
| `control_browser` | 2 | no | tested | tools + windows (browser) | 6c |
| `get_browser_tabs` | 0 | no | tested | tools + windows (browser) | 6c |
| `is_tab_open` | 0 | no | tested | tools + windows (browser) | 6c |
| `obscura_browse` | 1 | yes | tested | tools + windows (browser) | 6c |
| `obscura_read` | 0 | no | tested | tools + windows (browser) | 6c |
| `obscura_tabs` | 1 | yes | one test | tools + windows (browser) | 6c |
| `obscura_view` | 1 | yes | one test | tools + windows (browser) | 6c |
| `obscura_wait` | 0 | no | no test names it | tools + windows (browser) | 6c |
| `site_search` | 1 | yes | tested | tools + windows (browser) | 6c |
| `youtube_play` | 1 | yes | tested | tools + windows (browser) | 6c |
| `youtube_search` | 1 | yes | tested | tools + windows (browser) | 6c |
| `cancel_current_action` | 1 | no | one test | tools + windows (PC) | 6d |
| `clipboard` | 2 | yes | tested | tools + windows (PC) | 6d |
| `control_app` | 2 | no | seen on your PC | tools + windows (PC) | 6d |
| `control_keyboard` | 2 | no | tested | tools + windows (PC) | 6d |
| `control_mouse` | 2 | no | tested | tools + windows (PC) | 6d |
| `control_process` | 3 | no | tested | tools + windows (PC) | 6d |
| `control_system` | 3 | no | tested | tools + windows (PC) | 6d |
| `control_window` | 2 | no | tested | tools + windows (PC) | 6d |
| `open_app` | 1 | no | seen on your PC | tools + windows (PC) | 6d |
| `screenshot` | 1 | yes | tested | tools + windows (PC) | 6d |
| `ui_action` | 2 | yes | tested | tools + windows (PC) | 6d |
| `ui_elements` | 0 | no | tested | tools + windows (PC) | 6d |
| `deep_search` | 1 | no | tested | tools (internet) | 6e |
| `get_weather` | 1 | no | tested | tools (internet) | 6e |
| `look_through_camera` | 1 | yes | seen on your PC; the online models never (no credit) | tools (camera; the camera program is Rust already) | 6e |
| `news_search` | 1 | no | one test | tools (internet) | 6e |
| `owner_face` | 1 | yes | learning seen on your PC; recognising not yet | tools (camera; the camera program is Rust already) | 6e |
| `take_photo` | 1 | yes | **fails on your PC**, cause open | tools (camera; the camera program is Rust already) | 6e |
| `web_search` | 1 | no | tested | tools (internet) | 6e |
| `youtube_trending` | 1 | no | tested | tools (internet) | 6e |
| `agent_status` | 0 | no | tested | agents | 7 |
| `cancel_agent_task` | 1 | no | one test | agents | 7 |
| `delegate_task` | 1 | no | one test | agents | 7 |
| `goal_control` | 1 | no | tested | agents | 7 |
| `goal_create` | 1 | no | tested | agents | 7 |
| `goal_status` | 0 | no | tested | agents | 7 |
| `improvements` | 1 | yes | one test | self | 7 |
| `propose_code_repair` | 3 | no | one test | self | 7 |
| `self_check` | 0 | no | one test | self | 7 |
| `self_repair` | 1 | no | one test | self | 7 |
| `speak_first` | 1 | yes | one test | self | 7 |

The risk is the highest from the tool's own description. The real risk is worked out for each call.

### Everything else

| Ability | Where today | Today | Rust part | Phase |
|---|---|---|---|---|
| Start and stop in order, only one JARVIS at a time, end after a crash | `jarvis.ts`, `system/startupGuard`, `shutdownSteps`, `crashPolicy` | works | brain | 2 |
| Settings from `.env` with checks and hints | `config/` | works | base | 2 |
| Logs without keys, one trace for each request | `monitoring/structuredLogger`, `traceWiring`, `security/redactor` | works | base | 2 |
| Typed requests in CMD | `jarvis.ts` | works | brain | 4 |
| Risk of every call from its arguments (0 to 4), refusals nothing can lift | `security/riskEngine` | works | guard | 3 |
| The question to you: by typing, by voice, the typed code for level 4, 25 s, "no answer is a no" | `security/approvalGate`, `approvalRequest` | works; seen on your PC | guard | 3 |
| One yes counts for one action only | `security/approvalScope` | works | guard | 3 |
| Full control mode with a time limit | `control/permissionSession` | works | guard | 3 |
| `JARVIS_LEVEL2_POLICY`: session, ask, trust | `security/ownerTrust` | works; seen on your PC | guard | 3 |
| Hidden shell commands are refused | `security/commandObfuscation`, `core/commandSafety` | works; `commandSafety` has no test of its own | guard | 3 |
| Where files may be changed; key files stay closed | `security/fsPolicy`, `secretFiles`, `workspacePathPolicy` | works | guard | 3 |
| What may be opened, what a browser may do | `security/openAppPolicy`, `browserPolicy` | works | guard | 3 |
| Outside text (web pages, mails, screen) is data, never an order | `security/untrustedText` | works; no test of its own | guard | 3 |
| Child programs do not get the keys | `system/childEnv` | works | base | 2 |
| Every listening port only on this PC | `security/remoteAccess` | works | guard | 3 |
| Limits per minute and per tool | `core/toolRegistryV2`, `toolExecutionSandbox` | works | tools | 6a |
| Gemini, its backup, automatic change, resting after errors | `bridge/` | works; seen on your PC | models | 4 |
| Claude as an own provider | `bridge/anthropicProvider` | switched off | models | 4 |
| Jev for decisions | `core/decisions/jevClient` | switched off unless set in `.env` | models | 4 |
| Which specialist uses which model; your choice is kept | `core/modelSelection`, `modelCommands` | works | models | 4 |
| A record of every model call and its tokens | `bridge/usageLedger` | works | models | 4 |
| Fixed commands without a model (441 recorded) | `core/deterministicRoutes`, `desktopRouting`, `agentRouting` | works | core | 4 |
| Which tools are offered for a request | `core/planningToolSelection` | works | core | 4 |
| Answers when no model can be reached | `core/offlinePlan` | works; seen on your PC | core | 4 |
| Plan, check of the plan, doubt before it starts | `planPhase`, `reflectionEngine`, `plannerIntelligence`, `selfJudgement` | works | core | 4 |
| Steps side by side, with order, retry and stop | `core/taskGraphEngine` | works | core | 4 |
| A new plan after a failure, with a limit | `repairPhase` | works | core | 4 |
| A known failure gets its known repair | `core/stepRecovery`, `diagnosis` | works | self | 7 |
| "Still working on it" after 8 seconds | `planPhase` | works; seen on your PC | core | 4 |
| "Done" only for what was checked | `core/actionHonesty`, `verifiers` | works | core + tools | 4, 6 |
| Stories and poems at the length you ask for | `core/creativeRequest` | works | core | 4 |
| A newer request replaces the older one; "stop" | `orchestrator`, `agentStateMachine` | works | core | 4 |
| Facts and conversation | `memory/memoryManager`, `factRules`, `factPolarity` | works | memory | 5 |
| What happened in earlier tasks | `memory/agentMemory` | works | memory | 5 |
| The Obsidian vault as the second brain | `memory/secondBrain`, `vault`, `memoryIntelligence` | works; seen on your PC | memory | 5 |
| Search by meaning | `memory/vectorMemorySupervisor`, `vectorMemory.py` | works; seen on your PC | memory | 5, 8 |
| Redis as a cache only | `memory/redisCache` | works | memory | 5 |
| Neo4j graph | `memory/graphMemory` | switched off | memory | 5 |
| Documents: read in, search, name the source | `rag/` | works; no PDF | memory | 5 |
| Memory that fades, no doubles, backups every 6 hours | `memoryManager`, `system/backupRestore` | works | memory + self | 5 |
| Your seven specialists and their workers, with limits and budgets | `core/agents/` | works | agents | 7 |
| Agents talking over a port (A2A) | `core/agents/a2a` | switched off unless a port and a token are set | agents | 7 |
| Goals that survive a restart, plans, times, retries | `core/goal*.ts` | works | agents | 7 |
| Learning from how goals ended | `core/goalLearning` | works | agents | 7 |
| Your request goes before background work | `core/foregroundGate` | works | base | 4 |
| What JARVIS knows about itself, "check yourself" | `core/selfCheck`, `selfPicture`, `interface/mind` | works; seen on your PC | self | 7 |
| The scene: program in front, are you there | `core/scene`, `nowPicture` | works; seen on your PC | self | 7 |
| Speaking first, at most 3 a day | `core/firstWords` | built; JARVIS speaking by itself not seen on your PC yet | self | 7 |
| Problem list, similar problems, notes in Obsidian | `core/issueStore`, `issueRelations`, `obsidianMirror` | works | base + self | 2, 7 |
| Restarting its own parts, health checks, warnings | `self_healing/`, `monitoring/` | works; seen on your PC | self | 7 |
| Repair by itself when idle or in a talk | `core/selfHealScheduler` | switched off by default | self | 7 |
| Proposing a repair of its own code | `core/codeRepair`, `worktreeExecutor`, `compareVersions` | works for TypeScript; must learn Rust | self | 7 |
| Undo of a PC action | `control/rollbackManager` | **not connected**: nothing ever calls it. The trash of the file tools is the working undo | none | - |
| Windows, mouse, keyboard, screen elements | `control/`, five PowerShell scripts | works | windows | 6d |
| JARVIS Chrome and your everyday Chrome | `control/jarvisChrome`, `browserAgent`, `perception/cdpClient` | works | windows | 6c |
| Obscura, the research browser | `control/obscura/` | works; stays its own program | tools | 6c |
| Servers of your projects, ended with JARVIS | `tools/devTools`, `system/windowsJob` | works | tools | 6b |
| Skills, only trusted ones | `core/skillLoader`, `skillTrust` | works; they are TypeScript files and become Rust tools | tools | 6 |
| Hearing "Jarvis", the follow-up time, half sentences | `voice/wakeWords.py` | works with internet; offline it hears almost nothing right (your PC, today) | voice | 8 |
| Hearing a command after "Jarvis" alone | `voice/stt.py` | works | voice | 8 |
| Who has the microphone, not hearing its own voice, interrupting, waiting commands | `jarvis.ts`, `core/voice*.ts`, `bridge/nodeBridge` | works; the part in `jarvis.ts` has no direct test | voice | 4, 8 |
| Speaking: online voice, Gemini voices, two Windows voices | `voice/tts.py`, `core/tts/` | works; one offline voice froze on your PC today | voice | 8 |
| Reading the screen | `vision/screen_capture.py` | works partly: text only when Tesseract is installed | windows | 8 |
| The window, its login, its screens | `system/controlCenter`, `interfaceFeed`, `interfaceViews` | works; seen on your PC | door | 7 |
| The self-aware layer's own door | `system/mindFeed` | works; seen on your PC | door | 7 |

## F. Approvals, permissions and limits, and what proves them today

| Rule | Proved by (examples) |
|---|---|
| Risk of a call from its arguments | `riskEngineTest`, `securityBypassTest`, 14 tests in all |
| Your yes: shown, typed, spoken, timed out, withdrawn | `approvalGateStructuredTest`, `voiceApprovalTimingTest`, 71 tests use the gate |
| One yes, one action | `nestedApprovalTest`, `wholeQuestionTest` |
| What "trust" may do without asking | `ownerTrustTest` |
| Full control mode and its end | `permissionSessionTest`, 32 tests use it |
| Hidden commands | `commandObfuscationTest`, `cmdMetacharTest` |
| Files and secrets | `filesAndDevToolsTest`, `secretFileTest`, `ownDesktopTest`, `redactionTest` |
| Browser and apps | `navigationPolicyTest`, `openAppOneRuleTest`, `policyOwnershipTest` |
| Agents may not do more than their role | `agentSpecialistsTest`, `agentRuntimeTest` |
| Ports only on this PC, logins, the layer's own key | `remoteAccessTest`, `controlCenterTest`, `mindFeedTest`, `vectorAuthTest` |
| Repairs may not touch protected files (51 listed) | `protectedPathsP6Test`, `codeRepairTest` |

**Gaps found:** no test looks directly at `core/commandSafety.ts`, `security/untrustedText.ts`, `security/commandValidator.ts` or `security/workspacePathPolicy.ts`; other tests only pass through them. They get recordings of their own in phase 1, before the guard moves.

**24 places outside the registry can ask you something themselves** (for example `control/fileController.ts`, `adminController.ts`). In Rust only the guard can ask.

## G. How the starting point is measured (phase 1)

**On your PC**, with one script that writes one file, twice cold and three times warm: time until JARVIS hears you, memory of the brain and of each Python part at rest and at work, processor at rest over ten minutes, time inside the brain for ten fixed requests (the model's time counted apart), a memory search, stopping. No model that costs money is called, and nothing is clicked or sent.

**Recorded here**, as plain files both brains can be held against: routes, tool choice, plans, risk decisions, questions to you, answers, context, memory reads and writes, agent limits, refusals, the messages on ports 7790 and 9000. There are already 441 checks of routes and 32 recorded replies.

First to be recorded is what has no direct test: 64 files with 7,750 lines, above all the voice handling in `jarvis.ts`.

## H. The shape in Rust

- **Twelve parts** as in C, in the workspace that already holds the window. One program: `jarvis-brain.exe`.
- **A permit instead of trust.** A tool can only run with a permit, and only the guard can make one. Whoever forgets the guard gets an error when building, not an accident on the PC.
- **Events instead of calls** for health, problems and speech. Every queue has a limit.
- **Every request can be stopped** at every step, with one signal through all parts.
- **The ports and files stay as they are:** 9000, 7790, 8000, 9001, `memory/jarvis_memory.json`, `data/`, the vault, `.env`. The window and the old brain cannot tell the difference.
- **One brain at a time**, held by a lock file, and `JARVIS_BRAIN_ENGINE` to choose.

### The packages I ask your permission for

Tried together today: they build for Windows with your existing Rust (146 packages in all, with the small ones they bring). All licences are free to use (MIT, Apache, BSD, ISC and similar); none is GPL.

| Package | For | Licence |
|---|---|---|
| `tokio`, `tokio-util`, `futures-util` | many things at once, and stopping them | MIT or Apache |
| `reqwest` | asking the models and other services | MIT or Apache |
| `rustls` with `ring`, or Windows' own encryption | the secure connection; the better one is chosen in phase 2 | Apache, ISC, MIT |
| `axum` | port 7790, and 9000 while Python is still there | MIT |
| `tokio-tungstenite` | speaking to Chrome | MIT |
| `tracing`, `tracing-subscriber` | logs | MIT |
| `regex` | the word rules, several hundred of them | MIT or Apache |
| `jiff` | dates and times | MIT or Unlicense |
| `sha2` | fingerprints of files and keys | MIT or Apache |

Already in the window and used again: `serde`, `serde_json`, `windows`, `tract-onnx`, `image`, `base64`.

**Asked for later, each when its part comes:** `redis` (phase 5), `rmcp` for Obscura and later your plugins (phase 6c), sound and hearing packages (phase 8). Neo4j only if you want to keep it.

**Gone at the end:** Node.js, 11 packages for running and 5 for building, Python and its 14 packages.

## I. What can break, and what protects against it

| What | How likely | Protection |
|---|---|---|
| A small rule that came from a real mistake on your PC gets lost | high | Recordings first; the 148 run records are read before a part moves; the shadow shows every difference |
| Hearing without internet is slow or worse in Rust | high | Tried in phase 1, not at the end. With internet, hearing is only a request to Google, which is easy in Rust. Offline the wake word already hardly works today, so there it can only get better |
| The word rules behave differently in Rust | medium | Rust's `regex` has no look-ahead, and JARVIS uses it 59 times in 26 files. Each rule is written anew and held against all recorded sentences |
| Gemini refuses a request because one of its own fields was not sent back | medium | A recorded exchange is a test |
| Google or Microsoft changes the free hearing or voice service | medium, today as well | The offline voices stay |
| Memory is damaged | low, but bad | A copy first, a backup before the first real use, the same file form, the old brain must still read it |
| Two brains act at once | low, but bad | The lock; the shadow has no permit, so it cannot run a tool at all |
| Large files make the PC slow | medium | Built without AVX; measured on your PC in every phase |

## J. The order of the work

| Phase | Pieces | What | What you do |
|---|---|---|---|
| **1. Starting point** | 6 | recorder; recordings of routes, plans, risk, questions, memory, ports, voice handling; the untested 64 files; measuring script; **the hearing experiment** | run one script on the PC, approve the target numbers |
| **2. Foundation** | 3 | `base`, start and stop, the lock, checks on GitHub | start and stop it once |
| **3. Guard** | 4 | risk; your yes; full control mode; attacks | nothing, or try a few questions |
| **4. Thinking** | 7 | models; fixed commands; tool choice; plan; steps; answer; the shadow. **The core orchestrator, one job after the other** | use JARVIS as always while the shadow writes along |
| **5. Memory** | 4 | facts; vault; search; context | allow a backup, then a few memory questions |
| **6. Hands** | 9 | a reading tools, b files and git, c browser and Obscura, d windows and input, e internet and camera, skills | try each group on the PC |
| **7. Agents, self, door** | 5 | agents; goals; health and repair; the door for the window | use the window as always. Node.js is no longer needed |
| **8. Python parts** | 4 | speaking; hearing; search by meaning; screen | compare the voices and the hearing |
| **9. Change-over** | 1 | Rust becomes the normal brain | use it for some days |
| **10. Clean and quick** | 2 | faster; then the old brain goes | the last yes |

Every piece ends the same way: recorded, built, compared, tested, merged. **The way back** is one line in `.env` and a restart. It is tried in every phase from 5 on.

---

## What was found on the way

1. `control/rollbackManager.ts` collects undo steps, but nothing ever uses them.
2. 57 files in `_legacy/` and `control/inputController.ts` never run.
3. About 100 names with `JARVIS_` in the code are not in `.env.example`. Not all of them are settings; phase 1 sorts them.
4. `memory/userMemory.json` and `memory/taskHistory.json` lie in the project, but no running file reads them.
5. Offline, the wake word heard "that is not my chance" and "yeah is lower my ferris" on your PC today.

None of these is changed now.

## What you decide

| # | Question | My proposal |
|---|---|---|
| 1 | May I use the packages in part H? | Yes |
| 2 | May I commit, open pull requests and merge them when all checks are green, for the whole of phase 1? Phase 1 only adds recordings, tests and a measuring script. It changes nothing that JARVIS does | Yes, for phase 1. I ask again for each later phase |
| 3 | What is not taken over: the undo list that nothing uses, and `_legacy/` | Leave both behind. They stay in the old brain until phase 10 |
| 4 | Neo4j is switched off. Keep it? | Decide in phase 5 |

Already decided by you: new features wait until the brain is in Rust; the phone comes directly after it, then the plugins.

**State: phase 0 is finished. I stop here and wait for your yes.**
