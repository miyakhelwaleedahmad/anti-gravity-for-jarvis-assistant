# 2026-12-25 to 2026-12-26: The JARVIS window, in Rust

> **Protected files changed:** none. `.env` was not touched: the owner added `JARVIS_CONTROL_CENTER=1`.
> The owner approved the plan, chose the orb (Fusion), and accepted the result on their PC on 2026-12-26.

## 1. Summary

JARVIS has a native Windows window: a large energy core that shows what JARVIS is doing, 16 screens with JARVIS's own
data, and a small round orb on the desktop with a small panel. It is one Rust program, `interface/`. JARVIS itself
stays in charge: the window shows what JARVIS reports and passes on what the owner types or clicks.

It works on the owner's PC. Not everything was tried there; section 13 says what was not. Approval requests are shown
but not answered in the window, which is the owner's decision to make.

![The main window with test data](window.png)

## 2. What was there already

There was no Rust and no other interface, only one small page of the Control Center (`system/controlCenter.ts`), which
listens on this PC only and has a login, a session and checks against other web pages. The window uses that door. The
page and the CMD window stay as a backup. The orchestrator, agents, tools, memory, voice, model routing, permissions
and approvals were not changed.

## 3. How it is built

```mermaid
flowchart TD
  subgraph JARVIS["JARVIS (Node.js, TypeScript, Python): in charge"]
    B[State, tasks, agents, tools, memory, voice, approvals]
    F["interfaceFeed.ts and interfaceViews.ts: read only"]
    C["controlCenter.ts: 127.0.0.1, login, session, CSRF check"]
    B --> F --> C
    C -- "message, stop, fixed actions" --> B
  end
  subgraph RUST["jarvis-interface.exe: one process"]
    L["link.rs, desk.rs: one logged-in connection"]
    A["app.rs: one shared state"]
    M[Main window and 16 screens]
    E["energy.rs, orb.rs: energy core"]
    O["Small orb: picture.rs, desktop_orb.rs"]
    P[Small panel]
    L --> A
    A --> M --> E
    A --> O
    A --> P
    O -- "click" --> A
    P -- "message, stop" --> A
  end
  C <-- "HTTP on this PC" --> L
```

- **Toolkit:** `eframe`/`egui` with OpenGL. Its other renderer needs newer graphics cards than the owner's.
- **Shared state:** the main window owns it. The orb and the panel get a copy and report clicks; they decide nothing.
- **Live state:** the window asks `GET /api/live` and JARVIS answers when something changes. Screens are read with
  `GET /api/view` only while they can be seen.
- **Without JARVIS:** the window says Offline and what to do, and connects by itself when JARVIS is back.

## 4. Energy core

The core is calculated in Rust as triangles whose light is added together: a crystal, a glass ring, silk, circling
lights and particles. There are no pictures, videos or shaders of our own. There are 14 looks, each with words and an
outline shape, so colour is never the only signal. Three qualities (automatic or chosen), a switch that turns movement
off, and no drawing while the window is minimized. A look follows JARVIS's real state; "Play all" is marked as a demo.

## 5. Small desktop orb

![The small orb in its 14 states, on white and on blue](small-orb.png)

The first version was a see-through OpenGL window. On the owner's PC it had a white square behind it, because the old
graphics driver ignores see-through windows. The orb is now a Windows layered window: the processor draws a picture in
which every pixel says how solid it is, and Windows puts it on the desktop. It stays on top, does not take the
keyboard, is not in the taskbar, and lets clicks beside the round part through.

One click opens the panel, a double click brings the main window back, dragging moves it and the place is remembered.
It follows the scale of the screen the main window is on. A place on a second screen is not kept after a restart.

## 6. Screens

Overview, Conversation, Voice, Tasks, Agents, Tools and skills, Browser, PC control, Memory, Goals and projects,
System health, Approvals, Activity, Notifications, AI models, Settings.

JARVIS does not report these, and the screens say so: microphone level, open browser tabs, projects, money spent.

## 7. Files

New, in Rust (`interface/`): `src/` with `main`, `lib`, `app` (windows and settings), `companion` (orb and panel),
`desktop_orb` (Windows calls), `picture` (small orb), `orb` and `energy` (core), `smooth` (quality), `link`, `live`,
`desk`, `views` (JARVIS), `screens`, `parts`, `theme`, `settings`, `single` (one window at a time), `pc_check`; `tests/`,
`examples/`, `README.md`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `rustfmt.toml`, `.cargo/config.toml`, `.gitignore`.

JARVIS's side:

| File | Change |
|---|---|
| `system/interfaceFeed.ts` (new) | The live state from JARVIS's events; reads only |
| `system/interfaceViews.ts` (new) | The data of the screens; reads only |
| `system/interfaceWindow.ts` (new) | Opens the window with JARVIS, unless `JARVIS_INTERFACE=off` |
| `system/controlCenter.ts` | `/api/live`, `/api/view`, `/api/message`, `/api/stop`, `/api/shutdown` |
| `tests/interface{Feed,Views,Window}Test.ts` (new) | Their tests |
| `tests/runAll.ts`, `.env.example` | No window opens during tests; the setting is documented |
| `.github/workflows/ci.yml` | A job that checks, tests and builds the window on Windows |

Deleted: the temporary plan `docs/implementation/JARVIS_RUST_INTERFACE_PLAN.md`, as the owner asked.

## 8. Dependencies

Rust only; JARVIS itself got none. The program is one file of about 9 MB.

| Package | Version | For | Considered instead |
|---|---|---|---|
| `eframe` (`egui`) | 0.38.1 | Windows, text, drawing, screen readers | iced, Slint: no need shown for them |
| `serde`, `serde_json` | 1.0.230, 1.0.157 | JARVIS's answers and the settings file | none |
| `ureq` | 3.6.0, without TLS | HTTP to this PC | an async client: more than one connection needs |
| `memory-stats`, `cpu-time` | 1.2.0, 1.0.0 | The PC check | none |
| `windows-sys` | 0.61.2, Windows only | The small orb's window | `windows`: larger; this one was in the build already |

## 9. Security

- The window reads the login token JARVIS keeps in `data/security/control_center_token`. It never shows, logs or
  saves it. The connection goes to `127.0.0.1` only, and JARVIS still checks login, session, CSRF, Host and Origin.
- Whoever holds that token can send JARVIS a message as if typed in the CMD window. Risk levels, permissions and
  approvals still apply. While an approval waits, messages are refused, so a message is never taken for a "yes".
- Neither a click nor a double click on the orb answers an approval. The window has no Approve button.
- Direct Windows calls (`unsafe`) are in `desktop_orb.rs` only, plus one line in `app.rs` that asks the graphics driver
  for its name. Everywhere else the compiler refuses them.

## 10. Tests

| Check | Where | Result |
|---|---|---|
| `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` | Linux; clippy also for Windows | PASS |
| `cargo test` | Linux, and Windows on GitHub | PASS (64) |
| `pnpm run typecheck` | Linux | PASS |
| `pnpm test -- --only=interfaceFeedTest`, and `interfaceViewsTest`, `interfaceWindowTest`, `controlCenterTest` | Linux | PASS |
| Full JARVIS suite | GitHub, Linux and Windows | PASS (`build-and-test` and `windows` on `941c1d4`) |
| The Windows program with the real Control Center: states, panel, fast drag, remembered place, double click with an approval waiting | Wine | PASS |
| The same on a Linux test desktop, and every screen against JARVIS's real modules | Linux | PASS |
| Opens with JARVIS, connects, connects again after a restart of JARVIS | Owner's PC | PASS |
| No square behind the small orb | Owner's PC | FAIL with 0.9.0, PASS with 0.9.1 |
| Click opens and closes the panel; drag; double click; the words follow JARVIS's voice; Stop ends speech | Owner's PC | PASS (the owner: "All five work") |

## 11. Speed on the owner's PC

Windows 10, AMD Mobility Radeon HD 5000, OpenGL 3.3, 1920 x 1080. Measured by the window's own PC check, version 0.9.0:

| | Low | Normal | High |
|---|---|---|---|
| Pictures a second at full speed | 288 | 103 | 46 |
| One picture | 4 ms | 11 ms | 25 ms |

In normal use: 9.8% of the whole processor and 76 MB of memory.

**Not measured:** the same numbers for 0.9.1, processor use while minimized or without movement on this PC, the start
time, and the load on the graphics card. On the cloud machine the picture of the small orb takes about 1.2 ms.

## 12. Known limits

- Approvals are answered by voice or in the CMD window. An Approve button needs the owner's decision.
- There is no drawing without OpenGL. If the window cannot open, a text in Notepad says why, and JARVIS works as before.
- The small orb cannot be reached with the keyboard. Everything it does can also be done in the main window.
- If Windows refuses the orb's own window, the old OpenGL one is used, which may have a square behind it.
- The program is not in the repository's main branch. It is built by the `interface` job and carried by the branch
  `claude/jarvis-window-program`.

## 13. Acceptance list

PASS means seen working, not only written. "PC" is the owner's PC.

| Requirement | Result | Seen on |
|---|---|---|
| The new interface is Rust only | PASS | JARVIS's old Control Center page is still there as a backup |
| Dashboard, navigation, resizing | PASS | Tests, Linux, Wine; on the PC the window and settings |
| Every main module has a screen with real data | PASS | JARVIS's real modules on Linux |
| Missing things are named, nothing invented | PASS | Tests |
| Core matches the chosen design, follows the real state | PASS | PC |
| Low quality and no-movement setting | PASS | Tests, Linux; low quality also in the PC check |
| Graphics fallback | PARTIAL | Lower quality and an explanation, but no drawing without OpenGL |
| Loss of the graphics card while running | NOT TESTED | |
| Small orb: real Windows window, no background, on top | PASS | PC |
| Click, panel, drag, main window comes back | PASS | PC |
| Place remembered after a restart | PASS | Linux; saved under Wine; not tried on the PC |
| One program at a time | PASS | Test, Wine |
| JARVIS goes on while the window is minimized or closed | PASS | Linux, Wine |
| Several screens, a screen unplugged, other scales | NOT TESTED | Only the calculation is tested |
| Voice: words follow, Stop works, no second microphone use | PASS | PC; the window never opens the microphone |
| Typing to JARVIS | PASS | Linux, Wine; not reported from the PC |
| JARVIS's own parts stay in charge; no second backend or database | PASS | Code: the new files only read and pass on |
| Approvals shown in full; the orb cannot approve | PASS | Tests, Wine |
| Wrong login is refused, no key or token shown | PASS | Tests |
| Shut down with a second click | PASS | Linux |
| Speed measured on the real PC | PARTIAL | See section 11 |

## 14. For the self-aware layer

That is a separate mission and was not begun. It can use, without changes to the window:

- `system/interfaceFeed.ts`: one live state (state, detail, waiting approval) with a counter for changes.
- `system/interfaceViews.ts`: one function for each screen; a new screen needs a function here, a type in
  `interface/src/views.rs` and a drawing in `screens.rs`. `interfaceViewsTest` keeps both sides the same.
- `interface/src/energy.rs`: the states and looks; a new state needs words, a look and a line in `live.rs`.
