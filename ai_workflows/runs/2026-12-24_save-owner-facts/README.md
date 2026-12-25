# 2026-12-24: What the owner says about himself or herself can be saved

> **Protected file changed:** `core/orchestrator.ts`. **Approved by the owner** (2026-12-24, "Approve this plan"), after
> the diagnosis and plan below.

## 02 Diagnosis

Two problems in the logs of the owner's PC of 2026-12-24.

1. "I love red", "I live in Lahore" and "my favourite colour is blue" were not saved. The planner is offered up to eight
   tools, chosen by words in the request, and `save_relation` only for "memory", "remember", "recall", "forget",
   "relation" or "preference". Without one, the model was offered `list_capabilities`, `web_search` and
   `get_system_info`, and answered that its memory tool was not available. The same happens to a short answer after
   JARVIS has asked for the missing word.
2. The model answered a cut-off sentence with "Tell me the object and I'll save it to memory right away." JARVIS said "I
   didn't change anything, sir. I only checked what is there." `claimsCompletion()` read "I'll save it" as a claim, and
   the replacement says something was checked even when no step ran.

## 03 Plan and change

1. `core/planningToolSelection.ts`: `save_relation` is offered as well, before the other tools, for a lasting fact the
   owner states ("I love red", "I'm allergic to nuts", "my name is Ali"), and for a short answer to JARVIS's own question
   about what to remember. Not for one thing at hand ("I love this song"), a request ("I want …") or a state of the
   moment ("I'm tired"). The tools offered before still are.
2. `core/orchestrator.ts`: passes the last lines of the conversation to that choice, or none when memory is not ready.
3. `core/actionHonesty.ts`: a promise that waits for something asked from the owner is not a claim. "I'll save it",
   "give me a second and I'll close it" and "I have saved it" still are. With no step at all, the replacement is "I
   haven't done anything yet, sir."

Offering a tool grants nothing: `save_relation` still asks the owner before it stores a fact.

## 05 Verification

| Check | Result |
|---|---|
| `tests/saveOwnerFactsTest.ts` (new; real tool choice, honesty check, orchestrator, `save_relation` and memory) | before the change 43 of 84 checks fail; after, with 8 more, 92 of 92 pass |
| Broken on purpose, in twelve ways | the test fails each time |
| Type check | clean |
| Full suite on Linux | 344 pass, no unexpected failure (5 need Windows, Redis or a key, 1 is blocked without Windows) |
| The owner's PC, with the real model | **not run yet** |

The first version took "Give me a second and I'll close the tab" for a promise that waits. Found with sentences outside
the test; the rule was made stricter and the sentences added.

The first full run failed in `modelRoleRoutingTest` and `requestScopeTest`: reading the conversation throws until
memory is ready. In those tests it gets ready while the request is planned, and the new line in `core/orchestrator.ts`
read it before that and stopped the request. It now goes on without the conversation, and the new test covers it. The
older read later in planning is not guarded and was left as it is.

## Known limits

- The model decides whether to call the tool: "I love red" may get only a friendly answer. "Remember that …" is surest.
- Facts are recognised by their wording, in English. Phone numbers and addresses are left out on purpose.
- Several facts in one sentence are asked about one by one.
