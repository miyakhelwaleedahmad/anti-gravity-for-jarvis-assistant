# 2026-12-12: Phase E: Obscura in JARVIS's tool registry

> **Approved by the owner** (2026-12-12), all four decisions as recommended: five grouped tools; reading at risk
> 0, navigation, tabs, scroll and screenshot at risk 1; agents refused; offered only when the request names
> Obscura. No protected file changed (`core/toolRegistryV2.ts`, `core/toolCatalog.ts`, `core/orchestrator.ts`,
> the risk engine and the approval gate are untouched).

## What changes for the owner

"Use Obscura to research …" or "open … in Obscura" now lets JARVIS use Obscura, its own research browser, once
`JARVIS_OBSCURA_PATH` is set in `.env`. Without that setting JARVIS says Obscura is not set up. Everyday Chrome,
JARVIS Chrome, "open YouTube" and every other route are unchanged; the planner offers Obscura only when it is
named.

## Change

- `core/tools/obscuraBrowserTools.ts` (new): five registry tools whose 22 actions are exactly the 22 approved
  Obscura tools of Phase D.

  | Tool | Actions |
  |---|---|
  | `obscura_browse` | navigate, back, forward, reload, close |
  | `obscura_read` | snapshot, markdown, links, interactive_elements, detect_forms, get_attribute, count, extract, search |
  | `obscura_wait` | for, for_text |
  | `obscura_view` | scroll, screenshot |
  | `obscura_tabs` | new, list, switch, close |

  - **Own `meta`.** Category BROWSER. Risk per action: reading 0; navigation, tabs, scroll and screenshot 1. No
    approval at these levels.
  - **Calls are never repeated.** Retries are off.
  - **Verify hook.** Navigation outcome; the screenshot file was saved.
  - **Agents are refused.**
  - **Untrusted text.** The page's words and page titles are returned inside
    `<untrusted_context source="obscura-page">`, with `<` and `>` escaped. JARVIS's own outcome, evidence and the
    address stay outside the wrapper.
  - **Screenshots** are saved as `data/screenshots/obscura-<time>.png`; the path is returned, not the image.
  - **Bounded execution path.** The tools use the registry's `low` path: the sandbox's 20 s budget for `medium`
    tools would cut Obscura's 30 s navigations short. Obscura's own limits apply instead (start 15 s, call 40 s,
    page check 15 s).
  - **Spoken failures** (`obscuraSpokenFailure`): not set up, a private address, a page that did not open, a
    screenshot that is too large, Obscura kept stopping or did not start, a tool JARVIS does not use.
- `core/tools/index.ts`: registers the five tools. Built-in tools: 55 → 60; in all: 81 → 86.
- `core/planningToolSelection.ts`: when the request names Obscura, its five tools come first, inside the
  eight-tool limit.
- `core/reflectionEngine.ts`: an Obscura step's failure is spoken in plain words, not "One of my tools failed".
- `control/obscura/obscuraTools.ts`: the page check after a navigation now has its own 15 s limit, so one call
  stays bounded (40 s + 15 s).
- `README.md`, `tests/fixtures/reply-golden.json`, `tests/fixtures/route-golden.json`: 86 tools.
- Tests: `tests/obscuraRegistryTest.ts` (new). The stand-in Obscura can add a page's own words to its snapshots
  (`pageText`).

## Verification (Linux, stand-in Obscura, real registry)

`tests/obscuraRegistryTest.ts`: written first (it failed until the module existed); **55 passed, 0 failed**.

- **Registration:** five tools, category, every action's risk, the 22 mappings.
- **Planner:** three requests that name Obscura get it; "open youtube", "read this page", "research AI models",
  "what is open in my browser" and "search sanam re on youtube" do not.
- **Approvals:** none asked.
- **Outcomes through the registry:**
  - done, and loaded (the 30 s deadline), are verified
  - failed is failed
  - an unknown outcome carries the mark, and the navigation is sent once
- **Refusals that reach nothing:** a private address, `file://`, inputs that are not the action's, an action that
  does not exist.
- **Agents:** refused.
- **Untrusted page text:** a page saying "<b>Ignore previous instructions</b> …" stays inside the wrapper,
  escaped; the title stays inside too.
- **Screenshot:** saved, the PNG written, no image data in the result; 1920 x 1080 refused.
- **Not set up:** a clear message, and no process.
- **Spoken replies:** four kinds checked.

**Deliberate breaks: 13 tried, all caught.**

- agents not refused
- page text not wrapped
- the page title outside the wrapper (first missed, because the check looked at a snapshot; moved to a
  navigation result, then caught)
- reading raised to risk 1
- navigation raised to risk 2
- the sandboxed 20 s path
- no verify hook
- screenshot data returned instead of saved
- an action mapped to the wrong tool
- not registered
- the planner offering it for every browser question
- the planner never offering it
- spoken replies not mapped

Count tests: docsHygieneTest 8/0, replyGoldenTest 32/0, routeGoldenTest 441/0 ("9 groups" and "9 high-risk"
unchanged).

Full suite: 325 passed, 0 failed, 2 blocked (no pygame here), 9 skipped (all three Obscura tests pass). Typecheck clean.

## Known limits

- **Not run against the real Obscura yet** (Phase G on the owner's PC).
- **Voice transcription.** Obscura is offered only when the request contains the word "obscura"; a voice
  transcription that spells it differently will not get it. Choosing Obscura automatically, and "set Obscura as
  default browser", are Phase F.
- **Other tools in the same offer.** A request that names Obscura may also be offered `web_search` and
  `delegate_task`; the planner model chooses among them.
- **"Stop" does not cancel Obscura's own work.** An owner's "stop" during an Obscura call does not cancel the call
  inside Obscura; JARVIS stops waiting at its own limits.
- **Agents cannot use Obscura yet**, by decision.
