# 2026-11-30 — deep_search's fallback web_search got no query

> Owner request 2026-11-30: "okay move to next problem and do it step by
> step". Short-form record, filled in stage by stage. Protected file:
> `core/toolRegistryV2.ts`; the owner's request is the approval, and the
> diagnosis and plan are written here before the change.

## 01 Intake

Open item from `2026-11-29_fallback-missing-args/` (07 Closure):
"`deep_search` (`topic`) → `web_search` (`query`) is fixed by the same rule
(its fallback is now skipped instead of failing); a `topic`→`query` mapping
that would let web_search actually help is a possible later change, not made."

## 02 Diagnosis

- `skills/search/description.json`: `deep_search` takes `topic` and names
  `web_search` (which needs `query`) as its fallback.
- `core/toolRegistryV2.ts` `execute()`: each fallback runs with the primary's
  arguments; since 2026-11-29 a fallback missing a required argument is left
  out. So when deep_search fails, web_search is never tried, though the topic
  is exactly a search query.
- `get_weather` → `web_search` is deliberately left without a mapping: a
  place name alone is a poor web query, and the place-not-found error is the
  honest answer (2026-11-29).

## 02b Reproduction

`tests/deepSearchFallbackTest.ts`, written before the change.

## 03 Patch plan

- A skill's `description.json` may name how a fallback gets an argument:
  `"fallbackArgs": { "web_search": { "query": "topic" } }` (fallback argument
  ← primary argument). `core/skillLoader.ts` passes it on; the registry gives
  each fallback the primary's arguments plus the mapped ones (an argument the
  call already has is not overwritten), and uses those for the argument
  check, the risk check (SEC-09) and the run.
- Only `deep_search` gets a mapping.

## 04 Implementation

- `core/toolRegistryV2.ts`: `AgentTool.fallbackArgs`; `argsForFallback()`
  gives a fallback the primary's arguments plus the mapped ones (an argument
  already given is kept); the chain's risk and argument checks and the
  fallback's run, retry decision and history use those arguments.
- `core/skillLoader.ts`: passes `fallbackArgs` from `description.json`.
- `skills/search/description.json`: `"fallbackArgs": { "web_search": { "query": "topic" } }`.
- `skills/trusted-skills.json`: the search skill's fingerprint updated with
  `npx tsx scripts/trustSkills.ts search` (SEC-16). The loader refused the
  changed description.json until then; the only change is the line above, and
  `skills/search/skill.ts` is unchanged. Recorded here for the owner's review.
- `tests/deepSearchFallbackTest.ts` added (found by `tests/runAll.ts`).

## 05 Verification

| Step | Result |
|---|---|
| Fail-before | 2 passed, 3 failed (web_search never ran) |
| Pass-after | 5 passed, 0 failed |
| Related tests | fallbackArgsTest 9/9, fallbackPolicyTest 14/14, fallbackToolStrategyTest 8/8, skillTrustTest 10/10, skillLoadOrderTest 3/3, toolRegistryMetadataTest 36/36, securityBypassTest 54/54, weatherReplyTest 9/9 |
| Typecheck | clean |
| Full CI (Linux) | 275 passed, 0 failed, 9 skipped |

## 07 Closure

Status: implemented and Linux-verified. 05b review: no separate review session.
