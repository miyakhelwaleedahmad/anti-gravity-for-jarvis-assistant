# The film look of the JARVIS window, first part

## 01 Issue

The owner's decision (`docs/implementation/JARVIS_NEXT_FEATURES.md`): the window looks like the film screens, right after
the self-aware layer, all of it in Rust. The drawing is `docs/implementation/look/screen.jpg`.

Measured before, on the owner's PC (2026-12-26, HD 5000 series): 288, 103 and 46 pictures a second with the old orb in
low, normal and high quality. 30 looks smooth.

## 03 Change

- `interface/src/film.rs` (new): the globe, panels with a cut corner, round instruments, the ruler. Window 0.10.0.
- The first page uses it. A window too small for it keeps the page with plain cards.
- Every other screen: the same panels and title letters, and the globe at the side instead of the old orb. The small orb
  on the desktop stays as it was.
- Two fonts with their licence (SIL Open Font License) in `interface/fonts`: Michroma and Saira Semi Condensed.
- `system/interfaceViews.ts`: the overview also sends `meters` (JARVIS's processor time, free memory of the PC, how many
  tools have worked, the time zone).

Everything drawn is real. The ruler is the day: now in the middle, a mark where a goal is due. The camera's left and
right, the distance scale and the sound level of the drawing are not there: JARVIS does not measure them yet. A value
that is not known is a dash.

## 05 Verification

| Check | Result |
|---|---|
| Rust tests | all pass; `tests/film.rs` (new) has 5 |
| `tests/interfaceViewsTest.ts` | 76 checks pass; both sides know the same fields |
| The real window on Linux with JARVIS's own Control Center | `window.jpg` |
| Time for the globe, development machine | 0.14 ms a picture; the old orb took 0.6 to 4.6 ms |
| The owner's PC | **not run yet** |

## Known limits

- The opening sweep of light and the panels that draw themselves are not built yet.
- The menu and the buttons keep their old shape.
