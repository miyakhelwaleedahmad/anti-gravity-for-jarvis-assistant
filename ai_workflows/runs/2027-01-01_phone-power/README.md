# JARVIS on the phone: writing to him, and the yes with fingerprint or face

Asked for by the owner on 2027-01-01 ("the power that I have in my PC … is also in my mobile"), and approved the same day with eight conditions. How it works:
`docs/implementation/JARVIS_PHONE_PLAN.md`, "The yes on the phone". Branch `claude/phone-power`, not merged, no pull request.

## The eight conditions

| Condition | How it is met | Shown by |
|---|---|---|
| 1. The existing security | One gate, one list of risks, one set of path and command rules: those of `interface/guard`. The phone answers the gate's own question | `what_the_pc_refuses_the_phone_is_refused` |
| 2. The phone's own biometrics, nothing collected | WebAuthn, `userVerification: required`, the phone's own lock only. The PC keeps a public key (`door/src/finger.rs`) | `a_finger_that_is_not_the_owners_own_for_this_is_none`; the browser test |
| 3. Bound to one action, short, once | A SHA-256 seal over the tool, every argument, the shown text, the risk, the time, the phone, the session and the user; 120 seconds; used up by the first answer; the permit opens one call | `the_seal_holds_everything_that_is_approved`, `a_yes_runs_this_one_call_and_no_other`, `a_yes_that_comes_too_late_or_twice_is_none` |
| 4. Critical: a code as well | Level 4 needs the letters and the finger | `a_critical_yes_needs_the_code_and_the_finger` |
| 5. Off by default; pairing at the PC; no silent downgrade | `JARVIS_PHONE_POWER=full`, only this word; a code that stands at the PC; without the finger no yes from level 3 on | `without_the_owners_setting_…` (two), `a_phone_is_paired_at_the_pc_or_not_at_all`, `without_a_finger_nothing_dangerous_is_approved` |
| 6. Never weaker than the PC, no lasting yes | The PC's rules run first; full control mode is given at the PC only and does not count for the phone | `one_yes_never_becomes_a_lasting_one` |
| 7. Tests | Below. **The test on a real phone is open: only the owner can do it** | |
| 8. Evidence, separate branch | This record, the plan, the pictures and the diff for the owner | |

## Checked

- **Unit and integration, Linux:** new are 10 tests in `interface/door/tests/power.rs` (the real guard behind the real door, with a made-up lock that signs as a phone does), 9 in
  `interface/guard/tests/from_the_phone.rs`, 1 in `guard/src/question.rs`, 1 in `door/src/talk.rs`, 2 in `interface/phone/tests/words.rs`, 1 in `interface/tools/tests/requests.rs`. The whole
  workspace: 748 passed, 0 failed; `clippy` and `fmt` without a word.
- **In a browser:** Chromium as a Pixel 7 and an iPhone 14, its built-in virtual lock, the whole `jarvis-brain`, a stand-in for the language model and one for Tailscale, a folder of
  its own. 24 checks: among them a finger that is not confirmed, a lock that is gone, an answer sent twice, an old answer to a new question, another phone, letters and finger together,
  and real files that were or were not deleted accordingly. This test was thrown away afterwards, as agreed for tests that are not Rust.
- **Broken on purpose:** 19 safety lines were taken out one at a time in a copy, and a test failed for 18 of them. The one left is the second of two clocks for the 120 seconds; with both
  out, the test fails. Two of the 18 had no test of their own at first and got one.

## Found on the way

- The look "Daylight" made the page wider than the phone. Fixed.
- "Enable full control mode" was answered on the phone with "say 'enable full control mode'". Now he says that it is switched on at the PC only.
- The talk on the phone showed JARVIS's notes to himself ("[Planning] Using tools: …"). They are left out now.
- With `JARVIS_LEVEL2_POLICY=session` the phone cannot change anything, by design. JARVIS's window says so at the start and names `ask`.

## To know

A yes to small things (level 2) needs no finger, only the tap in the open page; at the PC a typed or spoken yes is enough for them, too. With
`JARVIS_LEVEL2_POLICY=trust` the everyday ones run from the phone without a question, as they do at the PC.

## Not checked, not built

A real phone, its real fingerprint or face, Safari, real Tailscale and Windows with this page. Voice messages, documents and the live talk do not exist yet; the page shows no button for them.
What it cannot do by its nature (a PIN instead of the finger, the letters on the same screen) stands in the plan.
