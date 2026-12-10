# 2026-12-10: "port 8000 answers 401" and "One of my tools failed"

> **Approved by the owner** (2026-12-10): "fix the small issues as a separate pr".
> No protected file changed (`perception/devProbe.ts`, `core/reflectionEngine.ts`,
> a new test). Found in the owner's PC log while checking #62 and #63.

## What the owner heard

1. "What is running" (about 40 s after start): *"One local server is running,
   sir: port 8000 answers 401."* Port 8000 is JARVIS's own vector memory. It
   answers `/` with 401 because every route except `/liveness` needs JARVIS's
   token.
2. "What is running inside the Chrome": *"One of my tools failed, sir."* The
   log had the reason: JARVIS's own Chrome was not running.

## Root cause

1. `scanDevPorts()` counted every open port in `JARVIS_DEV_PORTS` (default
   includes 8000) as a development server, and `describeServers()` said each
   one as "port N answers <status>".
2. `buildFailureVoiceMessage()` adds the tool's reason only when it is at most
   120 characters. The Chrome reason is about 350 (address, port, setting
   name, path to chrome.exe), so only the general sentence was said.

## Change

- `perception/devProbe.ts`: on port 8000 (`JARVIS_VECTOR_PORT`, the address
  `memory/memoryManager.ts` and `memory/vectorMemorySupervisor.ts` use), the
  scan first asks the open `/liveness`. Only an answer shaped like the vector
  service's (`200`, JSON, `status: "alive"`, a `model_state`) marks the port as
  JARVIS's own memory service. That port is not counted or listed as a
  development server; the reply ends "Port 8000 is my own memory service."
  Anything else on port 8000 is reported as before.
- `core/reflectionEngine.ts`: a failure whose reason is "JARVIS's own Chrome is
  not running" is said as "My own Chrome is not running, sir, so I couldn't do
  that. I only see the Chrome I open myself, not your everyday one." No
  address, port, path or setting name is spoken. Short reasons are said as
  before.

Not changed: `core/orchestrator.ts` and `core/deterministicRoutes.ts`
(protected), the replies of every other case, `reply-golden.json`.

Found, not changed: the diagnosis reply ("why is my app not working",
`core/diagnosis.ts`) scans the same ports and can list "port 8000 answers 401"
as healthy. A one-line filter fixes it, but no test can reach it without
binding port 8000, so it was left out.

## Verification (Linux)

| `tests/ownServiceAndChromeReplyTest.ts` (new) | Result |
|---|---|
| Before the change | 7 passed, 7 failed |
| After | 14 passed, 0 failed |

Covered: the vector service alone; next to a development server; another
program answering 401; something else on the vector port with no `/liveness`;
a single-page app answering `/liveness` with its page; an API with its own
`/liveness` JSON; the Chrome reply (no port, path or setting spoken); a short
reason still said.

Deliberate breaks, each caught: the port alone identifies JARVIS's memory;
the `/liveness` shape check removed; a non-JSON 200 accepted; JARVIS's
service still counted as a server; the Chrome reason dropped again.

Related tests unchanged and passing, among them replyGoldenTest 32,
systemObservationTest 34, diagnosisRulesTest 18, errorRecoveryTest 18,
taskFailureHonestyTest 45, credentialRefusalLl4Test 12, lateOutcomeB4Test 51.
Typecheck clean. Full suite: 318 passed, 0 failed, 2 blocked (no pygame here), 9 skipped.

Not checked on the PC: ask "what is running" while vector memory runs, and
"what is running inside Chrome" while JARVIS's own Chrome is closed.
