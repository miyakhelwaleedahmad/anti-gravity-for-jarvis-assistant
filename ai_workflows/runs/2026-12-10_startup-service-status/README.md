# 2026-12-10 — "Redis and the voice services are offline" said while they were up

> **Approved by the owner** (2026-12-10): "Fix Problems 1 and 2 in separate PRs."
> No protected file changed (`perception/systemStateObserver.ts`,
> `perception/jarvisServiceState.ts`, `.env.example`, a new test).

## Root cause

- On the owner's PC, asked 18 s and 26 s after start, JARVIS said Redis,
  vector memory and the voice services were offline or disconnected. The
  dashboard showed them up.
- `get_system_state` answers from the observer's snapshot. Its service check
  ran once 0.5 s after start (before Redis connected and before any voice
  service was READY) and then every `JARVIS_SERVICES_POLL_MS` (60 s on the
  owner's PC). The snapshot had no time, so Gemini read it as current.
- Vector memory was checked with `/stats` (answers 200 while the model loads)
  and, with no answer, called "offline" while it was starting.

## Change

- During the first `JARVIS_SERVICES_STARTUP_WINDOW_MS` (60 s) the services are
  also checked every `JARVIS_SERVICES_STARTUP_POLL_MS` (5 s); then only the
  normal interval. The timer is cleared on stop.
- The snapshot's `jarvisServices` carries `checkedAt`, and `getState()` adds
  `ageSeconds`.
- Vector memory is read from `/liveness`: ready = online, loading = loading,
  failed or no answer = offline (`vectorStatusFrom()`).
- The observer takes an optional stand-in probe (tests only).

## Verification (Linux)

| `tests/serviceStatusFreshnessTest.ts` | Result |
|---|---|
| Before the change | 2 passed, 4 failed |
| After | 10 passed, 0 failed |

Deliberate breaks, each caught: no start-up checks; no check time; loading
read as offline; start-up checks never stopping. `systemStateSmokeTest`,
`systemStateRouteTest`, `windowsFirstPollDelayTest` unchanged and passing;
typecheck clean. Not checked on the PC: ask "what is running" within the
first minute after start.
