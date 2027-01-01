# JARVIS on the phone: the command centre

**State, 2027-01-01: audit and plan. Nothing of it is built, and nothing is built before the owner has approved the stages.**
The owner's wish of 2027-01-01: control and watch all of JARVIS from the phone, from anywhere, with the same brain, tools, memory, agents and safety rules as at
the PC. It goes on from `JARVIS_PHONE_PLAN.md`, whose design stays as it is.

Read for the audit: branch `claude/phone-power` (`defb29f`, the newest phone code) and `main` (`a6bf2c2`). What is said here was read in the code. Where something was
tried, it says where.

## 1. The answer in short

1. **The Rust brain already knows most of what these screens need.** It has 14 ready-made views (overview, tasks, agents, tools, browser, pc, memory, goals, health,
   approvals, notifications, activity, voice, conversation) and one for the models. Today only the window on the PC asks for them. The phone asks for three things: state, conversation, goals.
   So much of stages 1 and 2 is: open these views to the phone, safely, and draw them.
2. **With full power on, the owner can already ask for most things by writing.** "Close Notepad" or "how is my PC?" goes the same way as at the PC: 91 tools, one gate.
3. **Nothing of the phone has been used on a real phone yet,** except pairing keys and the fingerprint on a test page (M0). That test comes before new screens.
4. **Files, photos, voice messages and live talk are not built.** They exist only in the design pictures. The four looks are built.
5. **The business part has nothing behind it.** There is no stock, order, price or customer data in JARVIS, and no link to Amazon or eBay. It starts with data, not with screens.
6. **The phone works only with the Rust brain.** The PC still starts the old brain by default.

## 2. What exists

Words used: **TESTED** = tried on the real device. **BUILT** = written, with automatic tests and a browser on the test machine, not on a real phone. **PART** = some of it.
**PICTURE** = only in a design picture. **NO** = not there. **LIMIT** = the phone or Windows does not allow it.
In the words of the owner's list: fully implemented and tested = TESTED; implemented but not fully tested = BUILT; partially = PART; prototype only = PICTURE; not implemented = NO; blocked = LIMIT.

### The phone today

| Part | State | Where |
|---|---|---|
| Door for the phone: only 127.0.0.1, only through Tailscale, shut when Funnel is on | BUILT | `interface/door/src/phone.rs` |
| Pairing with a code from the PC, a key that cannot be copied, every order signed and used once | BUILT; the key itself TESTED on the owner's Android | `phone.rs`, `interface/guard/src/remote.rs` |
| State, conversation, goals (20, read only), Stop | BUILT | `interface/phone/src/lib.rs` |
| Writing to JARVIS, answer on the phone | BUILT, off (`JARVIS_PHONE_POWER=full`) | `phone.rs`, `interface/door/src/talk.rs` |
| The yes on the phone: sealed question, 120 seconds, once, fingerprint or face from risk 3, letters at level 4 | BUILT, off | `interface/guard/src/gate.rs`, `interface/door/src/finger.rs` |
| Four looks: Core, Film, Chat, Daylight | BUILT | `interface/phone/page/` |
| Files, photos, voice messages, live talk | PICTURE | none |
| Messages when the page is closed | NO (only "possible" on the test page) | none |

Sessions end after 30 minutes without a word, at most three pages for each phone, at most five phones. A request may have 16 KB, so no file or picture fits today.

### The brain behind it

| Part | State |
|---|---|
| Tools | 91, each with a risk from 0 to 4 and the one gate (`interface/tools/tools.json`) |
| Specialists | research, browser, PC, coding, data, QA and memory agent; limits and delegation rules in `interface/agents` |
| Goals | kinds: once, permanent, recurring; milestones, deadline, schedule ("daily at 9", "in 30 minutes"), pause, resume, cancel, confirm, priority, feedback; kept in a file |
| Plans of a request (the task graph) | steps, state, tries, errors, whether checked. **Only the last 6, and only until JARVIS ends** |
| Memory | facts with source, time, importance, and what was true before; search; forget; one store |
| Obsidian | the Rust code reads and writes notes, only in JARVIS's own folder of the vault, tested with made-up vaults. **Not confirmed on the owner's vault with the Rust brain, so it is not called "connected" here.** `memory_brain` with action `status` answers it on the PC |
| Alerts | the last 200, until JARVIS ends |
| Log of questions and answers | `data/logs/security_audit.log`, with phone, session and user. Kept |

## 3. Every wish, and what is behind it

"By writing": whether the owner can already ask for it in words, once full power is on (BUILT, not yet on a real phone).

| # | Wish | Behind it in the brain | By writing | As a screen | What is missing |
|---|---|---|---|---|---|
| 1 | Home dashboard | `overview`, `health`: state, load, memory, model, goals, agents, alerts | yes | NO | the screen; free disk space is only in a tool (`system_overview`), not in the view |
| 2 | Notifications | `notifications`: alerts, what JARVIS said of his own accord | no | NO | Web Push, a lasting history, read/unread, quiet hours, priorities |
| 3 | Approval centre | the gate, `approvals` (last 40 answers) | the yes works | PART: one question at a time, all details | history on the phone; **a goal in the background still asks at the PC** |
| 4 | PC control | open, close, focus apps; windows; keyboard, mouse; processes; services; browser | yes | NO | **Lock, sleep, shut down and restart have no tool of their own.** Waking: see 4 |
| 5 | Tasks | `tasks` (6 plans), goals with their tasks | create, cancel | NO | a lasting history; pausing and "once more" exist for goals, not for a single request; no percent for a single request, so none will be shown |
| 6 | Agents | `agents`: at work, roster, events, limits | assign, stop | NO | results in one place; resource use of one agent is counted in goals only |
| 7 | Memory | `memory`, `search_memory`, `forget_memory`, `remember` | yes | NO | paging beyond 200 facts; correcting means a new fact that replaces the old one; finding doubles |
| 8 | Camera and pictures | `look_through_camera` uses the **PC's** camera; the online picture model names a held thing | no | PICTURE | the way for a picture from the phone to the PC, a general "what is this?" |
| 9 | Screen sharing (**LIMIT** on Android) | `screenshot` keeps a picture of the PC's screen on the PC | no | NO | see 4; sending the PC's screen was left open by the owner on 2026-12-31 |
| 10 | Business | nothing | no | NO | all of it, first the data |
| 11 | Goals | `goals`, `goal_create`, `goal_control` | yes | PART: list only | create, pause, resume, finish by button; milestones and deadlines on the screen |
| 12 | Automations | recurring goals with a schedule | yes | NO | the screen; switching one off is "pause". Other automations do not exist |
| 13 | Browser | `browser`, Chrome and Obscura tools, downloads | yes | NO | the screen; Chrome tells the progress of a download, the view does not yet. Obscura stays as it is |
| 14 | Files | `files`: list, search, rename, move, trash, in the approved folders only | lists, moves | NO | sending the bytes both ways, progress, cancel |
| 15 | Document scanner | reading .txt, .md, .json, .csv, .log | no | NO | pictures and PDF are **not** read by JARVIS today; a model that reads them costs or must be chosen |
| 16 | PC health | `health`: load, memory, services, problems, history | yes | NO | temperatures: no source, so "not known" is shown |
| 17 | Activity | `activity` (120 entries), audit log | partly | NO | **which phone asked is kept only for questions of the gate, not for each action** |
| 18 | Emergency, devices | Stop; "forget my phones" at the PC forgets **all** | Stop | PART | list of phones and sessions, forgetting one, switching phone power off at once, locking the page |
| 19 | Calendar, reminders | a goal "in 30 minutes" or "daily at 9" | partly | NO | a plain reminder; any calendar. Needs 2 first |
| 20 | Location (**LIMIT** in the background) | nothing | no | NO | all of it; see 4 |
| 21 | Clipboard | `clipboard` read and write, keys hidden | yes | NO | two buttons and a list |
| 22 | Without connection | the page says the PC cannot be reached | no | PART | time of the last contact, the page itself when the PC is off, kept conversation, waiting requests |

## 4. What a phone or Windows does not allow

A page that lives on the home screen was the owner's choice: one for Android and iPhone, no app shop. From Mozilla's compatibility data (read 2027-01-01). Place in the background has no entry there: no browser function for it was found.

| Wish | Android, Chrome | iPhone, Safari |
|---|---|---|
| Messages when closed | yes | from 16.4, only from the home screen |
| Camera and microphone while the page is open | yes | yes |
| **Sharing the phone's screen** | **no** | from iOS 27 |
| Sending a screenshot as a picture | yes | yes |
| Location while the page is open | yes | yes |
| **Location in the background, arriving and leaving** | **no** | **no** |
| Sending waiting requests when the page is closed | yes | no |
| Reading the clipboard | only while the page is open, after the owner allowed it | the same |

- **Waking the PC:** a PC that sleeps or is off has no Tailscale. It can only be woken by another device that is always on at home, when its network card allows it. Not promised.
- **After a restart** somebody must log in to Windows and start JARVIS, as he does not start with Windows today. So "restart" from far away can end the connection. The phone must say so before the yes.
- **Shut down** is the last thing the phone can do on that day.
- Live talk needs the page open. What happens with the phone locked is to be tried on both phones; not promised.

A real Android app could share the screen and know the place in the background. It would be a second program to keep up, and a change of the owner's decision. Not proposed now.

## 5. Is the brain ready

| Stage | Ready | To be added |
|---|---|---|
| 1 | mostly | push, a lasting list of notices, single phones and sessions, phone power off while running, background questions to the phone |
| 2 | mostly | a lasting list of tasks, lock/sleep/shut down/restart as tools, who asked with each action |
| 3 | half | bytes both ways, pictures to a model, reading PDF |
| 4 | goals yes, the rest no | reminders, calendar, place, kept page |
| 5 | no | a place for the data first |

## 6. What changes between phone and PC

One brain. The phone stays a screen. No second router, memory, agent manager, task engine or gate.

| Address (all signed, as today) | Does | Uses |
|---|---|---|
| `/api/view` with a name | one of the ready-made screens, for a list of allowed names, without keys, cut to size | `House::view`, which the window uses |
| `/api/do` with a button | pause, resume, cancel a goal; stop agents | `button()` of `server.rs`, through the registry and the gate |
| `/api/phones` | this phone's page sees the phones and sessions, and can forget one | `Phones` |
| `/api/notices` | list, read, settings, the address for push | new, small |
| `/api/file`, `/api/picture` | pieces of a file, with a limit and a check sum | `interface/guard/src/files.rs` decides about the folder |
| everything else | goes as words to JARVIS, as today | `/api/ask` |

Rule: **a button is never a way around the gate.** It either reads, stops, or becomes a tool call with the same risk, question and yes as at the PC.

**Safety files that would need new lines** (each shown to the owner before): `guard/src/remote.rs` (what a phone may look at; power off while running), `guard/src/question.rs` and
`gate.rs` (background goals ask the phone that began them), `guard/src/risk.rs` (the four new PC actions), `guard/src/audit.rs` (who asked). The old brain and its protected files: none.

## 7. Safety and private things

| Danger | Answer |
|---|---|
| A lost phone that is open | everything private (memory, files, activity, business) asks for the finger again after 5 minutes; forget that phone at the PC or from another paired phone |
| More is readable from far away | each view is allowed by name; keys are taken out; arguments of tools stay out, as today |
| A picture or document tells JARVIS what to do | its text counts as foreign words: read, never obeyed, never run |
| A file is dangerous | size and kind limited, its own folder, never opened by itself |
| Push goes through Google or Apple | encrypted, and it says only "JARVIS needs you" or "A task is done" |
| Camera, microphone, place | off; on only by a tap; a sign as long as it is on; ends when the page is left |
| An old request runs after a break | it waits on the phone, shows its age, and needs a new tap. Questions of the gate are never kept |
| The phone's PIN may stand in for the finger | known limit of the phones, stays |

Not changed: full power off by default, pairing at the PC only, full control mode at the PC only, never Funnel, no finger or face data on the PC.

## 8. Finding one's way

Ten areas do not fit at the bottom of a phone. Five places, and the rest one tap further:

```text
 ┌──────────────────────────────┐
 │ JARVIS      ● PC connected   │
 │ ▲ 1 question waits  (2)      │  always on top while one waits
 │                              │
 │        the area              │
 │                              │
 │ ■ STOP                       │  always there, on every screen
 │ Home  Talk  (orb)  Tasks More│
 └──────────────────────────────┘
 More: Agents · PC · Approvals · Memory · Notices · Goals · Business · Settings
```

- The orb opens live talk. Until that is built, a tap opens the conversation, and nothing says "live".
- Files, photos, voice: beside the text box, each only when it works.
- What JARVIS does not know is shown as "not known". An area without data is not shown.
- The four looks stay, for every area.

## 9. What is needed from outside

| For | Needed | New package |
|---|---|---|
| Push | keys made on the PC; encryption with `ring`, which is there; a "service worker" | none expected. **A service worker must begin with a JavaScript file**: a few lines that load the Rust part. To be entered in `NOT_RUST.md`; the owner decides |
| Pictures, documents | an online model that sees (the owner's key, costs), or only names of things on the PC (free) | none |
| PDF | a reader | probably one; to be proposed then |
| Voice messages, live talk | hearing: the Rust hearing that is tried now, or Google as today | none |
| Lock, sleep, shut down, restart | calls of Windows, with `windows`, which is there | none |
| Calendar | which one the owner uses, and a login there | to be seen |
| Business | where the numbers are today (Excel, paper, a shop system) | to be seen |

## 10. The stages

Each line is a branch of its own, off by default, and merged only with the owner's yes.

**Stage 0: what is there, on the real phone.** The phone test that was sent on 2027-01-01. Nothing new is put on top of something that was never tried.

| Stage | Parts, in this order | Done when, on the owner's phone |
|---|---|---|
| **1 Core** | a) `/api/view` and Home b) phones and sessions, forget one, power off, stop all c) approvals with history, and the questions of background goals d) notices in the page e) push | the numbers are those of the window at the PC; a forgotten phone is out at once; an old, used or changed yes is refused; a message comes with the page closed |
| **2 Managing** | a) tasks, with a lasting list b) agents c) activity, with who asked d) PC: apps, windows, processes, then lock, sleep, shut down, restart e) browser | each button does what it says or says why not; a stopped task is stopped at the PC; risk 3 asks for the finger |
| **3 Seeing** | a) memory b) files both ways c) photo and question d) scanner e) screenshots of the phone, then the PC's screen if the owner wants it | a file arrives unchanged (check sum); a folder that is not approved stays shut; words in a picture start nothing |
| **4 Every day** | a) goals and recurring ones by button b) reminders c) clipboard d) without connection e) calendar f) place while the page is open | nothing runs after a break without a new tap; place is off until tapped |
| **5 Business** | first the data, then stock, production, costs, orders, reports; Amazon by `JARVIS_AMAZON_PLAN.md`; eBay after that | every number names its source and time |

Voice messages and live talk keep the place the owner gave them: after stage 0, as soon as the hearing is good enough.

## 11. Tests for every stage

- Rules in Rust tests; the door with a made-up Tailscale; the page in a real Chromium; then the owner's phone. The report names these four apart.
- Always again: not paired, forgotten, old, repeated, changed arguments, another phone, another session, power off, no finger, finger refused, PC gone, JARVIS started anew, two phones at once, Funnel.
- Every number on a screen is compared with the same number in the window at the PC.
- After each stage: changed files, what works, what was used, test results, pictures of the real page, limits, what is open.

## 12. What the owner decides

1. **Start with stage 1** after the phone test? Proposed: yes, parts a and b first.
2. **Push** through Google's and Apple's services, with a few lines of JavaScript as the beginning? Proposed: yes. Without it, notices are seen only while the page is open.
3. **Finger again after 5 minutes** for memory, files, activity and business? Proposed: yes.
4. **The PC's screen on the phone?** Proposed: later, single pictures only, each with the finger.
5. **Sharing the phone's screen** is not possible on Android in a page. Proposed: screenshots.
6. **Business:** where are the numbers today? Needed only for stage 5.

## Sources

- Mozilla browser-compat-data, `main`, read on 2027-01-01: `MediaDevices`, `PushManager`, `Notification`, `Geolocation`, `Clipboard`, `SyncManager`: https://github.com/mdn/browser-compat-data
- The code of this repository, at the two commits named above.
