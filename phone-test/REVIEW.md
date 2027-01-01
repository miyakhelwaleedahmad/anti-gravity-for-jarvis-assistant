# The phone test: what was changed, checked and is still open

2027-01-01. **Nothing here was tested on the owner's PC or on a real phone.** That is what the program is for.

## The two programs

| File | Size in bytes | SHA-256 |
|---|---|---|
| `jarvis-brain-phone.exe` | 22,125,056 | `1d47cfca61d2874b4334ab3391cd57fa796a6da6a4c8f6072520704151ef01b2` |
| `jarvis-phone-test.exe` | 995,840 | `e820d3b230e2ca20793d86bff6f671f28bc3200f049f4891edcbdbb623a9308e` |

## Every file that was changed

All of them are on the branch `claude/brain-program`. Nothing in `main`, in `claude/phone-power` or in a protected file was touched.

| File | |
|---|---|
| `README.txt` | four lines more, which point here |
| `jarvis-brain.exe` | **not changed** |
| `phone-test/README.md` | new: how it fits together, the test step by step, how to build |
| `phone-test/REVIEW.md` | new: this |
| `phone-test/jarvis-brain-phone.exe`, `phone-test/jarvis-phone-test.exe` | new: the programs |
| `phone-test/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `rustfmt.toml`, `.gitignore` | new: how it is built |
| `phone-test/src/main.rs` | new: the talk with the owner, pauses, the report |
| `phone-test/src/pc.rs` | new: what can be seen of the PC |
| `phone-test/src/made_up.rs` | new: the made-up phone (simulated) |
| `phone-test/src/real.rs` | new: the steps with the real phone, and the proof for each |
| `phone-test/src/log.rs`, `line.rs`, `results.rs`, `lib.rs` | new: reading JARVIS's log, one request, the results |

## Security review of the test program

| Question | Answer |
|---|---|
| A way around JARVIS's rules? | None. It sends the requests a phone sends, to the same door. JARVIS's brain, door, guard and list of tools were not changed for it |
| Does it switch anything on? | No. It sets no setting, writes no `.env` and starts no program except `tailscale`, with `status` and `serve status`, which only show |
| Does it start with Windows? | No. It enters nothing in Windows. After the restart of the PC it checks that JARVIS did not start by himself |
| Is anything open to the network? | It listens nowhere. It checks that JARVIS's four ports cannot be reached at the PC's own addresses, and that Funnel is off |
| Secrets | None in the source, none in the two programs (searched). The key of the made-up phone is new each time, stays in memory and ends with the program |
| Can the made-up phone do harm? | It is paired with a code you type, without a fingerprint, so it can approve nothing from level 3 on. It asks only for "close notepad" and never gives a yes that counts. "forget my phone" ends it, and that is checked |
| Fingerprint and face | They stay in the phone. The PC gets a public key and signatures. The program only looks whether there is a key |
| What it writes | `phone-test.json` and `phone-test-report.md` in the test folder. No names, addresses, keys or texts of yours |
| The owner's memory | The test has its own folder for data, notes and index, and the program stops when one of the three is not set to it |
| `unsafe` code | Forbidden in the program |
| Packages | `serde`, `serde_json`, `sha2`, `base64`, `ring`: the same versions as in JARVIS, nothing new |

## Results

| What | Where it ran | Result |
|---|---|---|
| The test program's own tests | Linux | 15 passed, 0 failed; `clippy` and `fmt` without a word |
| The whole Rust workspace of `claude/phone-power` | Linux | 748 passed, 0 failed |
| The same on GitHub, with real Windows | GitHub | see below |
| Both programs of this folder together: this PC and the made-up phone | Wine, which imitates Windows | 27 of 27 checks as they should be: 7 about the PC, 20 made-up. Tailscale was imitated. JARVIS ended by himself without an error |
| The whole guided test | Linux, the real brain; **a browser played the phone**, Tailscale and the language model were imitated | every step passed but one: the second phone was left out. Done in two parts, because one step told the owner too little (see below). The second part ran with the final source |
| **A real Windows PC with these two files** | | **not done** |
| **A real phone, real fingerprint or face, real Tailscale** | | **not done** |

GitHub, commit `defb29f`: `windows` passed, `interface` (the Rust part, on real Windows: format, `clippy`, build, 748 tests) passed, `python-checks` passed, `live-providers` is skipped as always. `build-and-test` (the old brain on Linux, which this work does not change) was still running when this was written.

Four mistakes were found and put right while testing the test:

- "A request that is 61 seconds old" was refused, but for another reason, because JARVIS had just started. It is tried later now, and a refusal counts only with the right reason.
- With its own data folder alone, JARVIS would still have used the owner's Obsidian notes. Now a folder for them is set, too, and checked.
- That check was made, but it was missing in the report. Now a test demands that everything that is looked at is in the report.
- One step said to type `exit` while a question was open. JARVIS takes the first word typed then as the answer (No), so he did not end. The step now says to type it twice.

## Limits

- **PIN instead of finger.** The phone decides what it takes as its lock. WebAuthn only tells the PC that the phone knew its owner, not how. The report holds what the owner says about it.
- **The program cannot see the phone.** A step counts only when JARVIS's log shows it and the owner says that the phone showed it. Steps without a line in the log rest on the owner's word, and the report keeps them apart.
- **Sending an old answer again** cannot be done with a real phone by hand. The made-up phone does it. With the real one, step "One Yes is used up" shows that the same order is asked again.
- The session of the page ends after 30 minutes without a word. That is covered by JARVIS's own tests, not by this program.
- The settings are checked in the window of the test program. It has those of JARVIS's window because it is started from there, as the guide says.
- JARVIS's ears and voice run during the test as usual. What he hears may bring a question at the PC in between.
- The brain in this folder does not have the repair of pull request 182: two sentences at the same moment can end JARVIS on Windows. If he ends in the middle of speaking, that is probably it.
- The files are not signed, so Windows may warn about an unknown program.
- On the phone, voice messages, documents and the live talk are **not built**.
