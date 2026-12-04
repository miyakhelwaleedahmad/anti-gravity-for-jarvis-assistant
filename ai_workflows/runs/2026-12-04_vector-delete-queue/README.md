# 2026-12-04 — Index removals at start-up were lost

> Owner's PC, 2026-12-03. Short-form record.

## Protected-file approval

`memory/memoryManager.ts` is listed in `_config/RUNTIME_PROTECTED_FILES.md`.
Owner approval: 2026-12-04, "Yes, fix it (Recommended)", in answer to "May I
change the protected file memory/memoryManager.ts so that search-index
removals made while the vector service is still starting are queued and done
when it is up (instead of being lost)?"

## 01 Intake (owner's log, at start-up)

```
[Memory] deleteVector failed: Error: Vector API not ready yet (the supervisor reports it is still starting).
[Memory] deleteVector failed: Error: Vector API not ready yet (the supervisor reports it is still starting).
[Memory] deleteVector failed: Error: Vector API not ready yet (the supervisor reports it is still starting).
[Memory] deleteVector failed: Error: Vector API not ready yet (the supervisor reports it is still starting).
```

## 02 Diagnosis

- At start-up the memory tidy-up (decay, trim) removes facts from the fact
  store. It also asks the vector service to remove them from its search
  index.
- The service was still loading, so `vectorRequest` refused at once, as
  designed (it does not wait for the service).
- `deleteVectorReported` logged the error and dropped the removal. Nothing
  retried it, and the start-up rebuild only adds vectors. So removed facts
  stayed in the index for good.
- Effect:
  - Removed facts are never recalled: vector results are matched against the
    fact store.
  - But they take search slots: a top-3 search can return fewer real facts.
  - The duplicate check (`searchVector(fact, 1)`) can miss a real duplicate.
  - The index keeps growing.
  - Each start-up adds error lines.

## 03 Plan and implementation (`memory/memoryManager.ts`)

- The start-up gate's error is marked `notReady`, like the supervisor's
  later "still starting" error already was.
- `deleteVectorReported`: a `notReady` refusal queues the text (one log line
  for the batch) and reports `queued: …`. Other failures are reported as
  before: `not reachable: …`, not queued.
- `onVectorServiceHealthy` (called by the supervisor on each healthy check)
  runs the queue once.
  - A text that is a fact again by then keeps its vector.
  - A refusal at that point queues it again.
  - One summary line is logged.
- The `forget_memory` report says `queued`, never `deleted`. So the tool
  still says the index was not updated yet, and its verifier still does not
  pass it as fully removed.

## 04 Verification

- `tests/vectorDeleteQueueTest.ts`: 12 checks, with a stand-in vector service
  and supervisor.
  - With the old code, 8 fail. With the fix, all 12 pass.
  - While writing it, two checks were corrected:
    - check 3 also counted the failing attempt's own requests; it now counts
      only requests sent later;
    - the summary check now matches the exact line ("removed 2 of 3 queued
      fact(s) … (1 kept: saved again)"); it is stricter than before.
- Existing tests still pass:
  - `memoryForgetTest` 16/16
  - `vectorStartupGateTest` 12/12
  - `vectorLogBudgetTest` 11/11
  - `vectorRebuildStoreTest` 3/3
  - `failedTaskMemoryTest` 5/5
- Typecheck clean. Full CI (Linux, `tests/runAll.ts --ci`): 289 passed,
  0 failed, 9 skipped (Windows, Redis or a live API). The new test is counted.
- Not yet tested on the owner's PC.

## 05 Limitations

- Only "still starting" refusals are queued. A service that crashed and
  refuses connections is reported as before.
- The queue is in memory. A removal queued when JARVIS is stopped before the
  service comes up is lost, as before.
- Removed facts already left in the index by earlier runs are not cleaned
  up.
