# A9: a failed check keeps the tool's own result (protected `core/toolRegistryV2.ts`)

> Stages 02 (diagnosis) and 03 (patch plan) for a change to a file listed in
> `ai_workflows/_config/RUNTIME_PROTECTED_FILES.md` (line 59: `core/toolRegistryV2.ts`).
> Status: **Approved.** The owner wrote "Approve A9 fix" on 2026-12-19, approving the smallest
> correction proposed in the PR 2 review package (§8): keep the tool's output alongside the
> failure sentence instead of replacing it. This plan is that correction, exactly.

## Diagnosis

1. `tools/devTools.ts` `stopServer` builds a structured result. It holds `stops[]` with `processes`
   (each process's `terminated`, `evidence` and `reason`), `trackedCleanupVerified`,
   `workloadCleanupVerified`, `containment`, `searchIncomplete` and `stillRunning`, plus a `check`.
2. `devTool.execute` returns it as JSON. `ToolRegistryV2.execute` redacts it (`redactResult`, line 898)
   and calls `verifyResult`, which runs the tool's own check (`ownCheck`, which reads `check`).
3. When the check is `failed`, `verifyResult` (lines 1268–1274) returns `success: false`,
   `error: 'VERIFICATION_FAILED'` and replaces `output` with one sentence.
   The tool's JSON is dropped.
4. **Effect:** a caller sees the evidence text but cannot read which process is still running,
   unconfirmed or denied, nor the cleanup levels. This happens exactly when they matter, on a failed
   stop. A probe recorded `body` keys `[]` on a failed stop.

**Root cause:** the failed branch overwrites `output` and keeps no other copy of it.

## Patch plan

**File:** `core/toolRegistryV2.ts` (protected). No other runtime file changes.

**Change 1 (`ToolResult`, after `verification`):**

```typescript
  /** P5: the check of the call's real effect (core/verifiers.ts). */
  verification?: Verification;
  /**
   * A failed check (VERIFICATION_FAILED): the tool's own output as it returned it (already redacted, step 4 of
   * execute), kept because `output` then holds one sentence (A9, owner-approved 2026-12-19).
   */
  details?: string;
```

**Change 2 (`verifyResult`, failed branch):** add one line, `details: result.output,` after `verification`.

`success`, `error`, the sentence in `output` and `verification` stay exactly as they are.

## Why this is safe

- `result.output` has already been redacted (`redactResult` runs before `verifyResult`), so `details`
  carries nothing that `output` did not carry before the replacement.
- `details` is new and optional. No caller reads it yet, so every existing behaviour is unchanged.
  The only whole-result serialisation found (`core/tools/modelSettingsTool.ts:108`) serialises its own
  object, not a `ToolResult`.

## Tests (written first)

New file `tests/registryFailedCheckDetailsTest.ts`, with stand-in tools registered on the real registry:

1. A failed check keeps the tool's output in `details` (a JSON body with a structured field).
2. The sentence in `output`, `success: false`, `error: 'VERIFICATION_FAILED'` and
   `verification.status: 'failed'` are unchanged.
3. A planted secret in the tool's output is redacted in `details`.
4. A verified result and an unverifiable result carry no `details`.

In `tests/devServerOwnershipTest.ts`, section 26: a real failed `stop_server` (nothing can stop it)
exposes `stops[0].processes`, `trackedCleanupVerified: false` and `stillRunning` through `details`.

**Runner:** the related suites and the full suite (`npx tsx tests/runAll.ts`). `protectedPathsP6Test`
must still pass; the protected list itself does not change.

**Live verification on the owner's PC:** not required for this change itself; it is not voice,
Windows control or the browser. Windows PR 2 verification stays open separately.

## Risks

- A caller that copies whole results into logs or memory now copies one more redacted string.
  None was found.
- Nothing is removed or renamed.

## Verification (stage 05, 2026-12-19, Linux)

| Run | Exit | Result |
|---|---|---|
| `npx tsx tests/registryFailedCheckDetailsTest.ts`, before the change | 1 | 2 passed, 2 failed (1, 3: no `details`). 2 and 4 passed, as expected |
| `npx tsx tests/devServerOwnershipTest.ts`, before the change | 1 | 234 passed, 1 failed (26) |
| `npx tsx tests/registryFailedCheckDetailsTest.ts`, after | 0 | 4 passed, 0 failed |
| `npx tsx tests/devServerOwnershipTest.ts`, after | 0 | 235 passed, 0 failed |
| `fallbackArgsTest`, `approvalBudgetR31Test`, `saveRelationTimeBudgetTest`, `protectedPathsP6Test`, `toolTimeoutTest` | 0 each | 9, 82, 7, 43, 14 passed |
| `npx tsc --noEmit -p .` | 0 | — |
| `npx tsx tests/runAll.ts` (alone) | 1 | 332 passed · 0 failed · 0 timed out · 3 blocked · 5 environment · 3 skipped (exit 1 from the 5 missing-prerequisite tests, as before) |

**The change itself:** `git diff -- core/toolRegistryV2.ts`: 6 lines added, none removed.
