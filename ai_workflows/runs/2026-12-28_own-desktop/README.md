# "Create a folder at my desktop" goes to the owner's Desktop

> Protected file changed: `security/fsPolicy.ts`; the owner saw the exact lines and approved them on 2026-12-28.

## 01 Issue

The owner's PC, 2026-12-28, 10:35 to 10:38, `gemini-3.5-flash-lite` planning. A folder was made, but not on the Desktop. Moving it
failed ("does not exist"), and "create a folder … at my desktop" was refused twice: "JARVIS works with files only in the approved
folders (the JARVIS folder, Desktop, …)". In between JARVIS said "I haven't done anything yet", though the folder existed.

## 02 Diagnosis

- No text the model gets says where the Desktop is or what the owner's Windows folder is called. `Desktop/x` was taken as a folder
  inside JARVIS (reproduced in the test), and `C:\Users\<guessed name>\Desktop\x` is outside every approved folder.
- The log does not show the paths the model chose, so which guess was made on the PC is concluded, not seen.
- The answer named the new folder but not where it is.

## 03 Change

| Where | What |
|---|---|
| `security/fsPolicy.ts` (**protected, owner-approved**) | `Desktop`, `Documents` and `Downloads` at the start of a path, after `~`, or under a Windows user that does not exist here, are the owner's own. The path is checked afterwards as before; another real user's folder stays refused |
| `tools/fsTools.ts` | tells the model how to write such a path, and says where a new folder or file is: "… on your Desktop", "… in the JARVIS folder" |
| `core/actionHonesty.ts` | "I did nothing new just now, sir" instead of "I haven't done anything yet, sir" |

## 05 Verification

| Check | Result |
|---|---|
| `tests/ownDesktopTest.ts` (new) | 14 pass on Linux; the parts for `C:\Users\…` run on Windows only (GitHub's `windows` job) |
| Full suite on Linux | 377 passed, 0 failed; 3 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped |
| The owner's PC | **not run yet** |

## Seen in the same log, not changed

- The small model took "desktop or not" for a wish to open Notepad.
- "Do you know my IP address, Jarvis": with the wake word at the end the question is lost (`voice/wakeWords.py`, protected).
- Speech recognition mishears names, so a folder named by voice can get a wrong name.
