# JARVIS on the phone: Home with real numbers, and the list of phones

Stage 1, parts a and b, of `docs/implementation/JARVIS_PHONE_COMMAND_CENTRE.md` (branch `claude/phone-centre-plan`), chosen by the owner on 2027-01-01. Branch `claude/phone-home`, on top
of `claude/phone-power`. Not merged. Off unless `JARVIS_PHONE=on`.

## What is there

| Part | Where |
|---|---|
| Numbers: processor, memory, disks, running time, model, voice, task, agents, goals, warnings | `brain/src/house/views.rs` measures and `door/src/phone.rs` names each field that leaves; nothing else does |
| Not measured is "not known"; without the PC the last numbers are grey, with their time | `phone/src/words.rs`, `phone/src/lib.rs` |
| The list of phones, forget one, power of all off | `/api/phones`, `/api/forget`, `/api/power-off` in `door/src/phone.rs` |
| The rule for it | `Wants::Less` in `guard/src/remote.rs` (**safety file**): an order that only takes away, open to every paired phone, through the same signature, age and once-only checks |
| "phone power off" (typed or said), "phone power on" (typed only) | `brain/src/house/phone.rs` |

Forgetting and switching off answer an open question of these phones with no, end their sessions and tell every open page at once. The power stays off over a new start; when the PC cannot
tell whether it is off, it is off. A phone never sees the id of another one.

## Checked

- **Unit and integration, Linux:** new are 4 tests in `door/tests/power.rs`, 5 in `phone/tests/words.rs`, 1 in `brain/tests/outside.rs` (the whole program, an order said and typed); two
  were extended. The whole workspace: 757 passed and 1 failed in the long run; the one looked for the file in a wrong folder, was corrected, and passes.
  `clippy` for Windows and `fmt` without a word.
- **In a browser:** Chromium as a Pixel 7 and an iPhone 14 with a made-up lock, the whole `jarvis-brain`, stand-ins for the model and Tailscale: 20 checks in three looks. A file that the
  forgotten phone had asked to delete was still there. The test was thrown away afterwards.
- **The Windows program in Wine** (not Windows): processor, memory and disks reached the page.
- **Broken on purpose:** 12 safety lines taken out one at a time; each was noticed, three of them by a test that then waits for an answer that never comes.

## Found on the way

- After "power off" the other pages showed the old state for up to ten seconds, though the guard already refused. They hear it at once now.

## To know

- Not tried on a real phone, nor on the owner's PC.
- Whoever holds an unlocked paired phone can lock out the others. That costs a new pairing at the PC and gives nothing.
- "Power off" does not stop what JARVIS is doing at that moment. STOP does.
