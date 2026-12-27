# JARVIS does not hear its own reply

## 01 Issue

The owner's PC, 2026-12-27, 19:45 and 19:54: JARVIS said "I'm experiencing difficulty reaching my primary reasoning systems" and
took that sentence, together with the owner's next words, for one command ("… open my camera"). It answered "Done, sir. The result
is in the console."

## 02 Diagnosis

"Still working on it, sir" was playing when the request failed. The state went to IDLE, and the IDLE guard in `jarvis.ts` turned the
wake-word microphone on. The next reply followed in the same turn of speech, so no new "speaking started" came to pause it again.
The two "resume" lines in the log are this guard, called by the change to IDLE and by the reset after it.

## 03 Change (protected file, the exact line approved by the owner, 2026-12-27)

`jarvis.ts`: the IDLE guard turns the microphone on only when JARVIS is not speaking. When the speech ends, `speaking:end` turns it on, as
before; if that signal never comes, the speaking guard in `core/conversationBus.ts` ends the speech and gives the same signal.

## 05 Verification

| Check | Result |
|---|---|
| `tests/sttWakeOverlapTest.ts`, part 8 (new): runs the handler of `jarvis.ts` itself | failed before the change, passes now |
| Voice tests | 68 pass, 0 failed; 2 blocked (need a Python with pygame), 1 needs Redis and an AI service |
| The owner's PC | **not run yet** |
