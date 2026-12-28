# Rust brain, phase 1, pieces 1 and 2: what the brain decides, says and asks, recorded

## 01 Request

The owner, 2026-12-28: "Start phase 1." Phase 1 writes down what today's brain does, so that the brain in Rust can be held
against it (`docs/implementation/JARVIS_RUST_BRAIN.md`, section 9). These are the first two of six pieces.

## 03 Change

Only tests and documents. Nothing in JARVIS itself was touched.

| Where | What |
|---|---|
| `tests/record/` | the recorder, and what is asked: `words.ts`, `guard.ts` (commands, addresses, labels, paths, risk), `approvals.ts` (questions, answers, covered, secrets, remote), `plans.ts` (plans, replies, tools), `models.ts`, `requests.ts` (whole requests) |
| `tests/recordings/` | 16 files with 7,621 answers, and how to read them |
| `tests/brainRecordingsTest.ts` | today's brain still answers as recorded |
| `ai_workflows/runs/2026-12-28_rust-brain-phase-0/` | the report of phase 0 |

## 05 Verification

| Check | Result |
|---|---|
| Recorded, then compared in a second run, Node for Windows under Wine | 7,621 of 7,621 the same |
| The files that hold for every system, on Linux | all the same |
| One recorded answer changed by hand | the test fails and shows both answers |
| Full suite on Linux | 378 passed, 0 failed (2 blocked, 5 need Windows, Redis, a key or a virtualenv, 3 skipped); the new test passes |
| Real Windows | GitHub's `windows` job of this pull request |
| The owner's PC | not needed for this piece: nothing in JARVIS changed |

Wine is not Windows. That is why the Windows files are compared again on GitHub's Windows.

## 06 Found on the way

Five mistakes of today's brain, listed in `tests/recordings/README.md`. None is changed here; the owner decides whether the Rust
brain copies or corrects them.

## 07 Left

Pieces 3 to 6: memory and context; ports 7790 and 9000 and the
voice handling in `jarvis.ts`; the files without a test; measuring on the owner's PC, and hearing in Rust as an experiment.
