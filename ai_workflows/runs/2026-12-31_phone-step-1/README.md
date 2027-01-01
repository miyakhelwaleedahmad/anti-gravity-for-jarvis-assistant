# JARVIS on the phone, step M1: pair, look, stop

Plan: `docs/implementation/JARVIS_PHONE_PLAN.md`, approved by the owner on 2026-12-31. The lines in the safety file `interface/guard/src/remote.rs` were shown and
approved the same day ("Approve phone lines").

## What was built

| Where | What |
|---|---|
| `interface/guard/src/remote.rs` | The owner's switch `JARVIS_PHONE=on` instead of a fixed "off"; a paired phone may stop JARVIS |
| `interface/door/src/phone.rs` | The phone's door: 127.0.0.1:7791, three locks, four addresses (state, talk, goals, stop) |
| `interface/phone/` | The page: Rust, run as WebAssembly, in a small frame of HTML and CSS |
| `interface/brain/src/house/phone.rs` | Opens the door when it is switched on and Funnel is off; "pair my phone", "forget my phone" |

No new outside package: `ring`, `base64`, `js-sys`, `web-sys` and `wasm-bindgen` were in `interface/Cargo.lock` already. The old brain, the database and the window's door
are not changed; the recorded answers of the window's door are the same.

## Checked

- **Unit and integration, Linux:** nine tests of the door (`interface/door/tests/phone.rs`): a paired phone; the same order twice; another key; another address, body, time
  or owner; without Tailscale's mark; through Funnel; codes that are wrong, old, used or guessed; a forgotten phone; a damaged file; without the setting.
- **In a browser:** the real page and door in Chromium, set up as a Pixel 7 and an iPhone SE, with a small stand-in for Tailscale: pairing, a wrong code, state, talk, goals, Stop, a new
  start of JARVIS, "forget my phone". The key cannot be copied out of the browser.
- **Found on the way:** a long line was shortened before its secrets were taken out, so that half a key could have been shown. Now it is the other way round.

## Not checked

Safari, a real phone, real Tailscale with this door, and JARVIS himself behind it (the test had a made-up one). Only the owner's phone can show that.
