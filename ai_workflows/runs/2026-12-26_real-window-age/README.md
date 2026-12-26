# 2026-12-26: Old window information shows its real age

> **Approved by the owner** as part of phase 1 (2026-12-26, "Start phase 1"). No protected file.
> Phase 1.5 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

1. While PowerShell is busy (10 to 30 s at a time on the owner's PC), a background poll gets the last window list again.
   It was stored with the time of the poll, so the planner read "apps (0s ago)" for an old list, and it never counted as
   stale.
2. `get_open_apps`, `get_active_window` and `is_app_open` gave such a list without a word about its age.
3. When the script failed inside PowerShell, it answered with empty lists: "nothing is open".

## 03 Change

1. The list carries the time it was read (`readAt`); the world state keeps that time.
2. A list older than 60 s is said to be not readable by the three read tools. `get_system_state` shows
   `windowsAgeSeconds`.
3. The script reports its error. A poll then says why; an action reads the windows another way, as when PowerShell is busy.

Files: `perception/{windowsState,systemStateObserver,readTools}.ts`, `core/worldState.ts`.

## 05 Verification

| Check | Result |
|---|---|
| `tests/realWindowAgeTest.ts` (new) | before the change 12 of 15 checks fail; after, all pass |
| 24 related tests: windows, apps, read tools, world state | pass on Linux, with a stand-in for PowerShell |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- The list still holds one window for each program and at most 20. Phase 3 replaces this reading by Windows events.
