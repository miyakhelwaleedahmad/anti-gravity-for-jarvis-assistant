# Testing JARVIS on the phone, on your own PC and with your own phone

**Not tested on a real phone yet.** What was tested so far, and how, stands in [REVIEW.md](REVIEW.md).

| File | What it is |
|---|---|
| `jarvis-brain-phone.exe` | JARVIS's Rust brain with the phone page that can write and approve. Built from branch `claude/phone-power`, commit `defb29f`, without any change |
| `jarvis-phone-test.exe` | The test program. It tells you what to do, checks it, and writes a report |
| `src/`, `Cargo.toml`, `Cargo.lock` | The source of the test program, all Rust |

Your normal JARVIS is not replaced: both files have names of their own, and `.env` is not changed.

## How it fits together

```text
 your phone ──Tailscale (encrypted)──► Tailscale on the PC ──► 127.0.0.1:7791 ─► JARVIS (jarvis-brain-phone.exe)
                                                                     ▲              │ writes his security log
                            jarvis-phone-test.exe ───────────────────┘              ▼
                              knocks at the same door as a made-up phone,     W:\jarvis-phone-test\data
                              and reads the log and the list of phones ◄────────────┘
```

- The test program is a visitor. JARVIS does not know it, and it has no way around his door, his questions or his rules.
- It switches nothing on. You switch the phone on yourself, by the lines in step 3, for one window only.
- JARVIS works in a folder of his own for the test. He does not know your memory, your goals or your Obsidian notes there.

## The test, step by step

Everything in **CMD**, not PowerShell. Close your normal JARVIS first. It takes about 40 minutes, and you can stop and go on later.

**1. Download.** Paste this line:

```cmd
cd /d "W:\anti gravity for jarvis assistant" && git fetch origin claude/brain-program && git show FETCH_HEAD:phone-test/jarvis-brain-phone.exe > interface\dist\jarvis-brain-phone.exe && git show FETCH_HEAD:phone-test/jarvis-phone-test.exe > interface\dist\jarvis-phone-test.exe
```

Check both files. The long numbers must be those in [REVIEW.md](REVIEW.md), "The two programs":

```cmd
certutil -hashfile interface\dist\jarvis-brain-phone.exe SHA256 && certutil -hashfile interface\dist\jarvis-phone-test.exe SHA256
```

**2. Tailscale.** Open a second CMD window and leave it open. It hands JARVIS's door on to your own devices, and ends when you close the window:

```cmd
tailscale serve 7791
```

It must say "Available within your tailnet". If it says "internet" or "Funnel": press Ctrl+C and stop here.

**3. Start.** Back in the first window, paste these two lines. They hold for this window only:

```cmd
mkdir W:\jarvis-phone-test & set "JARVIS_DATA_ROOT=W:\jarvis-phone-test" & set "JARVIS_OBSIDIAN_VAULT=W:\jarvis-phone-test\no-notes" & set "JARVIS_VECTOR_STORE_DIR=W:\jarvis-phone-test\index" & set "JARVIS_BRAIN_ENGINE=rust" & set "JARVIS_PHONE=on" & set "JARVIS_PHONE_POWER=full" & set "JARVIS_LEVEL2_POLICY=ask"
start "Phone test" cmd /k interface\dist\jarvis-phone-test.exe W:\jarvis-phone-test
```

A third window opens: the test program. It says that JARVIS does not run yet. Then start JARVIS in the first window:

```cmd
interface\dist\jarvis-brain-phone.exe
```

Wait for "the door for the phone is open", go to the third window and press Enter. From here the test program leads you.

`JARVIS_LEVEL2_POLICY=ask` makes JARVIS ask for small changes, too, so that there is something to approve. With your usual `trust` he would do them at once.

**4. After a pause or a restart of the PC.** Do steps 2 and 3 again; the download stays. When the program asked you to restart the PC, start the test program first and JARVIS only when it says so.

**5. The report** is `W:\jarvis-phone-test\phone-test-report.md`. It names no phone, no person and no address. Send it to me.

**6. Afterwards.** Close the windows. Nothing starts by itself. You may delete `W:\jarvis-phone-test`, the two files in `interface\dist`, and "JARVIS" among the phone's passkeys.

## What is tested

The program has the whole list and writes it into the report, in four parts that are never mixed:

1. **This PC**, looked at by the program: no port of JARVIS can be reached from the network, Tailscale leads to this door only, Funnel is off.
2. **A made-up phone (simulated):** 20 ways that must fail or work, against the running JARVIS. Among them the same request twice, an old one, a changed one, another session, a yes for something else, a yes that comes too late.
3. **The real phone, shown by JARVIS's own log or files:** pairing, No, Yes, the finger that is not confirmed, the finger that is, a question that ends by itself, the letters of level 4, two pages, two phones, JARVIS and the PC started again, and "forget my phone".
4. **The real phone, as you saw it:** text both ways, Tailscale off and on, mobile data.

What you did not do stands there as "not done" or "left out", and then the report says that the test is not finished.

**When something is not right:** tap No, press STOP on the phone, or type `exit` in JARVIS's window (twice when a question is open: the first one only answers it with No). Then send me the text of the windows. The codes for pairing in it are worth nothing after two minutes.

## Building it yourself

Rust 1.97.0; nothing else has to be installed.

```cmd
cd phone-test && cargo test --locked && cargo build --locked --release
```

The brain: branch `claude/phone-power`, folder `interface`, `cargo build --locked --profile brain -p jarvis-brain`.

The files here were built on Linux for Windows (target `x86_64-pc-windows-gnu`), so a file you build yourself has another long number.
