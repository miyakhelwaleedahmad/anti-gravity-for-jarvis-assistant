# The tests wrote into the owner's notes

## 01 Issue

The owner's PC, 2026-12-27, phase 9 test: asked "what am I working on", JARVIS named the right program in front, and then
said the owner is working on `x.py` with a `ValueError` "handled, still working". The owner has no such file.

## 02 Diagnosis

The text exists only in `tests/selfHealingRestartPolicyTest.ts`, as the output of a stand-in service. The runner gives
each test its own data folder, but passed on `JARVIS_OBSIDIAN_VAULT`, so the error notes went into the real vault, and
the second brain found them there.

Reproduced on Linux with an empty pretend vault: this one test wrote more than 20 notes into it. Tests that removed the
setting were not safe either: `config/llmconfig.ts` reads `.env` again and puts a removed value back.

## 03 Change

- `tests/runAll.ts`: every test starts with the vault switched off (empty).
- 17 tests: the setting is made empty instead of removed.
- `tests/ownerNotesTest.ts` (new): both rules, and that no vault is there after `.env` was read.

No file of JARVIS itself is changed.

## 05 Verification

| Check | Result |
|---|---|
| `tests/ownerNotesTest.ts` | fails without the change in the runner, passes with it |
| The 7 tests that work with notes or errors, with a pretend vault set | all pass, 0 files in the vault |
| The owner's PC | **not run yet** |

## Known limits

- The notes already written into the owner's vault are still there. A tool that lists them for the owner comes next.
- A test started by hand, not by `pnpm test`, still sees the vault in `.env` unless it switches it off itself.
