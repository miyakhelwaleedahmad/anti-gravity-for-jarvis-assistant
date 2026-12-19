# 2026-12-17: The dev tool starts and stops only what it can prove

> **Approved by the owner** (2026-12-15 to 2026-12-17), in stages: the ownership check and the hook gate; Windows fixes A
> (netstat in any language) and B (bounded taskkill, the started tree checked); then, after an independent review and
> a read-only investigation of its six findings, the remediation below with four decisions:
> 1. the Linux start marker, with strict safeguards;
> 2. Windows and macOS: unverifiable whenever detached processes cannot be ruled out (**replaced on 2026-12-18:**
>    unverifiable on every platform until containment exists; see "Step 1" below);
> 3. the `jarvis.ts` startup guard, as a separate change (`2026-12-17_jarvis-startup-guard/`);
> 4. go, tests first.

## Why

On the owner's PC (2026-12-15) a typed "pnpm run dev" started a second JARVIS in JARVIS's own folder, and the dev tool
reported "it answers on port 9000": that is the running JARVIS's own bridge, named in the new process's output.

The review of the first fix found six problems, each confirmed by an experiment before any change:

| # | Finding | Effect before this change |
|---|---|---|
| 1 | The process tree was read once, before the kill | A child started in the SIGTERM handler, a double-forked grandchild, or a grandchild in the group that ignores SIGTERM kept running after a **verified** stop |
| 2 | Cancellation was not checked after the lookups in `startServer` | A cancelled call returned success (unverifiable, or verified) and left the server running; on Windows the cancel itself turned a lookup into "owner unknown" |
| 3 | Any error meant "not running" (`kill(pid, 0)` → EPERM) | A child JARVIS may not signal counted as stopped: a false **verified** stop |
| 4 | `stop_server` never saw the call's signal | "TIMEOUT (outcome unknown)" for a stop that worked; about 23 s per server on Windows against a 20 s budget |
| 5 | Ownership test section 6 depended on its environment | 40/42 in an empty network namespace (no other owner readable); passed without testing anything when the port closed early |
| 6 | Only the named script's text was checked for `jarvis.ts` | `"dev": "npm run boot"` with `"boot": "tsx jarvis.ts"`, and `predev`, were allowed |

## Change (`tools/devTools.ts`; not protected)

- **Start marker** (`JARVIS_DEV_SERVER_ID`, a new random value per start): given only to `start_server` children; `run`
  (tests, builds) does not get it, and JARVIS's own environment never holds it. It ties processes to a server; it is
  not a secret and proves nothing about who started a process.
- **Stop** (`stopAndWait`):
  - the tree is read before the kill (off Windows) and after it;
  - off Windows the process group is searched;
  - on Linux, every process of this user started after the server is searched for the marker (`relatedProcesses`);
  - the processes found are stopped, and the search runs again, because a process can start another while being stopped;
  - the kill and every wait are bounded.
- **Marker search safeguards** (owner's conditions):
  - only processes of the same user (real user id), started at or after the server (start ticks from `/proc`);
  - the exact `NAME=value` entry is matched as bytes (`envHasMarker`), and the buffer is zeroed after the search;
  - no environment becomes a string;
  - nothing is logged, kept or returned except process ids;
  - any process that cannot be inspected, or `/proc` mounted with `hidepid`, makes the search incomplete, and the stop
    unverifiable.
- **Process states** (`processState`):
  - running;
  - gone (ESRCH, a zombie, or a `/proc` entry that ended);
  - denied (EPERM: still running, not JARVIS's to stop);
  - unknown (made the stop unverifiable; since step 1, 2026-12-18: asked through the handle JARVIS holds, and
    unverifiable only when no handle can answer).
- **Tree reading**: a `/proc` entry that cannot be read (other than an ended process) makes the tree unreadable, never
  silently smaller.
- **What a stop reports**: three facts per server (root process ended; port closed; process tree verified), as text and
  in `stops[]`.
  - Verified only when all three hold and the search was complete: on Linux.
  - Windows and macOS report unverifiable after a stop that worked.
  - **Replaced on 2026-12-18 (step 1 below):** never verified on any platform until a server's processes are contained.
- **Cancellation**:
  - `startServer` checks the signal after every wait;
  - a cancel before the spawn starts nothing;
  - a cancel after it stops the server and reports a failure.
  - `stop_server` receives the signal, and after a cancel its remaining steps use short limits, so its result is
    definite.
  - The servers of one project are stopped in parallel.
- **Process ids given again**:
  - once the started process has exited, its id is never signalled, and its group only while it runs;
  - Windows tree reading uses creation times (PowerShell `CreationDate`, ms): a process is a child only if it is not
    older than its parent, and an exited root's id now names another process.
- **Scripts**: a server script is refused when it reaches `jarvis.ts` through other scripts:
  - `npm`/`pnpm`/`yarn run X` and the shorthands;
  - `run-p`/`run-s`/`npm-run-all`, including patterns;
  - `concurrently "npm:X"`;
  - npm's `pre`/`post` scripts.

  Up to 10 levels; deeper chains are refused. A program that imports `jarvis.ts` from its own code is not visible here:
  the startup guard covers that.

## Tests

- `tests/devServerOwnershipTest.ts` (new; 124 checks; the checks for this round were written before the code and failed
  first, 38 of them). New sections:
  - 12: detached children (also one with no environment, found by its group, and one the first search missed); the
    marker and its safeguards; incomplete search;
  - 13: EPERM, unknown and unreadable entries;
  - 14: cancellation;
  - 15: the stop budget with two servers;
  - 16: 16 script shapes;
  - 17: id reuse.

  Section 6 is now deterministic: the port closes on cue, the test holds a listener of its own, and a counter proves the
  race ran.
- Corrected for Windows and macOS (owner's decision 2): `devStopPortLagTest` check 1 and the stop check in
  `filesAndDevToolsTest` expect `verified` on Linux and `unverifiable` elsewhere.
- Deliberate breaks, each in a scratch copy: 25. Every one is caught except one removed check: the cancellation
  check after the port lookup, which the final "cancelled → not started" check also covers. Removing both is caught.
  The rest:
  - marker, group, byte boundaries, buffer zeroing, same user, start time, unreadable environment, incomplete search
    reported verified;
  - EPERM counted as gone, denied not counted, unknown ignored, an unreadable `/proc` entry skipped;
  - cancellation, spawn after cancel, `stop_server` without the signal, an ownerless port accepted;
  - aliases, pre/post scripts, the depth limit;
  - a reused root id signalled, the creation-order check;
  - the marker given to `run`, a constant marker, no second search.

## Limits

- **Windows** (not run here):
  - stops are unverifiable by design;
  - the netstat parser, the process-table script and the kill script have never run in this change (the `CreationDate`
    line and taskkill named here before were replaced in the follow-ups below);
  - a quick stop under a hard stall may still exceed the 5 s grace.
- **Linux**: a process that clears its environment and detaches, or one started under another user (`sudo`), is not
  found by the marker. One of the server's own tree or group that JARVIS may not stop is reported as still running.
  Until step 1 (2026-12-18) such a missed process left the stop **verified**; it is now unverifiable (test 20b).
- **macOS**: the group is searched; detached children are not; stops are unverifiable.

## Follow-up: process ids given again (owner-approved, after Windows CI)

The first push (`7531253`) lost its Windows CI runner after 53 minutes ("The hosted runner lost communication with the
server"). No log was kept, so the cause is **not confirmed**. Before it, Windows took 20-25 minutes, and runner losses
had not happened in this repository. That run was the first time these tests ran on Windows.

The inventory found these places that ended a process by a bare id:
- **The tests:**
  - the ownership test's last-resort cleanup killed every id it had recorded, most long ended;
  - 11d and 13 killed a child after the stop had already ended it.
- **The product:**
  - `taskkill /pid /T /F`: by id, and `/T` follows parent ids, which Windows never updates;
  - `terminate(pid)` killed survivors by id, seconds after the table was read.

Windows gives an ended process's id to the next one soon, and CI runs as administrator. So these could stop an unrelated
process, which is consistent with, but does not prove, the lost runner.

**Change** (`tools/devTools.ts`):
- **No `taskkill`.** The started process is stopped only through Node's handle (`child.kill`), and off Windows its process
  group, both only while Node has not seen it exit; until then no other process can have its id.
- **Every other process** is recorded by id and start time, from the tree, the group and the marker search, and is stopped
  only through a handle:
  - **Linux:** `pidfd_open`, then the start time is checked, then `pidfd_send_signal`, through Python 3.9 or newer;
  - **Windows:** one .NET process handle (`GetProcessById`, then `.Handle`; then `StartTime`, `Kill()` and `WaitForExit()`
    on that handle).

  A start time that differs means another process has the id: it is not touched ("reused").
- **Where no handle can be used,** nothing is stopped by its id ("unverified"), and the stop says so instead of claiming
  success: macOS, no start time, no `python3`/PowerShell.
- **Windows tree reading:** an exited root's orphans count only if they started while it lived.

**Tests** (`tests/devServerOwnershipTest.ts`):
- Every process the test starts carries a per-run token; the cleanup finds them by it and stops them the same
  identity-checked way, and a final check finds none left.
- Section 18 covers:
  - a recorded process stopped;
  - an exited one not touched;
  - A's record with B holding the id refused, both simulated and as a real reuse in a new process-id namespace (Linux, root);
  - no start time; no helper; another user's process (denied, run unprivileged);
  - the started process after exit, and its group after exit;
  - the stop itself not killing or counting B;
  - the Windows script's structure and answer parsing;
  - no `taskkill` and no signal to a bare id in the source.
- Ten checks failed before the fix.

**Deliberate breaks:** 7 run in scratch copies, all caught: the Windows start-time check, Windows `Stop-Process -Id`,
the stop ignoring identity, the lived window, no start times, the root's group after exit, and `taskkill` back.

Five breaks would put code that signals processes by bare id, or a cleanup that ignores the token, into a running test.
They were not run: auto mode blocked the batch as destructive.

**Not verified on Windows:** the PowerShell kill script, and the creation-time window. They fail closed: an error or a
mismatch stops nothing, and the stop reports it.

## Review 2 (independent, 2026-12-18): ownership and identity

The independent review of `pr2-pid-reuse-fix.diff` found three important issues (not approved for commit). Each was
fixed test-first.

**Finding 1, `treeFrom`:**
- An exited root's "children" were accepted whenever they were older than a later owner of its id. There was no check
  of the server's own lifetime.
- A missing creation time counted as proof of parentage, on the live-root path too.

The change:
- A child needs both creation times known, and must not be older than its parent.
- A running root needs a known creation time.
- An exited root's direct children must have started inside its real lifetime and before any later owner of its id:
  - the lifetime starts at `created`, the creation time the system recorded (Linux: start ticks read at the spawn;
    Windows: the FILETIME from the first table read while Node held it);
  - it ends at `aliveAt`, the last time a table showed the root running (Windows, read with the table).

  `Date.now()` is no longer used for this.
- Anything missing means none is taken. On Linux, where orphans are re-parented, an exited root's id gets no
  direct children.

**Finding 2, `relatedProcesses`:** the condition `f[2] === root` is a *process-group* match (stat field 5), and it was
accepted before the marker and start checks.
- Group members are now taken only while the started process is the one Node still holds (`groupVerified`).
- After it exits, a member counts only through the marker; otherwise it is listed as not attributable, and the search
  is incomplete.
- The stop takes the group snapshot before the kill. Members already recorded then do not make the stop incomplete.
- Marker discovery is unchanged.

**Finding 3, identity precision:**
- **Windows** keeps the full creation FILETIME (100 ns, as digits; it was ms, with a ±1 ms tolerance). The table reads
  `Process.StartTime`, since CIM stops at microseconds. The stop script compares the FILETIME on the held handle
  exactly, plus the parent id read while the handle is held, before `Kill()`.
- **Linux:** `/proc` start ticks are 10 ms. An id plus ticks is now never enough to stop a process.
  - A helper holds a pidfd for each process from when it is found until the stop ends. `bind` opens the pidfd first,
    reads the ticks, then checks the pidfd's process is still running: while it runs no other process can have its id.
  - `kill` and `alive` act only through held pidfds: an id is never opened again.
  - Remaining gap: a process found in a `/proc` read, then replaced in the same clock tick by a process with the same
    id before its pidfd is taken (milliseconds), would be bound as the replacement. This needs the id space to wrap
    within that tick.
- **Where identity cannot be proved, nothing is stopped:** no python3 or pidfd, no FILETIME or parent id, macOS.

**Tests** (`tests/devServerOwnershipTest.ts`, section 19, written first: 16 checks failed against the previous patch):
- a stale parent older than the server;
- a root id given again (twice) whose later owners start children;
- missing root, child and grandchild creation times;
- a group whose leader is not verified;
- an id with start ticks alone (all a same-tick reuser shares);
- **a real same-tick reuse:** in a new process-id namespace, the kernel gave B both A's id and A's clock tick. A's held
  pidfd stopped nothing, and B kept running;
- Windows FILETIME one tick and 1 ms apart, the script's exact comparison and parent check, and the table keeping all
  digits;
- genuine descendants still found.

Sections 17 and 18 follow the new contract: an exited root needs its lifetime, and on Linux a stop by id needs a held
pidfd.

Deliberate breaks (7, in scratch copies, all caught; none adds a way to signal a process):
- no lifetime window;
- missing times accepted;
- an unverified group taken;
- a start-time tolerance;
- the Windows ms tolerance;
- no Windows parent check;
- the Windows table back to ms.

The five breaks auto mode blocked earlier were not run.

`tests/runAll.ts`: the ownership test gets its own time limit (310 s; measured 124.5 s on Linux). Five cases wait out
the 15 s start limit on purpose, and the new sections took it past the default 120 s. The full suite had stopped it at
124 s.

**Not verified on Windows:**
- the table script (`Process.StartTime` for every process; access-denied ones get no time, so they cannot be taken);
- the kill script (FILETIME and parent check on the handle);
- the lifetime window;
- stops are slower: about five PowerShell calls each.

## Step 1 (owner's decision, 2026-12-18): cleanup levels

> **Owner's decision:** "UNVERIFIABLE for the overall cleanup result until proper process containment is implemented.
> Do not retain an overall VERIFIED status with merely reworded messaging." It replaces decision 2 above. Approved as
> step 1 of the focused investigation (finding D1: a process that hid from every search left a Linux stop verified).

**Three levels**, reported separately:

| Level | Meaning | In the result |
|---|---|---|
| 1. One process | That process (id and start time) confirmed ended: Node's handle (the started process), a held pidfd (Linux), a .NET handle (Windows); also, named as such, a complete process table or the system saying no such process runs. Never "not found by a search" | `stops[].processes[]`: `terminated`, `evidence` |
| 2. Every tracked process | Every process JARVIS found and tracked, and the started one, has level 1 | `stops[].trackedCleanupVerified` |
| 3. The whole workload | Proved by containment (Linux cgroups, Windows Job Objects) | `workloadCleanupVerified: false`, `containment: 'none'`: not implemented, never claimed |

**Status** (corrected after review, owner's decision "ask the handle, then decide", 2026-12-18):
- **failed:** a process known to be the server's still runs (its pidfd or handle says so, or its table entry still
  matches), or may not be stopped (EPERM: it exists); or the root still runs; or the port stays open;
- **unverifiable:** everything else, including a process whose end could not be confirmed:
  - its state could not be read and no handle could answer;
  - its identity could not be established (no pidfd, or no full creation time), while its id still answers;

  Such a process is named in the text, and the second level is then not met;
- never verified.

A process whose state cannot be read is first asked through the handle JARVIS holds and stopped through it. Before
this correction, such a process was never signalled at all; a probe showed it still running after a FAILED stop. And
before step 1, the same path reported unverifiable with the word "stopped".

The text says that every process found and tracked was confirmed terminated (and "each through a handle on that exact
process" when all were), names any gap in the search, and always ends: "complete cleanup could not be verified: JARVIS
cannot yet contain a server's processes, so a process that detached itself and hid from the search cannot be ruled
out". "Nothing left running" and "fully checked" are gone.

**Change** (`tools/devTools.ts`):
- `ProcessReport`, `EndEvidence`;
- `stopAndWait` judges each record with its evidence (its state decided exactly as before);
- before judging, it waits up to 1 s for a pidfd that lags behind `/proc`. A killed Node process's main thread can
  show as a zombie while its other threads still exit, and the pidfd only reports the end once all have. Found by a
  failure in the full suite: 2 of 40 repeated stops under load had the child "confirmed" by process state instead of
  its pidfd. After the wait, 0 of 100;
- `treeFinding` wording; `stopServer` levels and status. No protected file changed.

**Tests first** (written before the change; 20 ownership checks, 1 `devStopPortLagTest` and 1 `filesAndDevToolsTest`
check failed against the previous code):
- new section 20:
  - 20a: a clean stop of a server and its detached child: unverifiable, the three levels, each process confirmed
    through a handle, the wording, no overclaim;
  - 20b: R-D1, a process started for the server with `setsid -f` and an empty environment. It is missed (watched
    through the test's own pidfd), and the stop is unverifiable, not verified and not failed; an unrelated process is
    untouched;
  - 20c: an incomplete search with every tracked process ended: unverifiable, saying both;
- changed expectations, from verified to unverifiable on Linux:
  - the ownership test's `stopStatus` (11a, 11b, 12e, 15), 12a–12h, 12e's fields, and 18j;
  - `devStopPortLagTest` check 1;
  - the stop check in `filesAndDevToolsTest`;
- 13b–13e, after review:
  - 13b: may not be stopped (EPERM), so failed;
  - 13c: state unreadable, asked and stopped through its pidfd, confirmed (unverifiable overall);
  - 13c': state unreadable with no handle: unverifiable, naming it;
  - 13e: identity not established, id still answers: unverifiable, naming it, not stopped by the bare id.

  An intermediate version had made 13c failed; the review found that this rested on no evidence that the process
  ran.

**Still open** (later steps of the investigation):
- W1 and W1b (Windows outcomes keyed by bare pid; a parent-id mismatch counted as ended) can make a level-1 or level-2
  claim false on Windows: step 2, blocking;
- D2a and D2b (the round limit), B1–B3;
- containment itself, in separate PRs.

## Steps 2–7 (owner-approved "fix it and then move to the next problem", 2026-12-19)

Each step was done test-first. The new checks failed against the code before the step, and pass after it. Windows
paths were exercised only by simulation on Linux (`process.platform` replaced, every lookup replaced, ids that cannot
exist), so none of this is verified on Windows.

| Step | Finding | Change (`tools/devTools.ts`) | Tests |
|---|---|---|---|
| 2 | W1 (High, Windows): kill outcomes kept per bare pid, so a later process given the same id inherited "stopped" | Outcomes kept per identity (pid and creation time); one target per id in a stop call | 21c: the later process is reported still running (failed) |
| 2 | W1b (High, Windows): the same creation time with another parent counted as ended | Kill script answers `mismatch`; the new exported `judgeRecordElsewhere` keeps it running and not identified (unverifiable, named, never killed) | 21a, 21b, 21d |
| 3 | D2a: processes found only by a later tree read were never stopped | Tree finds count as new; the search and stop steps are one loop | 22a |
| 3 | D2b: the 4-round limit ended the search without saying so | One more search after the last round; if it finds more, they are stopped and the search is reported incomplete ("processes were still being started …") | 22b |
| 4 | The pidfd helper ignored the stop's deadline | `openProcessBinder(signal)`: after the deadline a request may take at most 0.5 s | 23: a helper that stops answering; the stop ends in about 3.6 s with a definite result; the stand-in is not left running |
| 5 | Same-tick pid reuse between a search and the pidfd | The helper re-checks, on the pinned process, why it was taken (its parent, the server's group, or the server's marker in its environment: buffer zeroed, nothing kept); otherwise `unattributed`, not bound | 24a, 24b (helper); 24c: a process named by a stale search is never stopped |
| 6 | Windows: children made just before their parent ended were missed | The started process's lifetime ends when Node saw it exit (its handle held until then); an ended known process keeps a lifetime (creation to a moment it certainly ran), passed to tree reads (`deadParents`) | 25a–25d |
| 7 | "Denied" was believed before the held handle; the root's entry could say "unconfirmed" while the text said "still running" | The handle is asked first; the root's entry is "running" while Node has not seen it exit | 13f, 13g |

**Test changes made only to keep a simulation faithful:**
- **13b** now also simulates the denied kill. Real EPERM denies the kill too, and since step 7 the handle is asked first. Its expectation is unchanged.
- **22a's fixture** records X's true parent. Since step 5, a false parent is rightly refused.

**A9 (owner-approved "Approve A9 fix", 2026-12-19; protected `core/toolRegistryV2.ts`):** a failed check now keeps the
tool's own output, already redacted, in `ToolResult.details`. The sentence, `success: false`, `VERIFICATION_FAILED` and
the verification are unchanged, so a failed `stop_server` still gives each process and the cleanup levels. The
diagnosis, plan and verification are in `a9-failed-check-details.md`.
Tests: `tests/registryFailedCheckDetailsTest.ts` (new) and ownership section 26.

**Still open, needing the owner's approval:**
- the bare-pid cleanup in `tests/scenarioIntegrationTest.ts` (main branch, a separate PR);
- the five isolated breaks;
- Windows verification;
- containment.

## First Windows CI run of the full fix (`b19e548`, 2026-12-19)

| Job | Result |
|---|---|
| `build-and-test` (Linux) | success |
| `python-checks` | success |
| `windows` | failure after 24 min (an ordinary test failure, not a lost runner): 335 passed, 2 failed |

What failed, and what was done (tests first; Windows simulated on Linux):

| # | Failure | Cause | Fix |
|---|---|---|---|
| F1 | `registryFailedCheckDetailsTest`: its 4 checks passed, then cleanup failed | Windows refuses to remove the current folder (EBUSY) | The test leaves the folder first |
| F2 | Section 8: a start whose time ran out left the server's children running ("JARVIS could not stop processes …") | The kill script was given the call's already-aborted signal, so PowerShell never ran | The kill script gets its own limit, at most 1.5 s after the deadline (27a; the committed code answered "unverified", the fix "stopped") |
| F3 | 11d expected "unverifiable" | On Windows, stopping `cmd.exe` does not stop its children: without a tree, the server's process keeps the port, and the stop is failed ("port still open") | Expectation per platform. Never verified; "could not check" required |
| F4 | Section 15: "outcome unknown" (5 s) | After the deadline, more tree reads (one PowerShell run each, up to 1.5 s) | No tree read after the deadline on Windows or macOS; the search is reported cut short (27b: 4.5 s, a definite result) |
| F5 | 20a "claims nothing more" | The pattern `/fully checked/` also matched the honest "not fully checked" | Pattern corrected |

## Status

IMPLEMENTED, LINUX-VERIFIED (also in an empty network namespace and as an unprivileged user). First Windows CI run
(`7531253`): runner lost, no log, cause unconfirmed. The identity-checked stop (review 2: full FILETIME and parent on
Windows, held pidfds on Linux) is not yet run on Windows. Step 1 (2026-12-18): a stop reports the three cleanup levels
and is never verified; Linux-verified, not run on Windows. Steps 2–7 (2026-12-19): the remaining PR 2 findings
fixed test-first, except the protected-file one; Windows paths simulated on Linux only. No push without approval.
