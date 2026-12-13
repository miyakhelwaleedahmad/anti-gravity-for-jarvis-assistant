# 2026-12-12: Obscura start timing in the log

> **Approved by the owner** (2026-12-12), after a read-only investigation. Stacked on PR #75 (`f4ca129`); PR #75
> and its branch are unchanged. No protected file changed; no limit changed (start 30 s, 3 stops in 5 minutes).

## Why

On the owner's PC one Obscura start took over 15 s while JARVIS was booting (3.0 s and 7 ms when the PC was
idle, Phase C). The logs had no start duration: only task-graph timestamps, which bound the first attempt at
about 21 s (15 s limit plus about 6 s to stop the process) and let the second be estimated at about 10 s.
Without exact times, whether the 3-start limit could switch Obscura off at boot cannot be judged.

## Change

`control/obscura/obscuraSupervisor.ts`, `start()` only:

- Records when the start was requested, when the process was spawned (the SDK spawns it synchronously inside
  `connect()`), when the handshake finished, and when Obscura's tool list arrived; the total; for a start that
  did not finish, the stage (spawn, handshake, tool list), the reason (the existing error's first line, at most
  160 characters) and how long stopping it took.
- One line when it starts, labelled "slow start" at 10 s or more (a label, not a limit); one warning when it
  does not. JARVIS's own stop during a start is recorded as stopped, not as a failure.
- `lastStart` (read-only record) for the tests.
- No command, arguments, environment, keys or page addresses in the lines. Counting, the 30 s start limit and
  the 3-stops-in-5-minutes limit are unchanged.
- **No private folders** (owner's request): every start-failure text (the warning, `lastStart.reason`, the
  error JARVIS gets back, and a config error such as "Obscura was not found at …") names only the file
  (`obscura.exe`). `withoutPrivatePaths` replaces the configured program path (as written in
  `JARVIS_OBSCURA_PATH` and as resolved), then any other Windows or POSIX absolute path, by its file name:
  "spawn W:\obsecura browser\obscura.exe ENOENT" → "spawn obscura.exe ENOENT". Obscura's own error output,
  logged with the `[Obscura]` prefix, goes through the same clean-up: on Windows, cross-spawn runs a program it
  cannot find through `cmd.exe /d /s /c` (cross-spawn `lib/parse.js`), and cmd.exe's "is not recognized"
  message names the full path.

Examples:

```
[Obscura] Started (pid 9868, protocol 2024-11-05, 38 tools listed) in 2950 ms: spawn 38 ms, handshake 2830 ms, tool list 82 ms.
[Obscura] Started (pid 10016, protocol 2024-11-05, 38 tools listed) in 9842 ms: spawn 41 ms, handshake 9650 ms, tool list 151 ms (slow start).
[Obscura] Start failed after 30004 ms at the handshake (pid 10016, spawned after 38 ms): Obscura did not start within 30 s, so JARVIS stopped it. Stopping took 2011 ms.
```

## Verification

- `tests/obscuraSupervisorTest.ts` section 10: 10 checks failed before the timing change, 7 before the path
  clean-up; 79 of 79 pass after (normal, slow, timed-out and crashed starts, a program that cannot be started,
  JARVIS's own stop, no key or command in the lines, no folder in the log, the record, the error or a config
  error, the clean-up on Windows and POSIX paths with spaces and brackets, "and/or" left alone, limits
  unchanged). The "cannot be started" check was added in review: such a start was logged at the handshake, not
  the spawn; the spawn time is now recorded only once the process has an id.
- Windows CI on `10d5665` failed that check (2 of 79): on Windows the missing program starts cmd.exe, so the
  start fails at the handshake with "Connection closed". The check now expects the spawn stage except on
  Windows, where the handshake is accepted; the no-folder check covers every `[Obscura]` line, error output
  included; a new check makes the stand-in print a private path to its error output and requires only the file
  name in the log (failed before the clean-up of error output, passes after). 81 of 81.
- Deliberate breaks: 13 of 13 caught (7 for the timing, 6 for the path clean-up).
- Full Linux suite: see the PR.

## Not verified

- Not run on the owner's PC: the point of the change is to measure the real starts there.
- `browser_settings` ("set Obscura as default browser" when Obscura is not set up) reads the configuration
  itself and still names the path in its reply; it is outside this change's three files.

**Status:** IMPLEMENTED, LINUX-VERIFIED (no separate review)
