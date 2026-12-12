# 2026-12-11: Phase D: MCP client and Obscura supervisor

> **Approved by the owner** (2026-12-11): `@modelcontextprotocol/client` pinned at exactly 2.4.0, the legacy
> initialization handshake with protocol 2024-11-05, a 5-minute idle stop, the restricted allow-list (22
> tools; the proposal's "23" was a counting error, corrected before approval), JavaScript, cookies, storage and
> web_search unavailable, and the lifecycle, time-limit, crash, private-address and no-orphan tests. No
> protected file changed.

## What it is

The plumbing for Obscura, JARVIS's research browser (Phase C report: Obscura v0.2.9, 38 MCP tools, about 6 MB
idle and 39 MB after a Wikipedia page on the owner's PC). **Phase D registers no tool with JARVIS:** the
planner, risk engine, approvals and replies see Obscura from Phase E.

## Change

- `package.json`, `pnpm-lock.yaml`: `@modelcontextprotocol/client` **2.4.0** (exact). It adds
  `@modelcontextprotocol/core` 2.4.0, `zod` 4.6.7, `jose`, `eventsource`, `eventsource-parser` and
  `pkce-challenge`; `cross-spawn` and `@opentelemetry/api` were already installed. The lockfile entry of
  `@anthropic-ai/sdk` 0.131.0 (version unchanged) now records `zod` as its optional peer.
- `control/obscura/obscuraConfig.ts`: the only command, `<JARVIS_OBSCURA_PATH> mcp` (frozen); the path must
  exist and be named `obscura.exe` or `obscura`. Protocol 2024-11-05; time limits.
- `control/obscura/obscuraSupervisor.ts`: one Obscura process.
  - Starts on first use; legacy `initialize` offering only 2024-11-05, then `notifications/initialized`; no
    `server/discover`; another version is refused.
  - Start-up limit 15 s.
  - One call at a time.
  - Idle stop after 5 minutes: input closed first (Obscura ends on EOF), then the SDK's terminate and kill.
  - An `exit` handler ends any process still running when JARVIS exits.
  - A crash during a call, or a call JARVIS stops waiting for (40 s), is an unknown outcome, never sent again.
  - Three crashes in 5 minutes keep Obscura off.
  - Its error output is logged as `[Obscura] …`.
  - No `env` is passed: the SDK gives the child only its fixed list of safe variables, so JARVIS's keys and
    `OBSCURA_ALLOW_PRIVATE_NETWORK`, `OBSCURA_STORAGE_DIR`, `OBSCURA_WEB_SEARCH`, `KEENABLE_API_KEY` and
    `OBSCURA_MCP_TOKEN` never reach it.
- `control/obscura/obscuraTools.ts`: the 22 allowed tools (`obscura_…`), with the v0.2.9 schemas as written.
  - Disabled, 7 of the 38 standard tools: JavaScript (2), cookies and storage (5).
  - Deferred to Phase E, 9 of the 38: click, fill, type, press key, select option, fill form, network and
    console logs, PDF.
  - **The count:** 22 available + 7 disabled + 9 deferred = the **38 standard tools** Obscura v0.2.9 lists (the
    render build, as on the owner's PC).
  - **`web_search` is Obscura's optional 39th tool**, not one of the 38. Obscura lists it only when started
    with `OBSCURA_WEB_SEARCH=keenable` (it sends queries to api.keenable.ai). JARVIS never gives Obscura that
    variable or `KEENABLE_API_KEY`, and the adapter refuses the name in any case, so it is also disabled.
  - A tool is used only when Obscura lists it with the same schema (compared with sorted keys).
  - Inputs checked: types, required fields, enums, ranges, JARVIS's limits, no unknown fields.
  - http(s) addresses only; private and local addresses refused, including IPv4 written as IPv6 and a trailing
    dot; a page that ends on one is closed.
  - Navigation outcome (Phase C finding F1): done; "navigation exceeded …ms deadline" with the requested page
    shown is **loaded**; without it, **failed**; the page unreadable, or no answer, is **unknown**. A
    navigation is never sent twice.
  - Text over 50,000 characters is cut, and says so.
- `.env.example`: a commented `JARVIS_OBSCURA_PATH` line.
- Tests: `tests/obscuraSupervisorTest.ts`, `tests/obscuraToolsTest.ts`, the stand-in
  `tests/fixtures/fakeObscuraMcp.mjs`, and `tests/fixtures/obscura-v0.2.9-tools.json` (the 38 tools from
  Obscura's v0.2.9 source, the same names and order as listed on the owner's PC).

## Verification (Linux)

| Test | Result |
|---|---|
| `tests/obscuraSupervisorTest.ts` (new) | 39 passed, 0 failed |
| `tests/obscuraToolsTest.ts` (new) | 97 passed, 0 failed |

Both were written first and failed until the modules existed.

**Deliberate breaks: 24 tried, 23 caught.**

- Caught:
  - another protocol version offered; a command other than `mcp`; no program-name check
  - JARVIS's whole environment passed; no start-up limit; no idle stop; no exit backstop
  - no crash limit; a crash reported as a plain failure; no call time limit (the tests hang)
  - calls not one at a time; error output not logged
  - a disabled tool allowed; Obscura's raw names accepted; schema drift not checked
  - unknown inputs allowed; JARVIS's limits ignored; private addresses allowed
  - a page that ends on a private address kept; a 30 s deadline treated as a failure
  - JARVIS's own time-out treated as a failure; a navigation sent again; long text not cut
- **Not caught: removing JARVIS's own final kill after closing.** The SDK's close already terminates and then
  force-kills the process, so that step is a backup no test can see. It is kept.

Full suite: 324 passed, 0 failed, 2 blocked (no pygame here), 9 skipped. Typecheck clean.

## Known limits

- **Not run against the real Obscura yet**: all tests use the stand-in. The real program on the PC is Phase G
  (or a manual run).
- The navigation check reads Obscura's snapshot text format (`URL: …`, `Title: …`), seen on the PC in Phase C.
  A different format would make outcomes "unknown", never wrongly "done".
- `waitUntil: "domcontentloaded"` is allowed but was not tested on the PC.
- Host names that resolve to private addresses are not checked by JARVIS; Obscura's own network guard blocks
  them (Phase C).
- Owner's PC Node.js version (`node -v`, must be 20 or later): not yet reported.
