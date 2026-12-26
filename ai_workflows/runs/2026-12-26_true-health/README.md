# 2026-12-26: Health records say what really happened

> **Protected file changed:** `bridge/anthropicProvider.ts`. **Approved by the owner** (2026-12-26, "Approve fix 3").
> Phase 1.3 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.

## 02 Diagnosis

1. The health round every two minutes marked speech output healthy because the bridge's port was open, tools because
   some were registered, and saving memory because the database was loaded. Real failures were wiped out.
2. Only the Gemini/Groq client told the health ledger whether a model answered. Claude and the backup model did not, so
   "is the language model working?" could be answered from old or missing facts.
3. JARVIS asked the bridge's health page on port 9001 whether the bridge runs. That is another server, on a fixed port:
   it answers also when the voice programs cannot connect.
4. Vector memory that is not running was reported as "probe timed out": the reason of a failed `fetch()` is in its cause.

## 03 Change

1. These probes now mean "it is there" (`noteReachable`). Healthy is only what really worked. When something is restarted
   does not change.
2. Claude and the backup model report to the ledger. Who is not the main model is marked as the backup: when it answers for
   a failing main model, the language model is "degraded: the backup answers", and the main model's issue stays open.
   Declining a request and a cancelled request are not failures.
3. The bridge is asked itself. 4. The cause is read.

Files: `self_healing/{healthChecker,pipelineRegistry,pipelineWatchdog}.ts`, `monitoring/{healthLedger,healthManager}.ts`,
`core/issueStore.ts`, `bridge/openaiProvider.ts`, `perception/jarvisServiceState.ts`; `bridge/anthropicProvider.ts` (protected).

## 05 Verification

| Check | Result |
|---|---|
| `tests/trueHealthTest.ts` (new) | before the change 17 of 30 checks fail; after, all pass |
| 34 related tests: health, models, issues, repair, self-check, speech | pass on Linux |
| `dashboardHealthSystemTest` | not possible here: needs Windows, a model and Redis |
| Type check | clean |
| The owner's PC | **not run yet** |

## Known limits

- With Claude as the main model, Gemini or Groq still report as if they were the main one (`bridge/groqProvider.ts`,
  protected, not part of this approval).
- The language model's own probe lists the models; that it answers is still taken for healthy in the pipeline registry.
- Whisper is still credited with transcripts that the wake-word program made.
