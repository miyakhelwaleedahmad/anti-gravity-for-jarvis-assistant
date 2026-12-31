# Hearing: a command with the name at the end

**Seen on the owner's PC, 2026-12-31, with the Rust brain:** "close the Notepad Jarvis" was heard as "Jarvis" alone. JARVIS waited six seconds
for a command, and the one that was said was lost.

**Change (`voice/wakeWords.py`, a protected file):** with nothing after the name, the words before it are the command when the first of them is
one of a short list ("open", "close", "what", …) and there are at least two. The owner saw the lines and approved them on 2026-12-31.

**One word less than approved:** "play". The owner's decision of 2026-12-07 was that words before the name are not used, so that talk nearby is
no command, and its test has the example "play music Jarvis". That test is unchanged and passes; the owner was told.

**Checked:** ten new checks in `tests/python/test_wakeword_answer_before_name.py`; 4 failed before. All tests of the wake word pass. Linux only.
Deleting and the like still ask the owner first.

**Open:** a live run on the owner's PC.
