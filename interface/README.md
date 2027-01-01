# The JARVIS window

A native Windows program (Rust) that shows what JARVIS is doing: the energy
core, 17 screens, and a small orb on the desktop. JARVIS itself stays in
charge. The window only shows what JARVIS reports and passes on what you type
or click.

## Use it

1. Add this line to JARVIS's `.env` file, once: `JARVIS_CONTROL_CENTER=1`
2. Start JARVIS as usual: `pnpm run dev`
3. The window opens by itself when `jarvis-interface.exe` is in JARVIS's folder
   `interface\dist`. From anywhere else, double-click it; it may ask for the
   JARVIS folder.

`JARVIS_INTERFACE=off` in `.env` stops JARVIS from opening the window. Only one
window opens: starting the program again brings the open one to the front.

| You do | It does |
|---|---|
| Click the small orb | Opens or closes the small panel |
| Double-click the small orb | Brings the window back |
| Drag the small orb | Moves it; the place is remembered |
| Click beside the round orb | Goes to what lies behind it |
| Stop | The same as saying "stop" |
| Ctrl and + or - | Makes everything larger or smaller |
| Close the window | Closes the window and the orb. JARVIS keeps running |

Approvals are shown, not answered, in the window: answer by voice or in the
JARVIS CMD window.

If it says "Not connected", the text under the orb says what to do. Without
the window, JARVIS works as before.

## How it is connected

It talks to JARVIS's Control Center on this PC only (`127.0.0.1:7790`,
`system/controlCenter.ts`), and logs in with the token JARVIS keeps in
`data/security/control_center_token`. The token is never shown, logged or
saved by the window. Its own choices are in
`%APPDATA%\JarvisInterface\settings.json`.

| Part | File |
|---|---|
| Live state | `system/interfaceFeed.ts`, `src/link.rs`, `src/live.rs`; `link/` is shared with the self-aware layer |
| Screens | `system/interfaceViews.ts`, `src/views.rs`, `src/screens.rs`, `src/parts.rs` |
| Messages and buttons | `src/desk.rs` |
| Opening with JARVIS, one window only | `system/interfaceWindow.ts`, `link/src/single.rs` |
| Small orb and panel | `src/companion.rs`; on Windows the orb is a see-through picture made without the graphics card: `src/picture.rs`, `src/desktop_orb.rs` |
| Look of the film | `src/film.rs` (globe, panels, instruments), `fonts/` (two fonts, SIL Open Font License) |
| Energy core | `src/energy.rs` (states), `src/orb.rs` (the small orb), `src/smooth.rs` (quality) |
| PC check | `src/pc_check.rs` |

`tests/views.json` holds one real answer for each screen. The JARVIS test
`interfaceViewsTest` and the Rust tests both read it, so a field that changes
on one side fails a test.

## The camera

`camera/` is a third program, `jarvis-camera.exe`. The camera is on only while
it runs. JARVIS starts it for one look when the owner asks "what do you see?",
"am I near or far?" or "where is my bottle?"
(`jarvis-camera look`, `core/tools/cameraTool.ts`), from `interface\dist`.

For "what am I holding?" JARVIS may ask to send the one picture to an online
model (`jarvis-camera see`, `core/onlineEyes.ts`): Claude Opus 5.6, then GPT-6.2
Sol, then the model on this PC. Nothing is sent without your yes.

The Camera screen shows the live picture with a name on each thing
(`jarvis-camera live`, `src/camera.rs`). Click a name in the list to put the
ring on it. The camera goes off when you leave the screen, minimize or close
the window, and after ten minutes.

"Take my picture" takes one photo (`jarvis-camera photo`,
`core/tools/photoTool.ts`) and keeps it in your Pictures folder, under JARVIS,
always as a new file. It is the only time a picture is kept.

"Learn my face" (`jarvis-camera learn`, `core/tools/faceTool.ts`) asks you
first, then looks at your face for about ten seconds and keeps numbers, no
picture, in your own Windows folder, locked with your Windows account. "Do you
recognise me?" (`who`) says whether it is you, the Camera screen calls you
"you", and "forget my face" (`forget`) deletes the numbers. JARVIS never names
anybody else. A photo of you looks like you to it, so your face never approves
or unlocks anything.

`jarvis-camera check` turns the camera on for a few seconds, says what this PC
can do and what it sees, and turns it off. It keeps and sends no picture. The model that finds things is YOLOX-Nano
(Megvii, Apache License 2.0, `camera/model/LICENSE`). Faces are found by YuNet
(Shiqi Yu, MIT, `YUNET-LICENSE` there) and compared by SFace (Apache License
2.0, `SFACE-LICENSE`), both from the OpenCV Zoo.

## The self-aware layer

`mind/` is a second program, `jarvis-mind.exe`, without a window. JARVIS starts
it with the window when it is in `interface\dist`. JARVIS tells it how often
its own parts and tools worked and failed (`system/mindFeed.ts`); it answers
with what works, what worked before, what fails, what is blocked and what was
never tried. It uses no AI model and ends a minute after JARVIS. In `data\mind` it keeps a lock file and its counts
(`counts.json`: tool names, numbers and times). Deleting that file while JARVIS
is off makes it count from the beginning.

Its eyes see three things: the name of the program in front, whether you are
there, and whether something fills the screen. They read no window title, text,
picture or key, and do not tell the name of a password manager. JARVIS's own
warnings then wait until you are there and no film or game is on.

It may also propose that JARVIS says something without being asked, for example
that a goal is due. JARVIS decides, with its own limits: at most 3 a day, never
from 22:00 to 08:00. At first it only shows such messages under Notifications,
where the switch is too.

It also finds what fails again and again, and later whether a repair helped.
JARVIS shows it under System health ("What JARVIS should improve"). Nothing in JARVIS
is changed by it.

`JARVIS_EYES=off` in `.env` closes the eyes; `JARVIS_MIND=off` keeps the whole
program off. JARVIS works the same without it.

| Part | File |
|---|---|
| What goes between them | `mind/src/facts.rs` |
| The rules | `mind/src/judge.rs` |
| Following JARVIS | `mind/src/talk.rs` |
| The counts on disk | `mind/src/keep.rs` |
| When to speak first | `mind/src/attention.rs` |
| What is worth a repair | `mind/src/improve.rs` |
| The eyes | `mind/src/eyes.rs` (what is told), `mind/src/looking.rs` (asking Windows) |

## Build and test

The GitHub job `interface` builds the program on Windows and keeps it as
`jarvis-interface-windows`. To build it yourself you need Rust and, on
Windows, the Visual Studio C++ build tools:

```
cd interface
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo build --release
```

The Rust brain is built in its own way, because it saves its work when a part of
it breaks: `cargo build --profile brain -p jarvis-brain`, then it is
`interface/dist/brain/jarvis-brain.exe`. It works only when
`JARVIS_BRAIN_ENGINE=rust` is set (`docs/implementation/JARVIS_RUST_BRAIN.md`); until
the owner decides, the old brain is the normal one. `jarvis-brain check` shows what it
finds on this PC, `jarvis-brain try` starts and stops it.

`JARVIS_TTS_WINDOWS=on` lets the Rust brain speak itself, with Windows' own voices, and
without `voice/tts.py`. They work without internet and sound worse than the usual
voice, so it is off. `JARVIS_STOP_WORD=on` lets it hear "Jarvis, stop" while it speaks,
with Windows' own recogniser. **It does not work well enough: JARVIS stops himself
with it** (2026-12-31). Leave it off. The old brain
does not know these two settings.

`JARVIS_PHONE=on` opens a second door for the owner's phone, also on this PC only (port 7791; `JARVIS_PHONE_PORT`
changes it). `tailscale serve 7791` hands it on to the owner's own devices, never `tailscale funnel`. Typing or saying
"pair my phone" shows a code for two minutes, and "forget my phone" locks every phone out. The phone sees the state, the
conversation and the goals, and can stop JARVIS. Its page is Rust, too (`phone/README.md`).

`JARVIS_PHONE_POWER=full` gives the phone the power of this PC: it can ask for anything, and the questions about it are
asked on the phone. From level 3 on a yes needs the phone's fingerprint or face, which is set up when the phone is paired;
level 4 needs the letters shown, too. Without this word the phone looks and stops and nothing else. Not yet tried on a
real phone (`../docs/implementation/JARVIS_PHONE_PLAN.md`).

The phone's Home shows processor, memory, disks, the model, the voice and what JARVIS works on, as he measured them. Any
paired phone can forget a phone and switch the power of all phones off; "phone power off" does it at the PC. It stays off
over a new start (`data/security/phone-power-off.txt`). Only "phone power on", typed in JARVIS's own window, gives it back.

The other programs are then `jarvis-interface.exe`, `jarvis-mind.exe` and `jarvis-camera.exe` in `interface/dist/release`.

`cargo run --release --example orb_sheet -- main` shows all looks side by side.
`cargo run --release --example orb_picture -- <folder>` writes the small orb's
pictures as Windows gets them.
