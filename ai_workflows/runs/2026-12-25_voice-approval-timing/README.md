# 2026-12-25: A spoken "approve" is not missed, and does not cancel

> **Protected files changed:** `security/approvalGate.ts`, `security/approvalRequest.ts`, `jarvis.ts`. **Approved by the
> owner** (2026-12-25, "approve start the 4,5,6").

## 02 Diagnosis

On the owner's PC (2026-12-24) JARVIS asked to save two facts and neither was saved.

1. The online voice failed twice, so the first question was heard 11 s after it was asked. The gate waits 10 s for speech
   to start, then starts the 20 s for the answer. They ended 8 s after the question did.
2. "Jarvis approved approved approved Jarvis approve" was heard as the second question began. A wake word while JARVIS is
   busy interrupts at once, before its words are known: the request was stopped and the approval cancelled. With "Jarvis"
   in the middle, the words were not read as an answer either.

## 03 Plan and change

1. `security/approvalGate.ts`: when the question is said after the answer time has begun, that time stops and starts
   again once the question has been said. At most 90 s after it was asked, as for other late speech.
2. `jarvis.ts`, `core/voiceApprovalListen.ts`: "Jarvis …" while JARVIS is still asking waits for its words, which follow
   at once. Approval words are left out, with a line in the log; any others interrupt, as before. "Jarvis" alone too.
3. `security/approvalRequest.ts`: "Jarvis" between the words of an answer is ignored.

Unchanged: an answer counts only after JARVIS has finished asking, no answer denies, and voice approves no higher risk.

## 05 Verification

| Check | Result |
|---|---|
| `tests/voiceApprovalTimingTest.ts` (new) | before the change 17 of 30 checks fail; after, 30 of 30 pass |
| Broken on purpose, in five ways | the test fails each time |
| Type check | clean |
| Full suite on Linux, together with the other open changes of this day | 349 pass, no unexpected failure (5 need Windows, Redis or a key, 1 is blocked without Windows) |
| The owner's PC | **not run yet** |

## Known limits

- The handlers in `jarvis.ts` run only inside the app; the test checks their source and the functions they call.
