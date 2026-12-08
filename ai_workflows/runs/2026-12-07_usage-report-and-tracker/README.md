# 2026-12-07 — Usage report (Phase 7) and the tracker brought up to date

> **Approved by the owner** (2026-12-07): "approve all and push it". No
> protected file changed.

## 01 Read-only check before the change

- **Phase 2:** step 1 (Jev client, PR #33) and step 2 (Jev first as the goal
  judge, PR #34) are merged. The Jev probe passed on the PC (2026-12-05).
  Left: the owner's PC check of the goal judge.
- **The proposals listed as waiting (MM-1A-P2, P5, P6) were already done:**
  P2 `8a74e75` (PR #2); P5 `f3ac628`, `19fa44b` (PR #6) and `e8baf32` (PR #8);
  P6 `3bdc962`, `6c29ed0` (PR #7). The tracker still listed them as
  READY_FOR_APPROVAL.
- **Phase 7:** usage records have been saved since Phase 1A
  (`data/usage/model_usage.jsonl`) but nothing showed them. On 2026-12-06 the
  owner pasted long `node -e` commands to count Gemini's time-outs.
- **Phase 1B:** no run record or commit was found. An earlier status message
  in this conversation called it done; that is not backed by evidence, and
  the tracker now says so.

## 02 The change

1. **`pnpm usage`** (`scripts/showUsage.ts`, `monitoring/usageReport.ts`):
   per provider over the last 7 days (`--days N`, at most 365): calls,
   answered, failed, timed out, median and 90 % answer time, backup answers,
   tokens, cost where a price is set. It reads the ledger and its rotated
   files, skips broken lines, and prints only numbers and names: never a
   record's error text, a prompt or a key. Time-outs are counted with the
   same rule as the dashboard (`classifyLLMError`, `bridge/llmStatus.ts`).
2. **`docs/implementation/JARVIS_IMPLEMENTATION_TRACKER.md`:** statuses with
   their evidence (commit, PR, run record): Phase 1A COMPLETE, 1B still
   BLOCKED (MM-004), 2 VERIFYING, 3 VERIFYING (G0-09 to G0-11), 7
   IMPLEMENTING; P2, P5, P6 COMPLETE; the Jev row; fixed follow-ups; the
   owner's decision of 2026-12-07.

## 03 Verification (Linux)

- New `tests/usageReportTest.ts` (a made-up ledger in a temp folder): 0
  passed, 2 failed before (module and script missing); 12 passed after.
- Deliberate-bug checks, each caught: every failure counted as a time-out
  (1 fails); no time window (6); error text printed (8); mean instead of
  median (2).
- `pnpm usage` run here prints the table.
- First full CI run: 1 failure, `sourceFileNamesTest` (no two source files may share a name: `monitoring/usageReport.ts` and `scripts/usageReport.ts`). The script was renamed `scripts/showUsage.ts`.
- Typecheck clean; full CI suite: 307 passed, 0 failed, 9 skipped (Windows-only or live tests).

## 04 What is left

- Owner's PC: `pnpm usage` on the real ledger.
- Phase 2: the goal-judge PC check.
- Phase 1B: needs MM-004 (docs verification), or the owner's decision to
  close it as covered by Phase 1A routing.
