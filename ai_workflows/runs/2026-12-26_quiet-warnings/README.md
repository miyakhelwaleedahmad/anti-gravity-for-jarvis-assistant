# 2026-12-26: JARVIS's own warnings do not disturb

> **Protected file changed:** `self_healing/selfHealingManager.ts`. **Approved by the owner** (2026-12-26, "Approve both").
> Phase 1.6 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

1. A critical warning was spoken at once, also into the middle of a reply.
2. The rule against repeating compared the text with its numbers: "Event loop lag 1234ms" and "… 1250ms" were two
   warnings, so a busy PC could hear one every 30 s.
3. A voice service that was switched off was announced twice in different words, by the alert and by the self-healing
   manager. The same when JARVIS announced a recovery.

## 03 Change

1. `alertManager.announce()`: what the owner did not ask for is spoken when JARVIS is quiet, one after the other. What has
   waited more than five minutes is not spoken. The window and the log get it at once, as before.
2. Numbers do not make a new warning. The same text is spoken at most once an hour; it is still shown every five minutes
   while it lasts.
3. The self-healing manager uses `announce()`, and its alert for the same event is only shown.

Unchanged: what is restarted and when, `JARVIS_VOICE_ALERT_LEVEL`, and the 30 s between two warnings.

`tests/alertVoiceTest.ts` used changing numbers to get past the rule against repeating; it now resets that rule itself.

## 05 Verification

| Check | Result |
|---|---|
| `tests/quietWarningsTest.ts` (new) | before the change 10 of 17 checks fail; after, all pass |
| 20 related tests: alerts, self-healing, restarts, speech, window | pass on Linux |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- Goals, agents and repairs still speak through their own waiting for quiet. Phase 6 joins them in one gate, with quiet
  hours and a daily limit.
