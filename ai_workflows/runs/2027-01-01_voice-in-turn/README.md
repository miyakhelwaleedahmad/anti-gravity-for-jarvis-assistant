# Windows' voice makes one sentence after the other

**Seen on 2026-12-31, on GitHub's Windows:** a test that lets Windows' voice speak ended with 0xC0000409 from time to time. The program is
ended by Windows itself, so the whole Rust brain would be gone.

**Cause, measured with Windows' voice alone (branch `claude/echo-crash`, test only; each number is out of 90 starts of a program):**

| What the program did | Ended by Windows |
|---|---|
| two sentences at the same moment | 46 |
| a sentence 40 ms after one that is still made | 4 |
| a sentence 10 or 150 ms after it | 0 and 0 |
| six threads that take turns (two runs) | 0 and 0 |

The place is always `MSTTSEngine_OneCore!CTTSEngine::LocalSpeak`, which registers something of Windows' own and ends the program when that
is refused (`FAST_FAIL_INVALID_ARG`). Why two of them disturb each other there is inside Windows and was not looked at further.

**In JARVIS:** with `JARVIS_TTS_WINDOWS=on` (off by default), an interrupted sentence is still made to its end while the next one may begin
(`Mouth::stop` in `interface/voice/src/own.rs`). That JARVIS itself was ended this way was never seen.

**Change, approved by the owner:** `make` in `interface/pc/src/speak.rs` lets one sentence after the other through. No new package, no
setting, no protected file.

**Test:** `interface/pc/tests/voices.rs` starts twenty programs that each make two sentences at once, six times. It runs on Windows only.

**Cost:** a sentence that follows an interruption waits until the interrupted one is made.

**Open:** the owner's PC.
