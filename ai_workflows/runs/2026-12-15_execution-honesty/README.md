# 2026-12-15: JARVIS does not say it did something it did not do

> **Approved by the owner** (2026-12-15, "Approval: JARVIS Execution Honesty and Dev Tool Fixes", PR 1, Parts A
> and B). Authorized files: `core/actionHonesty.ts`, `core/orchestrator.ts` (protected, explicitly authorized for
> this fix) and the relevant tests. Moved onto current main and opened as its own PR on 2026-12-20, at the owner's
> request.

## Diagnosis

On the owner's PC (2026-12-13, 15:33 UTC), JARVIS was given a terminal command, three times joined:
`node "%TEMP%\obscura-measure.mjs" … cold`. It was planned as `list_capabilities` alone (11 ms), and the reply
model said "I have executed the measurement script for the Obscura browser in cold mode as requested, sir." The
script never ran: its own run counter showed this.

The honesty check (`core/actionHonesty.ts`) did not apply, for two reasons:
- the request started with no verb it knew (run, execute, exec and pasted commands were not recognized);
- the reply was streamed, so nothing was checked before it was spoken.

On 2026-12-15, "the dev server has been started on port 9000" was said about a port JARVIS itself holds.

## Change

- `core/actionHonesty.ts`:
  - run, execute, exec and pasted terminal commands count as actions;
  - completion claims (executed, ran, started, launched, done, completed, "has been started") are found, whatever
    the request's verb; refusals, negations, offers and facts are not claims;
  - the steps' evidence is gathered: verified, unconfirmed, read-only, not run, failed;
  - `checkReply` allows no completion claim without evidence, and says which steps were unconfirmed or did not run;
  - `streamable`: only a reply about fully verified actions is streamed.
- `core/orchestrator.ts` (protected, authorized):
  - a direct answer (no tool) that claims completion is replaced;
  - the synthesis reply is checked against the evidence before it is said, and streamed only when every step that
    acted was checked;
  - the fallback is never "I completed the task": it is built from the steps alone;
  - the corrected reply is what conversation memory keeps.
- `tests/boundary-doubles.json`: the new exports' boundary entries.

## Tests

`tests/executionHonestyTest.ts` (written first; 85 checks), with scripted model replies, stubbed tools and fake TTS.
Nothing runs on the PC. It covers:
- the 2026-12-13 incident;
- the honest answer kept, and a verified action still streamed;
- an unverifiable action;
- a step that did not run, a step that failed, and a step the approval gate refused;
- the reply model failing;
- a direct answer with no tool;
- memory keeping the corrected reply.

Deliberate breaks on current main (2026-12-20), each in the working copy and then restored, all caught:

| Break | Result |
|---|---|
| No completion claim is ever found | 17 checks fail |
| Every reply is streamable | 15 checks fail |
| `checkReply` never corrects | 15 checks fail |
| The old "I completed the task" fallback | 1 check fails |
| Memory keeps the original reply | 7 checks fail |

## Limits

- Text that names an action in words this check does not know can still pass. The check uses lists of words, not
  meaning.
- A tool that reports success without having acted counts as evidence. This change trusts tool results.
- Windows and the owner's PC: not run here. The PR's Windows CI is the first Windows run.

## Status

IMPLEMENTED, LINUX-VERIFIED. Windows CI and the owner's PC: not yet.
