# Two ways for a secret to leave the PC

Found while the brain was rebuilt in Rust (`tests/recordings/README.md`). The owner, 2026-12-29: fix each and every thing, step by step.

## What was wrong

- **`git commit`** looked for key files and passwords in the names that `git status` gives. A new folder is one name there, so a `.env` inside
  it was committed. Only the first hundred changes were looked at. Before the first commit nothing was compared at all.
- **`explain_code`** refused `.env` and nothing else. A private key (`id_rsa`) or a file of tokens in the JARVIS folder went to the model.
  `read_file` refuses them.

## What was done

- `tools/gitTools.ts`: a commit looks at every file by itself, at all changes, and in the first commit too. `git status` for the owner is as before.
- `skills/coding/skill.ts`: the same rule as `read_file` (`security/secretFiles.ts`).

No protected file is changed. The Rust brain never had either.

## Checked

Seven new checks failed before the repair and pass now (`tests/filesAndDevToolsTest.ts`, `tests/secretFileTest.ts`). The recordings `git` and
`doing` are the same. Linux only; Windows is checked by GitHub. Not tried on the owner's PC.
