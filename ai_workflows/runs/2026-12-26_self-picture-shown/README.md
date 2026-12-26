# 2026-12-26: JARVIS says and shows what it knows about itself

> No protected file changed. Phase 2, part 3 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> Built while the owner was away ("do the work from my side", 2026-12-26).

## 03 Change

With the self-aware layer running (`core/selfPicture.ts` holds its picture):

- "Check yourself" adds one sentence, for example: "Of my 86 tools, 9 have worked, 1 fails (web search), 75 were not tried
  yet and 1 cannot run on this computer." The console lists the parts, and each failing tool with its counts.
- "What can you do?" says which tools fail at the moment and how many were not tried yet.
- System health in the window has a new card, "What JARVIS knows about itself" (window version 0.9.2).

Without the layer, or 90 seconds after its last picture, the answers are the same as before and the card says that the
layer is not running. The picture is only said and shown: nothing is allowed, refused or done because of it.

## 05 Verification

| Check | Result |
|---|---|
| `tests/selfPictureTest.ts` (new), `interfaceViewsTest`, and the self-check, "how are you" and Control Center tests | pass on Linux |
| Rust tests, lint, format | pass on Linux |
| The real program, the real connector and JARVIS's real tool registry together | one working and one failing tool were counted and named correctly in both answers |
| The owner's PC | **not run yet** |

## Known limits

- "Not tried yet" means: not since the layer started. Keeping the counts on disk waits for the owner's answer.
- "Which model do you use?" is answered as before.
- "How are you?" already reads the same health record (phase 1.4) and does not need the picture.
