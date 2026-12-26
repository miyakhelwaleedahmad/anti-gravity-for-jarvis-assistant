# JARVIS: what comes after the self-aware layer

The owner's decision (2026-12-26): when the self-aware layer is finished
(phase 9 of `JARVIS_SELF_AWARE_PLAN.md`), this list is next, and it is not left
until all of it is built. The owner asked to be reminded of it.

**For whoever works on JARVIS:** when a piece of work is finished, or the owner
asks what is next, name the first open line here. Each feature gets its own
plan, which the owner approves before it is built. This file is deleted only
when every line is done or the owner drops it.

## First: the gaps found on the way

| # | What | State |
|---|---|---|
| A | A daily limit on what AI costs | open |
| B | A backup that holds everything | open |
| C | An approval that ends after some time | open |

## Then: the features, in this order

| # | What | What it is like | State |
|---|---|---|---|
| 1 | Fast, natural talk | An answer almost at once; the owner can interrupt in the middle of a sentence; no need to say the name each time | open |
| 2 | The owner's day: calendar, mail, reminders | "Good morning, sir. You have a class at 10, and two mails need an answer." | open |
| 3 | JARVIS on the phone | Ask or approve something away from the PC | open |
| 4 | Eyes on the screen, only when asked | "What is this error?" | open |
| 5 | Camera eyes, like the view in the suit (steps below) | A live picture with a box and a name around each thing; JARVIS knows where the owner stands; "there it is, sir" | open |
| 6 | Long missions | "Research this and make me a report by tonight": work, check, report | open |
| 7 | Home control | Lights, fan and TV by voice, with smart plugs | open |
| 8 | Knowing who speaks | The owner's voice is obeyed; care with other people | open |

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
| 5.5 | Recognising the owner's face; the face data stays on the PC | open |
| 5.6 | The phone as a moving camera: the owner walks and points, the boxes are in the picture | open, after feature 3 |

**The look the owner wants** (from a video of film scenes, 2026-12-26), for the
camera view and for the JARVIS window. Drawn as an example, not a real camera
picture: [camera-view-idea.jpg](camera-view-idea.jpg). It is our own drawing in
that style: no pictures, names or logos from the films.

1. The picture fills the screen; thin, glowing, ice-blue lines lie on top.
2. A small seeker jumps from thing to thing; each found thing gets corner marks and a name.
3. The thing asked for: a big ring closes on it and locks, the other marks grow dim, a bent line
   grows out of the ring, a card opens, its text is typed, and a wire model turns in it.
4. At the edges: a ruler for left and right, one for near and far, the core at the bottom left,
   five small round instruments at the bottom, the list of what is seen at the top right.
5. Red is for warnings only. Every line and number shows something real; nothing is there only to look busy.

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
