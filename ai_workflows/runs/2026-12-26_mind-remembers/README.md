# 2026-12-26: The self-aware layer remembers what it counted

> No protected file changed. Phase 3, part 1 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> The owner said yes to keeping the counts on disk ("Start phase 3", 2026-12-26; plan, part D, question 4).

## 03 Change

- `jarvis-mind` keeps its counts in `data/mind/counts.json` (`interface/mind/src/keep.rs`): names of JARVIS's own tools and
  parts, numbers and times. Written at most once a minute, only when something changed, and when the program ends. A
  damaged file means that counting begins again.
- Failures in a row now go on over a restart. Before, a tool that had failed three times in a row "worked" again as soon
  as JARVIS was restarted, without having been tried.

## 04 The owner's PC check of phases 1 and 2 (2026-12-26, Windows 10)

Passed, by the owner: Notepad opens; PowerShell does not open by itself; "how are you"; "check yourself" and "what can you
do" with the counted tools; the card in System health; `jarvis-mind` starts with JARVIS.

Not seen on the PC yet: count after check (1.2), real window age (1.5), quiet warnings (1.6), confirmed facts stay (1.7),
long approval questions (1.8).

## 05 Verification

| Check | Result |
|---|---|
| Rust tests, 6 new, among them a damaged file, a place that cannot be written, and a restart of JARVIS and of the program | pass on Linux |
| Lint, format | clean |
| The owner's PC | **not run yet**; needs the new `jarvis-mind.exe` |

## Known limits

- When Windows or the owner ends the program by force, up to a minute of counting is lost.
