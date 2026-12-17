# 2026-12-17: The dev tool starts and stops only what it can prove

> **Approved by the owner** (2026-12-15 to 2026-12-17), in stages: the ownership check and the hook gate; Windows fixes A
> (netstat in any language) and B (bounded taskkill, the started tree checked); then, after an independent review and
> a read-only investigation of its six findings, the remediation below with four decisions:
> 1. the Linux start marker, with strict safeguards;
> 2. Windows and macOS: unverifiable whenever detached processes cannot be ruled out;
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
  - unknown (makes the stop unverifiable).
- **Tree reading**: a `/proc` entry that cannot be read (other than an ended process) makes the tree unreadable, never
  silently smaller.
- **What a stop reports**: three facts per server (root process ended; port closed; process tree verified), as text and
  in `stops[]`.
  - Verified only when all three hold and the search was complete: on Linux.
  - Windows and macOS report unverifiable after a stop that worked.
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
  - the PowerShell `CreationDate` line, the netstat parser and taskkill have never run in this change;
  - a quick stop under a hard stall may still exceed the 5 s grace.
- **Linux**: a process that clears its environment and detaches, or one started under another user (`sudo`), is not
  found by the marker. One of the server's own tree or group that JARVIS may not stop is reported as still running.
- **macOS**: the group is searched; detached children are not; stops are unverifiable.

## Status

IMPLEMENTED, LINUX-VERIFIED (also in an empty network namespace and as an unprivileged user). Windows CI and the
owner's PC: not yet (no push without approval).
