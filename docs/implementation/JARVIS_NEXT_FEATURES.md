# JARVIS: what comes after the self-aware layer

The owner's decision (2026-12-26): when the self-aware layer is finished,
this list is next, and it is not left until all of it is built. The owner
asked to be reminded of it. The layer passed its PC test on 2026-12-27
(`docs/SELF_AWARE_LAYER.md`, with what is still open).

**For whoever works on JARVIS:** when a piece of work is finished, or the owner
asks what is next, name the first open line here. Each feature gets its own
plan, which the owner approves before it is built. This file is deleted only
when every line is done or the owner drops it.

## Before everything else: the look of the JARVIS window

The owner's decision (2026-12-26): the film look described below under "camera
eyes" ([look/screen.jpg](look/screen.jpg)) is built into the window right after
the self-aware layer. It needs no camera. First measure on the owner's PC what
its graphics card can draw smoothly. State: the first part is built (PR 130)
and not yet judged by the owner; the opening light, panels that draw themselves
and the shapes of the menu and buttons are open.

The owner's decision (2026-12-27): the whole interface is in Rust. What is left
in another language moves after the film look, in this order:

| What | Now | Then |
|---|---|---|
| The control page in the browser (`system/controlCenter/`) | HTML, JavaScript | Removed. First ask the owner about its button that turns full control on: the window has none |
| Preparing what the screens show (`system/interfaceViews.ts`, `system/interfaceFeed.ts`) | TypeScript | Rust, as far as possible |
| Reading JARVIS's live state (`system/controlCenter.ts`) | TypeScript | Stays, as small as possible: only TypeScript can read the memory of JARVIS's core |

Approvals, permissions and safety files are not changed for this. If one is in
the way, the owner sees the exact lines first.

## Directly after the look: camera eyes, steps 5.1 to 5.5

The owner's decision (2026-12-27): the camera comes before the gaps and before
features 1 to 4. The steps are below under "Camera eyes, step by step". Step
5.6 (the phone as a moving camera) still waits for feature 3. State: a program
that tests the camera is built (PR 129), not yet run on the owner's PC.

## Directly after the camera: the whole brain in Rust

The owner's decision (2026-12-28): when the camera work is finished, JARVIS's
brain moves from TypeScript and Python to Rust, in phases. The mission, its
rules and its gates are in [JARVIS_RUST_BRAIN.md](JARVIS_RUST_BRAIN.md). The
gaps and features below wait for it, so that nothing is built twice. **The
phone (feature 3) comes directly after it** (owner, 2026-12-28: first the
brain, then the phone).

## Then: the gaps found on the way

| # | What | State |
|---|---|---|
| A | A daily limit on what AI costs | open |
| B | A backup that holds everything | open |
| C | An approval that ends after some time | open |

## After that: the features, in this order

| # | What | What it is like | State |
|---|---|---|---|
| 1 | Fast, natural talk | An answer almost at once; the owner can interrupt in the middle of a sentence; no need to say the name each time | open |
| 2 | The owner's day: calendar, mail, reminders | "Good morning, sir. You have a class at 10, and two mails need an answer." | open |
| 3 | JARVIS on the phone | Ask or approve something away from the PC | [design](JARVIS_PHONE_PLAN.md) for Android and iPhone through Tailscale, approved 2026-12-31; step M1 (pair, look, stop) is built; writing and the yes on the phone are built on a branch (2027-01-01); nothing is tried on the owner's phone yet |
| 4 | Eyes on the screen, only when asked | "What is this error?" | open |
| 5 | Camera eyes, like the view in the suit (steps below; 5.1 to 5.5 come first, see above) | A live picture with a box and a name around each thing; JARVIS knows where the owner stands; "there it is, sir" | open |
| 6 | Long missions | "Research this and make me a report by tonight": work, check, report | open |
| 7 | Home control | Lights, fan and TV by voice, with smart plugs | open |
| 8 | Knowing who speaks | The owner's voice is obeyed; care with other people | open |
| 9 | Plugins, as in Claude (owner, 2026-12-28): Gmail, Notion and more, added by the owner | A Plugins screen in the JARVIS window: click Connect beside Notion, or say "add Notion"; sign in once, then say "put this in my Notion" | open; proposed directly after the phone, before feature 2, which then uses it |
| 10 | Selling on Amazon (owner, 2026-12-31): JARVIS prepares the products and their texts, the owner checks and uploads. **When the work before it is finished, remind the owner: this is what they want next** | "Which products are ready to upload?" | open, after the Rust brain, the phone, its camera and the plugins ([plan](JARVIS_AMAZON_PLAN.md)) |

### Plugins (feature 9)

The open standard behind Claude's connectors is MCP. JARVIS already speaks it
with the Obscura browser, on this PC only (`control/obscura/`). Looked up
2026-12-28, in search results only: there is an official Rust package for it
(`rmcp`, with sign-in), Notion runs its own server, and Google runs one for
Gmail, Calendar, Drive and others, which needs a free or paid Google Cloud
project to be set up first. So it belongs in the Rust brain, after it is done.

- **They are added in the JARVIS window and by voice** (owner, 2026-12-28). In the window: a Plugins screen with a list to choose from, a Connect button, a switch for on and off, Remove, and what each one may do (read, send, change, delete). By voice: "add Notion", "turn Gmail off", "remove Notion", "which plugins do I have". Adding and removing ask for a yes, and only the owner's own words count: no model, no agent and no web page can add one. Both ways use the same list.
- Signing in happens in the browser. JARVIS never sees a password, and the key it gets is locked with the Windows account.
- Every tool of a plugin goes through the same registry, risk levels and approvals. Reading may be allowed once; sending, changing and deleting ask each time.
- What a mail or a page says is data, never an order.

### Camera eyes, step by step

The owner's wish (2026-12-26): JARVIS sees through the camera as in the film,
where the suit shows the world outside with boxes around things and says
"this is the thing you need".

| Step | What | State |
|---|---|---|
| 5.1 | One picture when asked: "what am I holding?" | open |
| 5.2 | Where the owner is: left, middle or right, near or far, one person or more | open |
| 5.3 | The live view in the window: the camera's picture with a box and a name around each thing | open |
| 5.4 | "Where is my bottle?": the thing asked for gets its own bright box, and JARVIS says where it is | open |
| 5.5 | Recognising the owner's face; the face data stays on the PC | built, not tried on the owner's PC yet ([plan](JARVIS_CAMERA_PLAN.md)) |
| 5.6 | The phone as a moving camera: the owner points it at something, and the same live view, ring and card show on the phone **and** on the PC's screen at once (owner, 2026-12-26) | open, after feature 3 |

**The look the owner wants** (from a video of film scenes, 2026-12-26: "it
should be same as the movie"), for the camera view and for the JARVIS window:
[look/camera.jpg](look/camera.jpg), [look/screen.jpg](look/screen.jpg). These
are drawings; the room and the values are invented. `look/example.html` holds
the exact shapes, colours and times of the moving example (it needs a picture
of the room, made by `look/example-room.html`, three.js and two fonts). It is
our own drawing in that style: no pictures, names or logos from the films.

1. Thin, glowing, ice-blue and white lines lie over the picture or the dark window.
2. An iris of light jumps from thing to thing; the outline of a found thing lights up, and it gets a small tag.
3. The thing asked for: a big ring of frosted glass closes on it, its iris opens and it locks; the others grow dim;
   a bent line grows out, a card opens, its text is typed, and a wire model turns in it.
4. At the edges: a curved ruler for left and right, green and red numbers for the distance, the sound level,
   round instruments half under the lower edge, the list of what is seen. The core is in the middle of the
   window and moves to the corner when the camera opens. Bars stay level when the picture tilts.
5. Red is for warnings and scales. Every line and number shows something real; nothing is there only to look busy.

A detection model gives boxes, not outlines: the glowing outline needs a second step, first only for the thing
asked for. Distance from one camera is an estimate and is shown as one.

**Phone and PC together (step 5.6).** The phone opens a JARVIS page over the
home network; no app shop. The phone sends its picture to the PC, and JARVIS
sends back what it found; both draw the same view. A phone's browser opens the
camera only for a page with a safe address (https), so that comes first, and
only a phone the owner has paired may connect. Measure whether the phone can
find the things itself: it may be faster than the PC, and then the boxes follow
better.

The camera is off until the owner asks, and the window shows plainly while it
is on. Before step 5.3, measure how many pictures a second the owner's PC can
work through. Ask before a picture goes to an online service. Check the licence
of a detection model before it is used.

## Limits to keep in mind

- The PC is not fast: a strong voice or vision model needs an online service,
  which can cost money, or a newer PC. The owner decides about costs.
- Mail, phone and home control change things outside JARVIS: it keeps asking
  before anything important.
- A line is done after a test on the owner's PC, not when the code is written.
