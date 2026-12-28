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
