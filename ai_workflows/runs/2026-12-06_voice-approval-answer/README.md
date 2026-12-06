# 2026-12-06 — Approving by voice works through the microphone

> **Seen on the owner's PC (2026-12-05 and 2026-12-06)** while testing the
> memory fixes. JARVIS asked "Sir, I need your approval to keep in long-term
> memory…":
>
> - "approved" was said three times, heard by the wake-word listener, and
>   dropped. The request timed out ("Approval timeout - action DENIED by
>   default").
> - The day before, "approved Jarvis" interrupted the task and cancelled the
>   approval.
>
> **Owner's choice:** "Yes, both files" (`jarvis.ts`,
> `security/approvalGate.ts`, both protected). `voice/wakeWords.py` was not
> changed.

## 01 The problem

- **Speech without "Jarvis".** The wake-word listener forwards speech
  without "Jarvis" only inside a follow-up window. `jarvis.ts` opened that
  window only when JARVIS became idle. While a request waits for approval,
  JARVIS is EXECUTING, so "approve" never reached the approval gate.
- **Speech with "Jarvis".** In `jarvis.ts`, any wake word while JARVIS is
  busy (PLANNING … REPAIRING, or speaking) is an interruption. It stops the
  task, and the waiting approval with it. "approved Jarvis" was heard as the
  wake word alone, because wakeWords.py keeps only what follows "Jarvis".
- **Why the tests missed it.** `tests/voiceApprovalTest.ts` feeds answers
  straight to the gate (`offerVoiceAnswer`), so the step between the
  microphone and the gate was never tested.

## 02 The fix

- **`security/approvalGate.ts` (protected).**
  - `onVoiceAnswerWindow(fn)`: told when JARVIS has finished asking aloud and
    the answer time starts.
  - `voiceAnswerWindow()`: the open window, if any. It is undefined while
    JARVIS is still asking and after the answer.
- **`core/voiceApprovalListen.ts` (new).**
  - `answerListenSeconds()`: the rest of the answer window, rounded up.
  - `wakeWordDuringApproval()`: within the window a wake word starts the
    answer and does not interrupt.
- **`jarvis.ts` (protected).**
  - When the window opens, the wake-word listener gets `context_active` for
    the rest of the answer time. It then forwards "approve", "yes" or "no"
    without "Jarvis". The `stt_result` handler already offers every phrase to
    the gate first.
  - In the `wake_word` handler, before the interruption code: within the
    window, "Jarvis, approve" sends the words to the gate, and "Jarvis" alone
    makes STT listen for the answer.
- **Unchanged.** The typed answer is as before. Outside a window, a wake
  word still interrupts. The gate still decides what counts as an answer:
  its echo tail, and that level 4 cannot be approved by voice.

## 03 Verification (Linux)

- **`tests/voiceApprovalListenTest.ts` (new, 14 checks).** It runs against
  the real gate, with a stand-in speaker.
  - Before the fix it did not run: the module and the gate methods did not
    exist. After it, all 14 pass.
  - It covers:
    - no window while JARVIS asks;
    - the window announced when it has asked;
    - `context_active` for about 20 s;
    - a wake word in the window starting the answer, both with words and
      alone;
    - "approve" approving;
    - no window after the answer, and the wake word interrupting again;
    - the seconds arithmetic;
    - `jarvis.ts` calling both, in the right order.
- **Deliberate bug.** With the window not announced, 3 checks fail.
- **Existing tests pass unchanged:**
  - `voiceApprovalTest` 35
  - `approvalPathsTest` 7
  - `interruptGatingTest`
  - `bargeInEchoTest`
  - `listeningRecoveryTest` 17
  - `voiceQueueAntiDeadlockTest`
  - `saveRelationConfirmTest` 19
  - `saveRelationAskOnceTest` 3
- `tests/boundary-doubles.json`: the new test's speaker stand-in is listed
  with its reason. The first full CI run failed `boundaryDoublesTest`
  because it was not listed.
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 301 passed, 0 failed, 9 skipped
  (the usual 9).

## 04 What is left

- **"approve, Jarvis",** with the answer before the wake word, is still the
  wake word alone, so STT then listens for the answer. Changing that needs
  `voice/wakeWords.py`.
- **The owner's PC** (not yet tested). Ask JARVIS to remember something.
  When it asks for approval, wait until it has finished speaking, then say
  "approve". The log should show
  `[JARVIS] Listening 20s for the answer to the approval`, then
  `Approved by user.`
