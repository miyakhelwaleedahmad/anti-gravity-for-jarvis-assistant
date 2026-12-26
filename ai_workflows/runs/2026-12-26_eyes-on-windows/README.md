# 2026-12-26: Eyes on Windows

> No protected file changed. Phase 3, part 2 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> The owner allowed program names ("Start phase 3", 2026-12-26; plan, part D, question 2).

## 03 Change

- `jarvis-mind` looks once a second (`interface/mind/src/looking.rs`, five questions to Windows) and tells JARVIS only when
  something changed and stayed for two looks: the name of the program in front; whether the owner is there (no key or mouse
  for five minutes: away; a full-screen film: there), or the PC is locked; whether something fills the screen.
- **Not read at all:** window titles, page addresses, text, pictures, keys, sound. The name of a password manager is not
  told (`interface/mind/src/eyes.rs`). Behind the lock no program is told. Nothing of it is written to disk, given to an AI
  model or put into a plan.
- JARVIS takes it over the layer's own key, checks its form and forgets it after 90 seconds (`system/mindFeed.ts`,
  `core/scene.ts`).
- JARVIS's own warnings wait for a good moment: the owner is there and nothing fills the screen
  (`self_healing/alertManager.ts`). They wait up to an hour, at most the three newest; all are in the window at once.
  Answers never wait.
- The window's "PC control" screen has a card, "What JARVIS sees here" (window version 0.9.3).
- `JARVIS_EYES=off` closes the eyes; the rest of the layer goes on.

## 05 Verification

| Check | Result |
|---|---|
| Rust tests (7 new for the eyes), lint for Linux and Windows, format | pass |
| `tests/sceneTest.ts` (new) and the tests of the connector, window, start and warnings | pass on Linux |
| The real Windows program under Wine with JARVIS's real connector | it named the desktop, then Notepad; 3.4 MB of memory, no measurable processor time in 20 s |
| Full screen, away, locked | rules tested; **Windows's own answers not seen yet**, Wine does not imitate them |
| The owner's PC | passed on 2026-12-26: program in front, full screen, locked (run record `2026-12-26_picture-of-now`) |

## Left out on purpose

- Window titles: the owner has named no app for them.
- "Screen off": it is covered by "away" and "locked".
- Other things JARVIS says unasked (results of goals and agents) do not ask for a good moment yet: phase 6.
