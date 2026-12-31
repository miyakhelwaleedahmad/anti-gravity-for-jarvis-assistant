# Hearing: a phrase is sent once more when the connection is cut

**Seen on the owner's PC, 2026-12-30, with the Rust brain:** "Recognition error: [WinError 10054] An existing connection was forcibly closed by
the remote host", twice within ten seconds. The owner had spoken; both phrases were lost, and JARVIS said nothing.

**Cause:** `WakeWordDetector._transcribe` in `voice/wakeWords.py` treats `sr.RequestError` as a failure of the network. A connection that is
cut while the answer is read comes as `ConnectionResetError`, fell into "another error", and the phrase was dropped.

**Change (`voice/wakeWords.py`, a protected file):** on a `ConnectionError` the same phrase is sent once more. The owner saw the exact
lines and approved them on 2026-12-31. Nothing else in the file is changed. Both brains use it.

**Checked:** `tests/python/test_wakeword_connection_reset.py`, new: 6 of its 10 checks failed before and pass now. The other tests of the
wake word pass. It is one more step of the CI job for Python. Linux only.

**Open:** a live run on the owner's PC. When the second try fails too, the phrase is still lost, and the owner is not told.
