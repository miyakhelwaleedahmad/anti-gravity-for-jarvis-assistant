# Rust brain, phase 3: the guard

## 01 Request

The owner, 2026-12-28: complete each phase and merge it when it is done. Phase 3 is the guard: risk levels, refusals, paths, secrets,
full control mode, questions and answers, the security log (`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8).
**Nothing changes for JARVIS as the owner uses it.** No tool runs in Rust yet, so the Rust guard guards nothing yet.

## 02 What was built: `interface/guard`

| Part | What it decides | Takes over from |
|---|---|---|
| `command` | how risky a command is, whether it hides what it runs, which ones run at all | `permissionManager`, `commandObfuscation`, `developerCommands`, `core/commandSafety`, a part of `ownerTrust` |
| `web`, `apps` | addresses, words on buttons, apps and pages JARVIS opens | `browserPolicy`, `openAppPolicy` |
| `files`, `projects` | approved folders by their real place, Windows' folders, files with keys, repositories and scripts | `fsPolicy`, `workspacePathPolicy`, `secretFiles`, `protectedTargets`, parts of `gitTools` and `devTools` |
| `risk`, `trust` | run, ask or refuse; what runs without a question by the owner's rule | `riskEngine`, `ownerTrust` |
| `question`, `gate` | the question, shown and said; what is a yes; one question at a time; when an answer counts | `approvalRequest`, `approvalGate` |
| `permit` | the proof that a call was let through | `approvalScope` |
| `session` | full control mode, in the same file | `control/permissionSession` |
| `audit` | the security log, in the same file and form | `securityAuditLogger` |
| `remote` | every port on this PC only; nothing from another device | `remoteAccess` |

**What is stricter than before:** a tool cannot run without a permit, and only the guard can make one. It is for one call with exactly
these arguments, and using it uses it up. Whoever forgets the guard gets an error when building. Full control mode can only be
switched on from inside the very call the owner said yes to.

`base` got `paths` (the path rules of Windows on every system), `chance` (codes nobody can guess) and `time`.

## 03 Decided on the way

1. The guard asks no other part. What only others know (what is on a page, which server JARVIS started) is handed to it.
2. New packages, from the owner's list: `reqwest` (only its reading of web addresses for now) and `jiff` (times).
3. One recorded input was wrong and is recorded anew: an argument that is there but has no value could not be written down
   (`covered.jsonl`, one line; the answer is the same).
4. One difference on purpose: the name of an app that is also a word inside JavaScript ("constructor") was let through by the old
   list. Here it is refused like any unknown name.

## 05 Verification

| Recording | Cases | The same |
|---|---|---|
| commands | 520 | all |
| addresses and apps, labels | 365 and 213 | all |
| paths | 1,038 | all |
| every tool and action, by 4 askers, 3 settings, 3 session levels | 668 | all |
| questions, answers, what a yes covers | 31, 73 and 22 | all |
| requests from another device | 30 | all |

**Attacks (17 tests):** a yes too early, too late, for a question that is gone, for another file, action or tool; a second use; a page
whose button says "approve"; JARVIS's own voice and its echo; somebody else in the room; a voice for level 3 and 4; a wrong code and an
old code; background work that turns up while the owner types; a call that is stopped; nobody there; a forged file for full control
mode. All refused. Two more are errors when building: a home-made permit, and one used twice.

Broken on purpose: 15 things, 11 noticed at once, 4 got a new test and are noticed now.

**Not tested:** the owner's PC. There is nothing to try there yet.
