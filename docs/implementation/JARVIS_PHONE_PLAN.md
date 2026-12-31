# JARVIS on the phone: the design

**State: approved by the owner on 2026-12-31. M0 worked with the owner's Android phone at home. M1 is built and off; the owner has not tried it on the phone.**
It is feature 3 of `JARVIS_NEXT_FEATURES.md`.

**Decided by the owner (2026-12-31):** Tailscale is the way in. Android **and** iPhone. One shared interface wherever practical. Private, never
through Funnel. One JARVIS: no second backend and none per phone. The architecture stays as it is unless a change is approved.

## The design in short

One web page, served by the JARVIS that runs on the PC, opened through Tailscale, and put on the home screen of either phone. No app shop, no
Android project and no iPhone project. The phones are only screens: the thinking, the memory, the tools and the safety rules stay on the PC.

```text
 Android phone ─┐                                     the PC
 (Chrome)       │   Tailscale: private,     ┌──────────────────────────────────────┐
                ├── encrypted, only the ──► │ Tailscale Serve (https, real cert)   │
 iPhone ────────┘   owner's own devices     │        │ 127.0.0.1 only              │
 (Safari)                                   │        ▼                             │
                                            │ phone door (new, off by default)     │
                                            │        │ the same calls as below     │
                                            │        ▼                             │
 JARVIS window ─── 127.0.0.1:7790 ────────► │ window door ─► THE ONE JARVIS        │
 (as today)                                 │ (as today)     brain, memory, tools, │
                                            │                guard, approvals      │
                                            └──────────────────────────────────────┘
 Funnel (the open internet): never used, and refused
```

When the PC is off or asleep, there is no JARVIS on the phone; the page says so. The phone door is part of the **Rust brain** only. The old brain
gets nothing new, so the phone works only while JARVIS runs with the Rust brain.

## What is the same on both phones, and what is not

| | Android | iPhone |
|---|---|---|
| The page, its look, its code | the same | the same |
| Needs | Android 8 or later (Tailscale), Chrome | iOS 16.0 or later (Tailscale), 16.4 for messages; Safari |
| Put on the home screen | Chrome's menu | Safari's share menu. **First put it on the home screen, then pair**: the page there keeps its own storage, apart from Safari |
| Speaking to it | the keyboard's microphone | the keyboard's microphone |
| JARVIS's voice on the phone | the phone's own voice | the same, after one tap |
| Messages when JARVIS needs the owner | yes | only from the home screen, and only after a tap on "allow" |
| Fingerprint or face, before a yes (step M4) | passkey | passkey. There are reports of trouble from the home screen: tried first |

The differences are about four small places in one page. Not one of them is on the PC's side.

## The page

```text
 ┌─────────────────────────┐
 │ JARVIS        ● ready   │  what he does now; "the PC cannot be reached"
 ├─────────────────────────┤
 │ you: weather in London? │  the one conversation, the same as on the PC
 │ JARVIS: 8 degrees, …    │
 │                         │
 │ ┌─ needs your yes ────┐ │  only when there is one (step M4)
 │ │ Close Notepad       │ │
 │ │ [ No ]  [ Yes ☝ ]   │ │
 │ └─────────────────────┘ │
 ├─────────────────────────┤
 │ [ write or dictate   ➤] │
 │ [■ STOP]  goals  more   │  Stop is always there
 └─────────────────────────┘
```

Small, and kept in the program itself, with nothing loaded from other servers. It uses what the window uses today:
the live state (`/api/live`), the conversation, the goals, "send a message" and "stop".

**The owner's rule (2026-12-31): whatever stays in JARVIS is pure Rust.** A tool that is only for a test may be in another language when it is deleted
afterwards; the test server of M0 is in Python for that reason.

**So the logic of the page is Rust, too (owner, 2026-12-31), and not JavaScript as first proposed.** It is WebAssembly that works with the
page's real text boxes and buttons, so the keyboard and dictation work as usual. Approved for it: `wasm-bindgen`, `web-sys`, `js-sys`; they stand in
`interface/Cargo.lock` already, because the window brings them. Tried with a tiny page in Chromium set up like a Pixel: it runs; 24 KB, 10 KB
compressed. **What is not Rust:** a small HTML and CSS file, and a loader in JavaScript, 376 lines there, which the tool `wasm-bindgen` writes by
itself and which holds nothing of ours. The page's rules must allow WebAssembly (`'wasm-unsafe-eval'`). To be settled in M1: the page must be
built before the brain that carries it, also on GitHub.

**The owner's rules for it (2026-12-31):** all logic is Rust, compiled to WebAssembly. HTML and CSS are only the frame. JavaScript is only written by
the tool, loads the WebAssembly and hands on what a browser offers (keys, messages, the voice); no logic, no server. What is not Rust stands in
`NOT_RUST.md` with its size.

## Three locks

1. **Tailscale.** Only devices in the owner's own network can reach the address at all.
2. **Pairing.** The PC shows a code for two minutes. The phone types it once and makes a key that cannot be copied out of its browser. The PC keeps
   only the public half and the device's name. "Forget my phone" at the PC ends it at once, for one phone or for all.
3. **The rules of `interface/guard/src/remote.rs`.** They are written and tested already, and used nowhere yet: each order signed by the
   paired key, not older than a minute, used once, and limited to the tools and the risk that the device may have.

**Never through Funnel:** no command of ours switches it on. Tailscale adds the owner's name to each request of the private network and does not add it
to one that came through Funnel; the phone door refuses a request without it. JARVIS also looks at Tailscale's settings at its start, and keeps
the phone door shut when Funnel is on for it. The name alone opens nothing, because a program on the PC could write it, too.

## What the phone may do

"Level" is JARVIS's own risk level.

| | On the phone |
|---|---|
| See the state, the conversation, the goals | yes |
| **Stop** | always, at once |
| Ask questions; things of level 0 and 1 | yes |
| Level 2 (create a file, close a program) | no; the question stands at the PC (decision 1 below) |
| Level 3 and more (delete, send, pay) | no; the question stands at the PC |
| End JARVIS, full control, permissions, settings, pairing a phone | never |
| Pictures of the screen, the PC's camera | no; to be decided later, on its own |

**Found while reading the code, and important:** the message box of the window tells JARVIS "typed at the PC". With the owner's setting
`JARVIS_LEVEL2_POLICY=trust`, such words create files and close programs without a question. If the phone used the same way in, it would get that
right silently. So words from the phone need a mark of their own ("phone"), for which the trust rule never holds.

## What would be changed, once approved

| Where | What | Kind |
|---|---|---|
| `interface/door/src/phone.rs`, new | The phone door: 127.0.0.1, a port of its own, the three locks | new |
| `interface/phone/`, new | The page, in Rust | new |
| `interface/door/src/server.rs` | Nothing. The window's door is never handed on by Tailscale | none |
| `interface/brain/src/house/` | Opens the phone door when it is switched on; two orders at the PC: "pair my phone", "forget my phone" | small |
| `interface/guard/src/question.rs`, `trust.rs` | The mark "phone", without the trust rule | **safety: the exact lines are shown first** |
| `interface/guard/src/remote.rs` | `SWITCHED_ON` becomes the owner's setting; M4 would change its rule on approvals | **safety: the exact lines are shown first** |
| The old brain, the protected files, the database | Nothing | none |

Settings, all off or empty at first: `JARVIS_PHONE=on`, `JARVIS_PHONE_PORT`, `JARVIS_PHONE_NAME` (the PC's name in Tailscale). New packages
on the PC: none expected; `ring`, already there for safe connections, checks the signatures.

## Steps

Each is one pull request, off by default, and done when it has worked on a real phone.

| Step | What the owner can do then |
|---|---|
| M0 | Nothing new in JARVIS. Tailscale is tried on the PC and the phones with a harmless test page: does the old PC run it, does the page open at home and away, do pairing keys, the home screen and passkeys work on both phones |
| M1 | Pair a phone; see the state, the conversation and the goals; press Stop |
| M2 | Write or dictate, and read the answer; hear it from the phone |
| M3 | Get a message when JARVIS needs the owner or a long goal is done. It says only "JARVIS needs you": it travels through Google's or Apple's service |
| M4 | Say yes to level 2 from the phone, only if the owner decides so later (decision 1) |
| M5 | The phone as a moving camera (step 5.6 of the features) |

Checked in each step: a phone that was never paired, a forgotten one, an old or repeated order, a wrong signature, a request without
Tailscale's name, two phones at once, the PC asleep, and JARVIS starting anew. The tests that the window's door has today must pass unchanged.

## Decided by the owner (2026-12-31)

1. **Approvals stay at the PC.** The phone can look, ask, do what is harmless, and stop. A yes to level 2 from the phone, with the fingerprint or
   the face, would change a safety rule: it is a step of its own (M4) and a new decision.
2. **The page's logic is Rust** (WebAssembly), with a small HTML and CSS file and a loader that a tool writes.
3. **Only the phone answers** what was asked from the phone; the PC stays silent.

The exact lines of a safety file are still shown before they are changed.

## M0: the test page

**Tried by the owner on 2026-12-31, Android phone, Chrome, through `tailscale serve`:**

| Question | Answer |
|---|---|
| Does the page open on the phone through Tailscale, with a safe address? | yes |
| How does Serve hand the address on? | With the PC's Tailscale name, so the door must know that name |
| Is the owner's name there (`Tailscale-User-Login`)? | yes; and it is missing when the page is opened on the PC itself |
| A pairing key that cannot be copied out | made |
| Fingerprint or face | made **and** used once |
| The phone's voice | spoke to its end |
| Messages | possible; none was sent yet |

A second time the same, with Wi-Fi on; text could be entered, and the report was sent.

Not tried yet: from the home screen, away from home (without Wi-Fi), an iPhone. Whether the text was dictated or typed was not said. The report says "Android 10" for the phone;
Chrome is known to say that for newer ones too, so the true version is not known.

The test page was in Python, only for this test. It stays on the branch `claude/phone-plan` and never came into JARVIS. The entry "JARVIS phone test"
among the phone's passwords can be removed.

## M1: what was built, and what differs from the plan

- **No setting for the PC's name.** The door takes a name that ends with `.ts.net`, the name is part of what the phone signs, and Tailscale's mark must be there.
  So there are two settings: `JARVIS_PHONE=on` and, only when 7791 is taken, `JARVIS_PHONE_PORT`.
- **The page is carried ready-made** in `interface/phone/built`, with a test that fails when it is older than its source. So nobody needs the tool
  `wasm-bindgen` to build JARVIS, on GitHub neither.
- Tailscale's own source (1.106.6) was read: it removes these marks when a visitor sends them, writes `Tailscale-User-Login` for a device of the network only,
  and `Tailscale-Funnel-Request` for a visitor from the open internet. The door refuses the second kind, and does not open at all when Funnel is on at the start.
- The safety file `guard/src/remote.rs`: the owner approved the lines on 2026-12-31. `question.rs` and `trust.rs` are not changed; M2 needs them.

## What stays true whatever we do

- Tailscale is another company: its program must run on the PC and on each phone, and whoever gets into that account gets through the first lock
  (not through the second). So: two-step verification.
- The safe address puts the PC's name in Tailscale into a public list of certificates. The name should say nothing about the owner. The list
  shows the name only; nobody gets in by it.
- A phone that is lost while unlocked can do what the table above allows, until "forget my phone".
- Tailscale works as a VPN on the phone. Another VPN app may not run at the same time.

## Not known yet

Whether the pairing key stays in the iPhone's home screen page for good. Whether passkeys work
there. Both need an iPhone.

Sources, 2026-12-31, read in search results: [Serve](https://tailscale.com/docs/features/tailscale-serve),
[its command](https://tailscale.com/docs/reference/tailscale-cli/serve), [names in the public list](https://tailscale.com/docs/how-to/set-up-https-certificates),
[Tailscale on the iPhone](https://tailscale.com/docs/install/ios), [on Android](https://tailscale.com/kb/1079/install-android),
[microphone and camera](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia),
[messages on the iPhone](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/),
[messages in Chrome](https://web.dev/push-notifications-subscribing-a-user/), [passkeys](https://developers.google.com/identity/passkeys/faq),
[a report on passkeys from the home screen](https://developer.apple.com/forums/thread/815784). The rows on speech and on two VPNs are from
general knowledge and are tried in M0.
