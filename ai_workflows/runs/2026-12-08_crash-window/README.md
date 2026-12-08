# 2026-12-08 — The crash limit counts crashes within 30 minutes (Phase 4, step 1 / R2)

> **Approved by the owner** (2026-12-08): "Allow three restarts. Disable the
> service on the fourth crash within 30 minutes. Crashes outside that
> 30-minute window should not accumulate." Step 1 only.
> `self_healing/selfHealingManager.ts` is not a protected file.

## 01 The inconsistency, resolved first

The code restarts a crashed service three times and switches it off on the
fourth crash (`MAX_RESTARTS = 3`, off when the count is over 3). The log line
("crashed 4 times. DISABLED") and `selfHealingRestartPolicyTest` §9 ("three
crashes are restarted, the fourth disables the service") agree.
`ARCH_SELF_HEALING.md` said "circuit break at 3", and the Phase 4 audit said
"after 3 crashes it is switched off": the wording was wrong, not the code.

## 02 Root cause

`countRestart()` only ever increased `entry.restarts`. Three crashes hours
apart therefore switched a voice service off for the rest of the run. The
wait before each restart (`3000 ms × count`) and the attempt number given to
the recovery planner also used this lifetime count, so they kept growing.

## 03 The change

- Each counted restart's time is kept (`restartTimes`); only those within
  the last `JARVIS_SELFHEAL_RESTART_WINDOW_MIN` minutes (default 30; 1 to
  1440, anything else is 30) count.
- Three restarts within the window are allowed; the fourth crash within it
  switches the service off, as before for a crash loop.
- The wait before a restart, the attempt number in the log and the attempt
  given to the recovery planner use the same windowed count.
- `entry.restarts` still counts every restart of the run (reports).
- The circuit-breaker log, alert and analytics lines say "within N min".
- Unchanged: what counts as a crash (SH-1 Option C), restarts asked for by
  "heal yourself" or a file change (not counted), the spoken alert, the
  watchdog's counted restart, the recovery planner.
- Docs: `ARCH_SELF_HEALING.md` wording; `.env.example` setting.

## 04 Verification (Linux)

- Before the change, the existing self-healing tests: `selfHealingRestartPolicyTest`
  49 passed, 1 skipped (Linux-only check); `selfHealingRestartOnceTest` 28;
  `repairRunTest` 82; `faultInjectionTest` 13; `fsWatcherReadOnlyTest` 5;
  `childEnvCoverageTest` 8; `pythonUtf8Test` 5; `selfHealInstallTest` 10;
  `selfHealingHonestyTest` 4; `watchdogUnitTest` 15. After: the same.
- New `tests/selfHealingCrashWindowTest.ts` (stand-in clock and entries; no
  process started): 4 passed, 4 failed before (the 4 passes are the
  unchanged crash-loop controls); 8 passed after.
- Deliberate-bug checks, each caught: the window ignored (4 fail); switched
  off on the third crash (3); the wait using the lifetime count (1); the
  setting ignored (1).
- Typecheck clean; full CI suite: 308 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 05 What is left

- Not checked on the PC (needs a real crash).
- Steps 2–4 of the Phase 4 plan wait for the owner's approval.
