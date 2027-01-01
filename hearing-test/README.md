# Try JARVIS's hearing in Rust

A small program for one thing: 20 sentences in your own voice, to see whether the hearing in Rust understands them and wakes only when it is called.
**It is a test. Google still hears for JARVIS, and nothing in JARVIS changes.**

`jarvis-hearing-test.exe`, 740 KB, SHA-256 `04f166c6e4ce39b3ab1f750eb09469f396bddc95dc26b2aefc63a2376d4da5dc`
Its source is in `interface/hearing-test/`, on top of branch `claude/rust-ears`.

## What it does, and what it does not

- The microphone is on only while the program runs.
- Your sounds stay on this PC: `%LOCALAPPDATA%\JARVIS\voice-try`, outside of the project. It refuses a folder inside of a git project.
- It cannot send them: it has no code for the internet, and loads no Windows library for it.
- It does not start JARVIS, does not read `.env`, changes no setting and does not start with Windows.
- It needs the Whisper model (`Systran/faster-whisper-tiny`) that is on the PC already. It downloads nothing.

## How to try it (CMD, in JARVIS's folder, JARVIS closed)

1. Get it. The last line but one must be the SHA-256 above:

   ```bat
   git fetch origin claude/rust-ears-test && git show FETCH_HEAD:hearing-test/jarvis-hearing-test.exe > interface\dist\jarvis-hearing-test.exe && certutil -hashfile interface\dist\jarvis-hearing-test.exe SHA256
   ```

2. The 20 sentences, about five minutes:

   ```bat
   interface\dist\jarvis-hearing-test.exe
   ```

   One sentence comes at a time. Say it, look at the answer, then press Enter for the next one. **A** and Enter: once more, both count. **W** and Enter: you said it
   wrong; it is deleted and does not count. **Q** and Enter: end.

3. Does ordinary talk wake him? Talk or let the TV run for 5 minutes, without saying "Jarvis". No sound is kept:

   ```bat
   interface\dist\jarvis-hearing-test.exe listen 5
   ```

The same sounds once more, without speaking: `interface\dist\jarvis-hearing-test.exe again`

Delete your sounds: `rmdir /s /q "%LOCALAPPDATA%\JARVIS\voice-try"`

Send only the words and numbers that are shown, never the sounds.

## What is known, and what is not

| Tried with | Calls understood | Wrong wake-ups |
|---|---|---|
| Recordings of real people, from others | 576 of 605 | 0 of 810 |
| These 20 sentences, four computer voices, in Windows' stand-in on Linux | 33 of 40 | 1 of 40 ("Java is a programming language.") |
| Similar names, 22 computer voices | not asked | 31 of 264, most of them "Jervis" |
| **Your voice, this version** | **not tried** | **not tried** |

So it cannot be promised that an ordinary sentence never wakes him. That is what the test is for. Twenty sentences are few: one more or less changes the result a lot.
