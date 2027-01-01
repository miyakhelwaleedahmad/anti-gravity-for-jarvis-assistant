# Trying JARVIS's new hearing

**Not tested yet on the owner's PC, with a real microphone or a real voice.** So far only computer voices were used.

`jarvis-brain-ears.exe` is JARVIS's Rust brain with the new hearing, from branch `claude/rust-ears`, commit `73b249a`.
With the word `listen` it does one thing: for 90 seconds it writes on the screen what it hears.

- It does nothing with your words. It opens nothing and starts nothing.
- It keeps no sound, and sends none to the internet.
- It changes no setting. Your normal JARVIS stays as it is.

## The test

In **CMD**, not PowerShell. Close your normal JARVIS first.

**1. Download**

```cmd
cd /d "W:\anti gravity for jarvis assistant" && git fetch origin claude/brain-program && git show FETCH_HEAD:hearing-test/jarvis-brain-ears.exe > interface\dist\jarvis-brain-ears.exe && certutil -hashfile interface\dist\jarvis-brain-ears.exe SHA256
```

The long number must be:

`282fa94b4db4bc50c7c9e5979aa4573d443c1c3850330e87fc5463d180858373`

**2. Listen**

```cmd
interface\dist\jarvis-brain-ears.exe listen
```

First it says that Whisper is ready, and what it heard from Windows' own voice. When it says "Now you.", say these, with a short pause after each:

1. Jarvis, what time is it?
2. Jarvis, open YouTube.
3. Hey Jarvis, close Notepad.
4. Jarvis.
5. What is the weather today? (without "Jarvis")
6. Jarvis, tell me a story about the moon.

**3. Send the text of the window.** Please leave out lines with something private in them.

Each line ends with two times, like "2.1 s of sound in 0.9 s". The second one says how long your PC needed.

## When it does not work

| It says | What it means |
|---|---|
| the model is not on this PC | The small Whisper file was not found. Send the line |
| It does not work on this PC: … | Send the whole line |
| nothing after "Now you." | Windows' settings: Privacy, Microphone |

## What is known, and what is not

| | |
|---|---|
| Computer voices, one sentence after another | 28 of 30 calls heard; 4 of 74 other sentences taken for a call, all "Travis" or "Java" |
| Tests | 756 passed, 0 failed, on Linux. Windows was only imitated, without a microphone |
| The model file | Read here from a copy converted in the same way. The very file on the owner's PC was not at hand |
| Better or worse than Google, which hears today | not known |
| The speed on the owner's PC | not known |

Afterwards you may delete `interface\dist\jarvis-brain-ears.exe`.
