# 2026-12-13: Read Obscura's program file once at start-up

> **Approved by the owner** (2026-12-13), after a read-only investigation and a measurement on the owner's PC.
> The owner chose a read at JARVIS start-up only, not before every Obscura start, and authorized two lines in
> the protected `jarvis.ts` (one import, one call) for this feature only.

## Why

Starting Obscura froze JARVIS for 8.9 s and 16.0 s on the owner's PC (2026-12-13 logs): everything from
"start requested" to "process exists" is synchronous (cross-spawn opens `obscura.exe` to look for a shebang,
then Windows creates the process), and both read the 76 MB file from a busy disk. While it ran, JARVIS handled
no messages (the wake word got "pause" and "resume" in the same second).

A measurement script on the owner's PC (outside the repository, `obscura.exe --version` only):

| Run | Result |
|---|---|
| File not cached, read in the background first | read 4,625 ms with no event-loop delay; then the blocking open 1 ms and launch 16 ms |
| File cached, launched directly (three runs) | launch 16 ms |

Not measured: a launch straight after a fresh Windows boot without the read (the owner chose to go ahead on
the evidence above).

## Change

- `control/obscura/obscuraSupervisor.ts` (not protected):
  - `readProgramFile`: reads a file to its end in 1 MiB chunks on Node's thread pool and keeps nothing.
  - `readProgramOnce()`: reads the configured program once; never throws, never starts Obscura. Not set up:
    one line, skipped. Failure or over 30 s: a warning (file name only), and Obscura starts as before; never
    counted toward the three-start limit.
  - A start asked for while that read runs waits for it asynchronously, before the 30 s start limit begins;
    `stop()` ends the wait at once ("stopped while it was starting", no process, not counted). The start line
    and `lastStart.bootReadWaitMs` show the wait; spawn is timed from the end of the wait.
  - `scheduleObscuraBootRead()`: runs it once, 15 s after start-up, on a timer that does not keep JARVIS running.
- `control/obscura/obscuraConfig.ts` (not protected): `bootReadDelayMs: 15000`, `bootReadTimeoutMs: 30000`.
- `jarvis.ts` (protected, owner-authorized): the import and `scheduleObscuraBootRead();` after the health checks
  start. Nothing else.

Unchanged: the three-start limit and five-minute cooldown, the idle stop, the 30 s start and 40 s call limits.

## Limits

- Windows may drop the file from its cache later (it had after about 11 hours with about 2 GB free memory), and
  a start then blocks as before, likely shorter than at boot. The freeze is not eliminated.
- An Obscura request in the first 15 s comes before the read and blocks as before.
- The read adds 76 MB of disk reading about 15 s into start-up.

## Tests

`tests/obscuraBootReadTest.ts` (written first; 48 checks): the reader (whole file, 1 MiB chunks, many event-loop
turns, abort, missing file), scheduling (once, 15 s, unref'd), not set up, read error, timeout, a start during
the read (waits, one read, logged), a start after it, stop while waiting (at once, no process, not counted), the
wait and the start limit, two requests during the read, the `jarvis.ts` wiring, and the unchanged limits.

Deliberate breaks, all caught: the call removed from `jarvis.ts`; a blocking whole-file read; no wait; a read
error thrown; a read failure counted toward the start limit; `stop()` not ending the wait (first missed: the
read's own 30 s limit ended the wait; the test now requires the start to end within 2 s of `stop()`).

## Status

IMPLEMENTED, LINUX-VERIFIED. Windows CI and the owner's PC: not yet (no push without approval).
