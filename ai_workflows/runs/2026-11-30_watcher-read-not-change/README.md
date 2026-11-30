# 2026-11-30 — The file watcher restarted services for files that were only read

> Owner request 2026-11-30: "can we move to next problem". Short-form record,
> filled in stage by stage. `self_healing/fsWatcher.ts` is not on the
> protected list (`_config/RUNTIME_PROTECTED_FILES.md`).

## 01 Intake

Owner's PC, 2026-11-30, first `pnpm start` of the morning (main `f8f70a1`;
no file in `voice/` or `memory/` changed by that day's `git pull`):

```
[FSWatcher] 🔄 Change detected: voice/wakeWords.py
[FSWatcher] Ignoring restart for WakeWord process as it is already running.
[FSWatcher] 🔄 Change detected: memory/vectorMemory.py
[FSWatcher] 🔄 Change detected: voice/tts.py
[FSWatcher] Triggering graceful restart of Python service: TTS
[FSWatcher] 🔄 Change detected: voice/stt.py
[FSWatcher] Triggering graceful restart of Python service: STT
```

TTS was restarted before it had connected; the greeting came about 50 s
late. The next two starts, minutes later, showed no such line.

## 02 Diagnosis

- `fs.watch` on Windows (libuv `src/win/fs-event.c`) asks
  `ReadDirectoryChangesW` for `FILE_NOTIFY_CHANGE_LAST_ACCESS` as well as
  writes. Opening a file to read it can update its last-access time, and
  Node reports that as a `change` event.
- Each Python service opens its own script when it starts, so the watcher saw
  `wakeWords.py`, `vectorMemory.py`, `tts.py` and `stt.py` "change".
- Windows (NTFS) updates the last-access time only when it is more than about
  an hour old. So it happened on the first start of the morning and not on
  the next two.
- The watcher ignores events for the first 10 s (`STARTUP_GRACE_MS`). The
  first start took 11.95 s ("Total Core Bootstrap Time"), so these events
  came after the grace period; the later starts took about 0.5 s.
- `fsWatcher.ts` never checks that the file's content changed.

## 02b Reproduction

`tests/fsWatcherReadOnlyTest.ts`, written before the change. It calls the
watcher's handler directly (Linux does not report reads) and records restarts
with a stand-in `scheduleRestart()`. On the old code: 1 passed, 4 failed
(every event restarted STT, including one for a file not modified since the
start).

## 03 Patch plan

- Before acting on an event, `fsWatcher.ts` reads the file's modification
  time. If it is not newer than the JARVIS start (or than the last change the
  watcher acted on for that file), the file was only opened: log
  `… was opened, not changed — ignored.` and do nothing.
- A real edit (a newer modification time) restarts the service as before, and
  each edit restarts it once. A file that cannot be read (deleted) is handled
  as before.

## 04 Implementation

`self_healing/fsWatcher.ts`: `start()` keeps the base folder; the new
`wasModified()` compares the file's modification time with the start time and
with the last change acted on (`lastActedMtime`); `handleFileChange()` logs
`<file> was opened, not changed — ignored.` and returns when it is not newer.
`tests/fsWatcherReadOnlyTest.ts` added (found by `tests/runAll.ts`).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 1 passed, 4 failed |
| Pass-after | 5 passed, 0 failed |
| Related test | selfHealingRestartPolicyTest 49 passed, 1 skipped |
| Typecheck | clean |
| Full CI (Linux) | 270 passed, 0 failed, 9 skipped |

On the PC: the first start of a day (or after an hour without JARVIS) should
show `voice/tts.py was opened, not changed — ignored.` (if Windows reports the
read) instead of `Triggering graceful restart of Python service: TTS`. An
edited `.py` file still restarts its service.

On the owner's PC (2026-11-30, `2f26258`): `fsWatcherReadOnlyTest` 5 passed,
0 failed. In the `pnpm start` that followed, the reads of `stt.py`, `tts.py`
and `wakeWords.py` came 1–2 s after the start, inside the 10 s grace period
(`Ignoring early change (startup grace)`), so no restart happened and the new
check was not reached in a real start. Not yet seen live: a read event after
the grace period.

## 07 Closure

Status: implemented; test verified on Linux and on the owner's PC; the live case (a read after the grace period) not yet seen. 05b review: no
separate review session.
