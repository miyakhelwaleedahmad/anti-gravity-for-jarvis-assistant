# 2026-12-04 — forget_memory did not reach the Obsidian vault

> Owner-chosen follow-up from `2026-12-02_story-taste` (07 Limitations:
> "`forget_memory` does not reach Obsidian"). Short-form record.

## Protected-file approval

`memory/secondBrain.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-04, "Yes, fix it (Recommended)", in answer to "May I
add a forgetMemory(text) function to the protected file memory/secondBrain.ts,
so that when you tell JARVIS to forget a fact, its Obsidian copy is marked
"forgotten" (not deleted; your own notes never touched), and have
forget_memory (core/tools/memoryTool.ts, not protected) call it?"
`core/toolCatalog.ts` (protected) is not changed. Its `forget_memory` output
description does not list the new `vault` field.

## 01 Diagnosis

- `memoryManager.rememberFact` also files a fact in the second brain
  (`ingestFact`) when a vault is set, the source is the owner or an agent,
  and the importance is 5 or more.
- `forget_memory` (`memoryManager.forgetFacts`) removed the fact from the
  fact store and the search index only.
- Every planning call reads the vault: `unifiedContextBuilder` →
  `secondBrain.retrieveForTask` → `search`. So a forgotten fact could still
  reach the model.
- Reproduced with a temporary vault: after `forget_memory`, a vault search
  still found the fact's note.

## 02 Implementation

- `memory/secondBrain.ts`: `forgetMemory(fact)`.
  - It finds the JARVIS memory note that holds the fact: the same
    `jarvis_id` (`contentId` of the fact's terms, as `remember` makes it), or
    a body line equal to the redacted fact.
  - It marks the note `status: forgotten`, so `search()` skips it (since
    PR #23). It adds a history line and refreshes the indexes.
  - The note is kept: "forget" in the second brain never deletes. The owner
    deletes for good in Obsidian.
  - Notes without `jarvis_managed` (the owner's own) are never changed.
- `core/tools/memoryTool.ts`, `forget_memory`:
  - it calls it for each removed fact;
  - its JSON gains `vault` (per fact: `marked forgotten: <path>`,
    `no note`, `not configured`, or `not reachable: …`);
  - the message says so.
  - The after-action check is unchanged.

## 03 Verification

- `tests/forgetReachesVaultTest.ts`: 12 checks, with a temporary vault and
  the real `rememberFact` → `ingestFact` → `forget_memory` path.
  - With the old code, 6 fail: the note was not marked, and a search still
    found it. With the fix, all 12 pass.
  - While writing it, the note lookup was corrected. It first matched the
    memory index note, which lists the fact's title, so one check passed by
    accident. It now matches memory notes only.
- Existing tests still pass:
  - `memoryForgetTest` 16/16
  - `secondBrainTest` 108/108
  - `secondBrainIntegrationTest` 50/50
  - `memoryIntelligenceTest` 109/109
  - `vectorDeleteQueueTest` 12/12
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`, with the other
  two fixes of this PR): 291 passed, 0 failed, 9 skipped.
- Not yet tested on the owner's PC.

## 04 Limitations

- The owner's own notes with the same words stay searchable. They are the
  owner's, and JARVIS never changes them.
- A fact whose vault write is still queued in the outbox (vault away when it
  was saved) is not found. It is filed when the vault is back. Forget it
  again then.
- When the vault is unreachable, nothing is marked. The reply says so, and
  the vault's own search finds nothing while it is unreachable.
- Facts forgotten before this change keep their vault notes. Forget them
  again, or mark them in Obsidian.
