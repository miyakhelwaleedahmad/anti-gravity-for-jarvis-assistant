# Rust brain, phase 4: thinking

## 01 Request

The owner, 2026-12-28: complete each phase and merge it when it is done. Phase 4 is thinking: fixed commands, the choice of
tools, models with their limits and costs, plans, the honest answer (`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8).
**Nothing changes for JARVIS as the owner uses it.** The old brain still answers.

It comes in four pieces: 1 words and fixed commands, 2 models, 3 plans and replies, 4 whole requests and the shadow.

## Piece 1: words and fixed commands (`interface/core`)

| Part | What it decides | Takes over from (`core/`) |
|---|---|---|
| `words/input` | cleaning what was typed or heard; is it for JARVIS; is the sentence finished | `voiceInput`, `cliInput`, `followUpFilter`, `fullControlPhrase`, `voiceContinuation`, `clarification` |
| `words/route` | what is answered without a model | `deterministicRoutes` |
| `words/tools` | which tools a model is offered, eight at most | `planningToolSelection` |
| `words/delegation` | specialists, background work, goals, times | `delegationRouting`, `agentRouting`, parts of `agents/jarvisAgents` and `goalTools` |
| `words/desktop`, `browser`, `camera` | searches on the screen, which browser, camera and face | `desktopRouting`, `browserChoice`, `cameraWords`, `faceWords` |
| `words/creative`, `liking` | stories and the mood for them, what the owner likes | `creativeRequest`, a part of `memory/memoryIntelligence` |
| `words/commands`, `offline` | "self-heal …", "model …", what works without a model | `selfHealCommands`, `modelCommands`, `offlinePlan` |
| `honesty` | what may be said about the work | `actionHonesty` |

The word rules were taken over by a program, not typed again, and stay in their own notation.

### Checked

| Recording | Cases | The same |
|---|---|---|
| `words.jsonl`, 27 answers for each sentence | 3,962 | all |
| `moments.jsonl` (new): an open offer, the last reply, the browser in use, the mood, the time zone | 374 | all |
| `replies.jsonl`, the part about claims, and every mix that is not in the file | 270 and 450 | all |

- The new recording found a mistake in the Rust code: on Linux, dates without a zone were not read, because no list of time zones was
  switched on (`tzdb-zoneinfo` in `jiff`, no new package). Windows has the list inside the program.
- Broken on purpose: 33 rules. 25 were noticed at once; 8 got new recorded cases and are noticed now.
- Found and copied: "2027-02-30" becomes 2 March without a word (`tests/recordings/README.md`).

**Not tested:** the owner's PC. There is nothing to try there yet.

## Piece 2: the models (`interface/models`)

| Part | What it does | Takes over from |
|---|---|---|
| `providers`, `choices` | providers, models and time limits from the settings, and the owner's saved choices | `config/llmconfig`, `config/llmTiming`, the reading half of `core/modelSelection` |
| `route` | which model does which work; whether checking uses another model than writing | `bridge/modelCategories` |
| `router` | who is asked, in which order; strict routes; streams | `bridge/modelRouter` |
| `compatible`, `backup`, `claude` | Gemini or Groq; OpenRouter; Claude without its library | `groqProvider`, `openaiProvider`, `anthropicProvider` |
| `breaker`, `turn` | the pause after too many requests, slow providers; the owner goes first | `providerGuard`, `core/foregroundGate` |
| `usage`, `status` | tokens and cost in the same file, in the same form; what the window shows | `usageLedger`, `llmStatus` |
| `wire` | the connection itself, with Windows' own encryption | `fetch`, `axios` |

`jarvis-brain models` asks every provider whether the address, the key and the model names are right. No model writes
anything, so it costs nothing.

### Checked

- `models.jsonl`: all 73 cases the same: 13 sets of routes, 11 sets of keys, 16 orders with one or both providers down, and every
  request to Gemini, the backup and Claude, word for word.
- 20 tests for what a recording does not show: time limits, a slow provider, stopping, the same question twice, no quota for an
  hour, streams that break before and after the first word, strict routes, keys in a question, the file of the records.
- 34 rules broken on purpose. 24 were noticed at once; 9 got a new test and are noticed now. One changes nothing.
- The real connection: against a small server on this PC, and encrypted on Linux. On Windows the encrypted one is tested by GitHub only.
- Found: a request without a stop of its own lost the reason it was stopped for (`base`, corrected).

### Different on purpose

1. The time limit holds for the whole answer. The old one ended when an answer began, so a server that stopped in the middle was waited
   for without end. A stream may be silent for 60 seconds.
2. The same question is remembered with its length and temperature. Before, another length got the old answer.
3. Claude's errors keep their number, so a refused key is known as one ("unknown" before).
4. A tool call from the backup without a number gets one, as with Gemini.

### Not in it yet

- Changing a model by command: that is a tool (phase 6).
- Whether the checking specialist can really be answered by the same model, asked at the provider (`qaIndependence`): with the
  agents (phase 7). The settings alone are compared already.
- The camera's online eyes: phase 6.

**New packages, all from the owner's list:** `futures-util`; `reqwest` now goes online. On Windows it uses Windows' own encryption
(`native-tls`, `schannel`), on the Linux development machine `rustls` with `ring`. The Windows program is 2.7 MB.

**Not tested:** the owner's PC. To try: `jarvis-brain.exe models`.

## Piece 3: plans and replies (`interface/core`)

| Part | What it does | Takes over from (`core/`) |
|---|---|---|
| `plan` | steps from a model's answer, and which waits for which | `taskGraphEngine` (building) |
| `plan/run` | three steps at once, one tool after the other, trying again, stopping | `taskGraphEngine` (running) |
| `plan/check` | tools that do not exist, missing arguments, "play" that would only search, too many failures | `reflectionEngine`, `plannerIntelligence` |
| `plan/judge` | what failed, what to do about it, what to say | `reflectionEngine`, a part of `selfJudgement` |
| `plan/recover` | failures with a known repair, as steps for the guard | `stepRecovery` |
| `say/spoken` | a reply as the voice reads it, also while it still arrives | `spokenText`, `spokenForm` in `orchestrator` |
| `say/results` | tabs, apps, weather, commands and memories in words | `voiceSummaries`, `replyText` |

### Checked

- `plans.jsonl` 60 of 60 and `replies.jsonl` 432 of 432 the same, but for one mistake that is not copied: a model's hidden thinking
  was spoken in part when its first letters arrived in two pieces.
- 46 of these cases are new. In the old ones a model's advice about a failure had wrong field names, so no good advice was recorded.
- 13 tests for what a recording does not show: waiting times, stopping, repairs, a tool's past, and actions that may have happened.
- 33 rules broken on purpose. 19 were noticed at once; 14 got new cases and are noticed now.

### Not in it yet

- Replies of single tools (YouTube, trending videos, the PC's state) come with the tools (phase 6).
- The number of a failure that the repair part recognises it by (`failureSignature`): phase 7.
- What is remembered about a plan: phase 5.

## Piece 4: the way of a tool call (`interface/tools`)

The registry belongs to phase 6. It comes now because a whole request cannot be held against its recording without it. The
tools themselves still belong to phase 6: none of them does anything in Rust yet.

| Part | What it does | Takes over from (`core/`) |
|---|---|---|
| `tools.json` | the 91 tools as data: arguments, risks, what the owner is told, what takes over | `toolCatalog.ts` and the head of each tool |
| `about` | reads that list; wrong arguments, the risk of an action, whether a call only looks | `toolRegistryV2`, `actionHonesty` |
| `registry` | the one way in: arguments, the guard's permit, trying again, another tool, a look afterwards | `toolRegistryV2`, `verifiers` (`verifyCall`) |
| `budget` | the time a tool has, also while the owner thinks; one that does not stop holds nobody up | `toolExecutionSandbox` |
| `books`, `lines` | how a tool did so far; the two logs, in the same files and form | `toolRegistryV2`, `actionAuditLog` |
| `guard/rate` | how often in a minute | `toolRegistryV2` |

What a tool gets when it runs (`Work`) can only be made from a permit of the guard. The compiler sees to that.

### Checked

- New recording `registry.jsonl`: 28 situations with 104 calls of made-up tools, played by the old registry and by the new one.
  All the same: the outcome, what ran, what the owner was asked, the numbers, the history and both logs.
- `tools.jsonl`: all 91 tools the same, with every argument that is refused.
- 11 tests for what the recording does not show: waiting times, the owner's time, a tool that breaks, a late result.
- 42 rules broken on purpose. 34 were noticed at once; 8 got new tests and are noticed now.

### Different on purpose

- A key in a tool's error is no longer kept in the numbers in memory. The old brain removed it everywhere but there.
- A tool that breaks (a panic) is a failed call. JARVIS goes on.

**New packages:** none.

## Piece 5: a whole request (`interface/core/src/request`)

| Part | What it does | Takes over from |
|---|---|---|
| `request` | one request at a time; a newer one ends the older; "stop"; the offer to go on; when a request is over | `core/orchestrator.ts` (`process`) |
| `request/fixed` | every fixed command with its tool and its reply, "why isn't it working" with its repairs | `orchestrator` (`runAgentLoop`, first part) |
| `request/planning` | what the model is told, "still working", its answer as a plan or as words, what works without a model | `orchestrator` (`planPhase`) |
| `request/work` | the check before, a new plan, running, judging, repairing | `orchestrator` (`runAgentLoop`, `recoverPhase`, `repairPhase`), `selfJudgement` |
| `request/answer` | the tool's own words or a model's, held against what the steps show, also while they still arrive | `orchestrator` (`handleSuccess`, `streamSynthesis`) |
| `request/states` | what JARVIS is doing right now | `agentStateMachine` |
| `request/around` | what a request needs from memory, PC, voice and goals: promises that the later phases keep | |
| `say/commands` | the PC's state, servers, diagnosis, YouTube in words | `replyText`, `voiceSummaries` |

### Checked

- `requests.jsonl` was extended from 28 talks to 60, with 250 sentences: every kind of fixed command with a good result, a bad one
  and a refusal; wrong plans; a tool that always fails; long talks; streams that break off; no model at all. The old brain and
  the new one go the same way in all of them, through the real guard and the real registry, but for one talk (below).
- 12 tests for what a recording does not show: a newer request, "stop", a slow model, a planning that takes too long, speaking over
  JARVIS, an offer that grows old, a known repair, text on the screen that gives orders.
- 53 rules broken on purpose. 35 were noticed at once; 12 got new cases or tests and are noticed now; 2 were not needed and are
  gone. 4 are a second net behind another rule (at most three repairs, a tool that cannot run on this PC, steps that were left out,
  a state set by a request that is over).
- The tests also ran as Windows programs under Wine. That found a mistake in a test: a folder's name with Windows' own prefix.

**To try on the owner's PC, without any risk:** `jarvis-brain.exe what open notepad` says what the brain would make of a sentence. It
does nothing with it and asks no model.

### Different on purpose

- A model that answers nothing: the old brain was silent. The new one says that it has no answer, or does what it can without one.
- After a failed plan, a search without a model looks for the owner's words. The old brain searched for its own note about the failure too.
- "Obscura has no window, so I used your everyday Chrome" comes from the tool that opened it, as `notice` in its answer.

### Not in it yet

- The memory, the voice, the goals and the view of the PC behind a request: phases 5 to 8. In the tests stand-ins keep their promises.
- The clocks that end speaking or listening when the voice program breaks: with the voice (phase 7 and 8).
- **The shadow beside the old brain** (section 9 of the plan). The Rust side can think now. But the old brain must hand over what it
  heard and what the model answered, and that needs lines in protected files (`jarvis.ts`, `core/orchestrator.ts`): the owner decides.
