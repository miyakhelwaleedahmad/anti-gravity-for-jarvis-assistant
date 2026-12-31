# JARVIS on the phone: the plan

**State: nothing is built. The owner chose the way on 2026-12-31: Tailscale. The other decisions below are open.** It is feature 3 of `JARVIS_NEXT_FEATURES.md`; the owner put it
directly after the Rust brain (2026-12-28). It is built into the Rust brain only.

## What it is

A JARVIS page that the phone opens and keeps on its home screen like an app. No app shop. The owner writes or speaks to JARVIS, sees what it
does, and later uses the phone as a moving camera (step 5.6). The PC does the work: when it is off, the phone cannot reach JARVIS.

## How the phone reaches the PC

Today every port of JARVIS listens on this PC only (`interface/guard/src/remote.rs`, `security/remoteAccess.ts`). A phone's browser gives the
microphone and the camera only to a page with a safe address (https). So one of these is needed:

| Way | Good | Bad |
|---|---|---|
| **A. Tailscale** (chosen by the owner, 2026-12-31) | A private network of the owner's own devices, at home and away. It gives the page a real certificate and hands it on to `127.0.0.1`, so **JARVIS keeps listening on this PC only**. Its Personal plan is free (looked up 2026-12-31) | A program and an account of another company on the PC and the phone |
| B. Home network, with a certificate of our own | Nobody else is part of it | Works at home only. The phone warns about the certificate, or it must be installed there. Needs new Rust packages. JARVIS listens on the network |
| C. A server on the internet | Works everywhere | Costs money, and JARVIS would hang on the open internet. Not proposed |

Not checked yet: whether Tailscale's current version runs on this Windows 10 PC without AVX. That is the first thing to try.

## Rules

- **A door of its own.** What comes through Tailscale looks to JARVIS as if it came from this PC. So the phone gets a port of its own with its own
  rules, and the door of the window (7790) is never handed on.
- **Only a paired phone.** The PC shows a code, the phone types it once, and then has a key of its own. "Forget my phone" at the PC ends it at once.
- **Less than at the PC.** `remote.rs` allows level 1 at most, no approvals, no full control and no change of permissions. Its rules are written
  and tested, and switched off. They stay the base.
- **Off until the owner switches it on**, and the window shows plainly while a phone is connected.
- What JARVIS says on the phone holds no key and no password, as in its logs.

## Steps

| Step | What the owner can do then | Needs |
|---|---|---|
| P0 | Nothing yet: Tailscale is tried on the PC and the phone | the owner, about 15 minutes |
| P1 | Pair the phone; see whether JARVIS runs, what it does, and its last answers. Nothing can be changed | P0 |
| P2 | Write to JARVIS and read the answer | P1 |
| P3 | Speak to it, and hear the answer from the phone | P2, and the choice of the hearing below |
| P4 | Approve or refuse something from the phone | **a decision of the owner, below** |
| P5 | Get a message when JARVIS needs an answer or a long goal is done | P2 |
| P6 | The phone as a moving camera (step 5.6) | P3 |

Each step is one pull request, off by default, and done only when it has worked on the owner's phone.

## What the owner decides

1. **The way:** decided, A (Tailscale).
2. **Which phone:** Android or iPhone. On an iPhone, messages (P5) come only to a page that was put on the home screen, from iOS 16.4 on.
3. **Approvals from the phone (P4).** Today's rule is "approvals are given at the PC only", and the wish in the list of features is "ask or
   approve something away from the PC". Both cannot hold. Proposed: only levels 1 and 2, one at a time, with the whole question on the screen and the
   phone unlocked again. Deleting, sending and paying stay at the PC.
4. **Hearing on the phone:** the phone's own keyboard microphone costs nothing and works at once. An online recogniser with the owner's key is
   nicer and costs money.

## What could go wrong

| Risk | What protects against it |
|---|---|
| The phone is lost or stolen | "Forget my phone" at the PC; the key is only good for the small set of rules above |
| Somebody else gets into the Tailscale account | JARVIS still wants its own pairing key |
| A web page makes the phone send orders | Only JARVIS's own page is answered, each order has a token of its own, as with the window |
| The PC sleeps | The page says that the PC cannot be reached, and not that JARVIS is broken |

Sources, 2026-12-31: [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve),
[its command](https://tailscale.com/docs/reference/tailscale-cli/serve), [its free plans](https://tailscale.com/docs/account/manage-plans/free-plans-discounts),
[the microphone and the camera need a safe address](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia),
[messages on an iPhone](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/). Read in search results only.
