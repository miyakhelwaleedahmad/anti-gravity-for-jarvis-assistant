# JARVIS Rust interface: plan

Temporary file. It joins the owner's Rust interface prompt with the earlier
interface plan. **It is deleted when phase 9 is accepted by the owner.**

- Started: 2026-12-25, from `main` `9c57742`, branch `claude/rust-interface`.
- Replaces the 2026-12-10 choice ("Option A", a browser page at
  `127.0.0.1:7790`). The Control Center stays as the way the Rust app talks to
  JARVIS. Its page and the CMD window stay as backup.
- Status words: Planned / Built / Unit tested / Tested with real JARVIS /
  Seen working on the owner's PC. A phase is done only at the last one.

## 1. What exists today (read from the code, nothing changed)

| Question | Finding |
|---|---|
| Rust in the project | None: no `.rs` file, no `Cargo.toml` |
| Other frontend | One small page, `system/controlCenter/index.html` |
| Local door for an interface | `system/controlCenter.ts`: 127.0.0.1 only, login token, session, CSRF check, Host and Origin checks, secrets removed. Off unless `JARVIS_CONTROL_CENTER=1` |
| Is that file protected? | No. It has its own tests (`controlCenterTest`, `remoteAccessTest`) |
| What it gives now | Permissions, goals, agents, model and PC readings; 6 fixed actions |
| What it lacks | Live events, conversation, tasks, approvals, tools, memory, health, alerts, sending a message |
| Live events inside JARVIS | Already announced: state changes, speaking start/end, each task step, agents, goals, alerts, PC samples |

## 2. Decisions

| Topic | Choice | Reason |
|---|---|---|
| Toolkit | `eframe`/`egui` 0.38.1 with the `glow` (OpenGL) renderer | One toolkit gives windows, text, keyboard, screen-reader support. Its source accepts OpenGL 1.4 or later, which suits an old PC |
| Not `wgpu` | Off (it is the toolkit's default) | It needs DirectX 12 or Vulkan, or a newer OpenGL. Old graphics cards often lack these |
| Not iced / Slint | Not used | No need shown that egui does not meet; one toolkit only |
| Orb drawing | Points, lines and shapes calculated in Rust, added together as light | No picture, no video, no shader language. Works on any card that runs the app |
| Windows | One program: main window, floating orb, small panel | The toolkit offers transparent, borderless, always-on-top, no-taskbar and draggable windows |
| If orb transparency fails on the PC's driver | A small Windows layered window (`windows` crate), isolated in one file | Tested in phase 1, before anything depends on it |
| Connection | The existing Control Center, extended | No second server, no second brain |
| Login | The app reads `data/security/control_center_token` itself and never shows or logs it | Same check as today; other listeners' tokens are not used |
| Place in the project | New folder `interface/` | Separate from the TypeScript code |
| Building the Windows program | On the cloud machine first; a GitHub build job later, if the owner approves the workflow change | No Rust or build tools needed on the owner's PC |

Building the Windows program in the cloud works. Not checked yet: the PC's
graphics card, and whether transparency works on it. Phase 1 answers both.

## 3. Changes to JARVIS itself

| File | Change | Protected? |
|---|---|---|
| `system/interfaceFeed.ts` (new) | Listens to existing events and reads existing status. Decides nothing | No |
| `system/controlCenter.ts` | A live feed (phase 3), "send a message", "stop", "shut down" | No |
| `jarvis.ts` | None needed. Opening the window together with JARVIS would need it: optional, asked for separately in phase 8 | **Yes** |
| `.env` | Never edited by Claude. The owner adds `JARVIS_CONTROL_CENTER=1` | Owner only |

Security effect: whoever holds the login token can send JARVIS a message as if
typed in the CMD window. Risk levels, permissions and approval still apply.
A message sent from the interface never counts as an approval, even if its text is "approve".

## 4. Screens and their real data

| Screen | Source in JARVIS | Today |
|---|---|---|
| Overview, energy core | `agentStateMachine`, `conversationBus`, `approvalGate` | Ready to connect |
| Conversation | `memoryManager` history; sending through the orchestrator | Ready to connect |
| Voice | State, speaking events, voice service health | Partial: no microphone level, shown "Unavailable" |
| Tasks and execution | `taskGraphEngine` (each step, retries, errors) | Ready to connect |
| Agents | `agentManager`, `agentEvents` | Ready to connect |
| Tools and skills | `toolRegistryV2` history and figures, `skillLoader` | Ready to connect |
| Browser | Chrome and Obscura status | Partial |
| PC control | Permission session, action log | Partial: the log has no reader yet |
| Memory | Saved facts and counts (view only) | Ready to connect |
| Goals and projects | `goalManager` | Goals ready; projects "Not implemented" |
| System health | `healthManager`, `healthLedger`, `resourceMonitor`, `llmStatus` | Ready to connect |
| Approvals | `approvalGate.pendingRequest()`, `recentDecisions()` | Showing: ready. Answering: owner decision in phase 6 |
| Activity | Tool history, goal and agent events | Ready to connect |
| Notifications | `alertManager` | Ready to connect |
| Settings | Interface settings only | New |
| AI model and usage | `modelSelection.status()`, `usageLedger` | Tokens yes; money "Unavailable" (no price source) |

Anything missing says Planned, Unavailable, Not connected, Not implemented or
Unknown. No invented number, progress or state.

## 5. Orb

Reference 1 (the core) was received on 2026-12-25. It shows an uneven,
crystal-like, see-through core, blue-white with amber on top and a cyan rim
below, inside a glass ring that is bright cyan at the lower right, blue below,
orange at the left and yellow at the top. **Reference 2 (the small desktop orb) was not received.**

Six designs were drawn in Rust for the owner to choose from: 1 Your picture,
2 Reactor, 3 Neural net, 4 Silk glass, 5 Orbit, 6 Fusion.
**Owner's choice (2026-12-25): 6 Fusion** for the centre. The small desktop orb
uses 1, which stays clearer at that size.

| Real JARVIS state | Look | Words next to it |
|---|---|---|
| `IDLE` | Slow breathing | Ready |
| `LISTENING` | Ring brightens | Listening |
| `PROCESSING_STT` | Ripple inward | Understanding speech |
| `PLANNING` | Faster inner flow | Thinking |
| `EXECUTING`, `OBSERVING` | Light runs around the ring | Working |
| `REFLECTING` | Calm inner flow | Checking the result |
| `REPAIRING` | Amber pulses | Fixing a step |
| `SPEAKING` | Waves outward (rhythm only, not real sound level) | Speaking |
| `INTERRUPTED` | Short dim | Stopped |
| An approval is waiting | Steady amber | Needs your approval |
| A step failed | Red edge | Error |
| No connection | Grey, still | Offline |

## 6. Phases

Each phase: tests first, then build, then checks, then the owner sees it.
Nothing is committed, pushed or merged without the owner's yes.

| # | Phase | Done when |
|---|---|---|
| 1 | **Foundation and PC test.** App skeleton, theme, empty main window, simple transparent orb window, `--check` that reports the graphics card and OpenGL version | It opens on the owner's PC, the orb has no black box around it, and we have real numbers for CPU and memory |
| 2 | **Energy core.** The chosen design, all states, low / normal / high quality, reduced motion | It looks right to the owner and stays smooth enough on the PC |
| 3 | **Connection.** `interfaceFeed.ts`, snapshot, live feed, login, reconnect, offline state | The real JARVIS state drives the core; closing JARVIS shows Offline |
| 4 | **Main screens.** Overview, Conversation, Voice, Tasks, Agents, Tools, Browser, PC control | Every value matches JARVIS's own record in a test |
| 5 | **Information screens.** Memory, Goals, Health, Activity, Notifications, Models, Settings | Same |
| 6 | **Approvals and stop.** Show the full request. Answering only if the owner allows it | A wrong, old or changed request can never be approved |
| 7 | **Floating orb and small panel.** Drag, remembered place, several screens, one click opens the panel, double click opens the main window, hide, exit | Checked by hand on the PC |
| 8 | **Finish.** Speed on the old PC, keyboard use, text size, starting and stopping | Idle CPU and memory measured and accepted |
| 9 | **Final check and report.** Full test run, security review, screenshots, acceptance list. Then **delete this file** | Owner accepts |

The energy core comes before the connection because the owner picks its look
first. Until phase 3 it is driven only by a visible "demo" switch.

Checks for every phase: `cargo fmt --check`, `cargo clippy --all-targets
--all-features -- -D warnings`, `cargo test`, `pnpm run typecheck`, and the
JARVIS tests through the runner.

## 7. Rules that hold in every phase

- One brain: no second orchestrator, memory, voice, model router or database.
- Local PC only. No key, token, password or cookie on screen or in logs.
- Clicking the orb never approves anything. When in doubt, refuse.
- No protected file changes without a written reason, a plan and the owner's yes.
- Old PC first: pause drawing when hidden, few frames when idle, usable with
  the animation off. Every speed number is measured, with the machine named.
- Colour is never the only signal: words go with it.
- The self-aware layer and the Obscura project are separate; not touched here.

## 8. Open questions for the owner

1. Which orb design? Answered: Fusion.
2. A picture of the small desktop orb, if a different look is wanted. Otherwise
   it uses the chosen design, simplified.
3. May the interface answer approvals, or only show them? (needed for phase 6)
   Today's rule in `controlCenter.ts` is that a click does not approve.
4. Should the window open together with JARVIS? Answered 2026-12-25: yes. It
   turned out not to need `jarvis.ts`: the Control Center opens it.

## 9. Log

| Date | Phase | Result |
|---|---|---|
| 2026-12-25 | Read-only check | Done. Six orb previews drawn. No JARVIS code changed |
| 2026-12-25 | 1 | Built and unit tested (12 tests). Windows program built in the cloud and opened under Wine. Transparency seen on a Linux test desktop only; Wine cannot show it. **Waiting for the check on the owner's PC** |
| 2026-12-25 | 2 | Built and unit tested: 14 looks with words and an outline shape, smooth changes, movement switch, automatic quality. The states show a demo until phase 3. Standing still uses no processor time (measured on the cloud test machine). **Waiting for the look and speed on the owner's PC** |
| 2026-12-25 | all | The owner asked Claude to continue alone, including merging. Not included: protected files, `.env`, letting the window approve actions |
| 2026-12-25 | 3 | Built and tested: `system/interfaceFeed.ts` (reads only), `GET /api/live` in the Control Center, login, waiting for news, reconnect, offline with an explanation, settings. The window followed JARVIS's real state objects through the real Control Center on the cloud machine. **Waiting for JARVIS on the owner's PC**, which needs `JARVIS_CONTROL_CENTER=1` in `.env` |
| 2026-12-25 | 4 and 5 | Built and tested together: 16 screens from JARVIS's own modules (`system/interfaceViews.ts`, reads only), typed messages (`POST /api/message`, refused while an approval waits). Every screen opened against the real modules on the cloud machine. A test keeps the fields on both sides the same. Not available from JARVIS, and said so on screen: microphone level, open tabs, projects. **Waiting for the owner's PC** |
| 2026-12-25 | 6 | Built and tested: Stop (the same as saying "stop"; a waiting approval is then withdrawn as not approved, checked with the real gate), pause, resume and cancel goals, stop agents, end full control, shut down with a second click. Requests are shown in full. **Approving from the window is left out: the owner decides** |
| 2026-12-25 | 7 | Built and tested by real clicks on a Linux test desktop: one click opens the small panel, double click brings the window back, dragging with a remembered place, messages while minimized, hide, "put back in the corner". A place on a second screen is not kept after a restart, because the toolkit cannot tell whether that screen is still there. **Waiting for the owner's PC** |
| 2026-12-25 | 8 | Drawing one picture costs 19 to 35% less processor time, measured on the cloud machine, with the same look. Manual in `interface/README.md`. **Open: speed on the owner's PC, and opening the window together with JARVIS (needs `jarvis.ts`, protected)** |
| 2026-12-25 | 9 | The window opened on the owner's PC (their words: "i see the jarvis ui"). Its PC check result is still to come |
| 2026-12-25 | 8 | The window opens with JARVIS (`system/interfaceWindow.ts`), one window at a time (`src/single.rs`). Tried with the Windows program under Wine and on a Linux test desktop. **Waiting for the owner's PC** |
| 2026-12-26 | 9 | Owner's PC (AMD Mobility Radeon HD 5000, OpenGL 3.3): the window opens with JARVIS and connects; low 288, normal 103 and high 46 pictures a second; 9.8% of the processor and 76 MB in normal use. **Failed there:** the small orb had a white square behind it, because the graphics driver ignores see-through OpenGL windows |
| 2026-12-26 | 9 | The orb is now a layered window with a picture drawn by the processor, as planned in section 2 (`src/picture.rs`, `src/desktop_orb.rs`). Tested: nothing is drawn outside the round orb in any state; click, panel, drag, remembered place and double click with the Windows program under Wine. **Waiting for the owner's PC** |
