# 2026-12-26: One picture of now

> No protected file changed. Phase 4 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> The owner allowed the AI model to get the name of the program in front when a question is about it
> ("Start phase 4 with names", 2026-12-26).

## 03 Change

- `core/nowPicture.ts` (new) puts together what JARVIS already knows: the owner and the program in front (the eyes), what
  JARVIS works on, and the last readings of the PC, windows, its Chrome and projects. Each fact has since when, when it was
  seen and by what. "Away" is a guess and is called one. A reading too old to be used without looking again is called old.
- Beside it the open background goals, the most urgent first, with their deadline. Goals could have a deadline before,
  but it was shown nowhere.
- The window's Overview starts with a card "Now"; the goals screen shows "Must be done" (window version 0.9.4).
- `jarvis-mind` 0.4.0 also tells for how long the program is in front and the owner here or away. It keeps that only for
  the scene that is there now: no history of programs is made.
- The planner gets two more parts, marked as data like the others: `you` and `goals` (`core/worldState.ts`).
  - The program's name goes to the AI model only for a question about it: "what am I working on", "what is this program",
    "am I away". For other requests, also "I am a vegetarian", it does not. The test holds both lists.
  - A password manager's name never goes, and no title is added.

## 04 The owner's PC check of phase 3 (2026-12-26, Windows 10)

Passed, from the owner's own readings: `notepad` in front; `chrome` in full screen from 20:08:02; locked from 20:08:12 to
20:08:50 with no program told; "here" again afterwards. Not seen yet: "away" after five minutes, and a warning held back.

## 05 Verification

| Check | Result |
|---|---|
| `tests/nowPictureTest.ts` (new); world state, window, eyes and connector tests | pass on Linux |
| Rust tests, 1 new, and lint | pass on Linux |
| The new card | looked at on the cloud machine, with JARVIS's real Control Center |
| What the AI model answers with it | **not tried**: needs the owner's AI key |
| The owner's PC | **not run yet** |
