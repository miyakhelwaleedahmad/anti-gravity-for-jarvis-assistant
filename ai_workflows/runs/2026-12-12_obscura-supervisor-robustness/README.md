# 2026-12-12: Obscura review issues 3, 4, 5, 6 and 8

> **Approved by the owner** (2026-12-12): all five fixes as recommended. No protected file changed; no package
> added; no limit changed (start 30 s, call 40 s, idle 5 min, 3 stops in 5 min).

The open issues from the PR #70 review (issues 1, 2 and 7 were fixed in PR #70).

| # | Before | Now |
|---|---|---|
| 3 | A start that failed (Obscura crashing at launch, or missing the start limit) did not count toward "3 stops in 5 minutes, then off". A broken Obscura cost up to 30 s on every request, up to three times with the task graph's retries. | A failed start counts. After the limit, JARVIS says Obscura is off for now, at once. Not counted: Obscura not set up (nothing started), or JARVIS stopping it itself during the start. |
| 4 | The process id was known only after the start-up handshake, so the exit backstop could not end an Obscura still starting when JARVIS closed. | Known right after the process starts (the SDK spawns it synchronously inside `connect()`). |
| 5 | After a call that never answered (40 s), the same, possibly stuck, Obscura was used again. | It is stopped; the next call starts a fresh one. The stop counts toward the limit, so a page that keeps hanging Obscura cannot loop. The call stays an unknown outcome, never repeated. After such a timeout a navigation no longer tries to read the page on the stopped Obscura. Obscura's own 30 s navigation deadline still gets its page check ("the page loaded"). |
| 6 | Any SDK error other than a timeout or a closed connection was reported as "failed" (did not happen). | Obscura's own JSON-RPC error answer, or an error the SDK raises before sending: failed. Anything else (an answer JARVIS cannot read, a write that failed part way): unknown outcome, not repeated. |
| 8 | An image too large to keep was dropped silently; a screenshot said "Obscura returned no image". | Said: "the screenshot was too large for JARVIS to keep (over 10 MiB), so nothing was saved". (Practically unreachable: a message that large closes the connection first.) |

## Change

- `control/obscura/obscuraSupervisor.ts`: issues 3–6 (`notePid`, failed starts and timeouts counted, restart
  after a timeout, `ProtocolError` / not-sent errors failed, the rest `unclear` with the unknown-outcome mark).
- `control/obscura/obscuraTools.ts`: `imagesDropped` and the note (issue 8); a navigation that timed out reports
  the timeout (issue 5).
- `core/tools/obscuraBrowserTools.ts`: the screenshot message (issue 8).
- `tests/fixtures/fakeObscuraMcp.mjs`: `exitAtStart`, `rpcerror:<code>`, `badresult`.

## Verification

- Before the change: 6 checks failed in `tests/obscuraSupervisorTest.ts`, 1 in `tests/obscuraToolsTest.ts`, 1 in
  `tests/obscuraRegistryTest.ts`. After: 57/57, 119/119 (one check added in review), 56/56.
- Deliberate breaks: 9 of 9 caught.
- `tests/obscuraToolsTest.ts` makes Obscura crash, time out and overflow on purpose; with timeouts now counted it
  reached the stop limit, so its own limit is raised to 10 (the limit itself is tested in the supervisor test).
- Full Linux suite: see the PR.

## Not verified

- Not run on the owner's PC with the real Obscura.

**Status:** IMPLEMENTED, LINUX-VERIFIED (no separate review)
