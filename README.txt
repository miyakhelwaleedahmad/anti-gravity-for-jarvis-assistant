JARVIS's brain in Rust, for Windows (interface/brain in main).
This branch only carries the program. The source is in main.

Built from main, commit a6bf2c2 (pull request 180: the phone, step 1).
SHA-256 of jarvis-brain.exe:
011966aea890f6a4562e4f01668ea775e0c064ccadcb314645b63d9746729728

It goes into interface\dist in the JARVIS folder. It does not take over by
itself: the old brain works until JARVIS_BRAIN_ENGINE=rust is set.

jarvis-brain.exe check    what it finds on this PC; starts nothing
jarvis-brain.exe try      starts, waits a moment, stops
jarvis-brain.exe models   whether the keys and models are right; costs nothing

The phone is OFF until JARVIS_PHONE=on is set. It is not fully tested: no real
phone, no iPhone and no real Tailscale were tried with it.
JARVIS_PHONE_PORT is needed only when port 7791 is taken.
How it works and what stays open: docs/implementation/JARVIS_PHONE_PLAN.md

The phone with writing and approving (branch claude/phone-power, not in main)
is a test of its own, in the folder phone-test. Begin with its README.md.
It replaces nothing here.

The new hearing without Python (branch claude/rust-ears, not in main) can be
tried with the program in the folder hearing-test. Begin with its README.md.
It only writes what it hears, and replaces nothing here.
