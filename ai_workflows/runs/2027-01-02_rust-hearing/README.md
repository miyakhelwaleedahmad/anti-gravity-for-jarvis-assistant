# The Rust brain hears by itself (`JARVIS_HEARING=rust`)

Owner-approved 2027-01-02 ("Build step C"): off by default, in a separate copy, not merged.

**What:** with the setting, the Rust brain opens the microphone itself, sends each phrase to Google's speech service (the one the Python
programs use, but encrypted and with a time limit) and does not start `voice/wakeWords.py` and `voice/stt.py`. When Google cannot be
asked, the small Whisper on the PC writes it down. Without the setting nothing is different. Without a key for Google, Python hears.

**Where:** new `interface/voice/src/{flac,google,hearing}.rs`; `ears.rs` (up to three phrases at once, kept in the order they were said),
`name.rs` (what is nearly the name is a call, as in Python), `ear.rs` (who wrote it down), `base/src/settings.rs` (two settings),
`brain/src/house/begin.rs` (the switch). No guard, approval, router, memory or Python file is changed. No new package: `reqwest` is used already.

**Found on the way:** Google answers late. A "yes" said before JARVIS asked something could have become the answer to that question.
What is said without the name now counts only when it was said after the time for answers began. A test holds that.

**Checked:** all tests of `interface/` on Linux (775); clippy for Linux and Windows; the hearing tests also as Windows programs under Wine;
twelve planted faults, all found; the whole brain started without the setting, with it, and with it but without a key.

**On the owner's PC:** only the Google part, with the test program of step B: 20 of 20 sentences gave the same words as Python.

**Not checked:** the whole JARVIS with this on a real microphone; "yes", "approve" and "cancel" by voice there; an hour of talk or television;
no internet on the real PC. When the microphone does not open, JARVIS tries again and again, but Python does not take over.
