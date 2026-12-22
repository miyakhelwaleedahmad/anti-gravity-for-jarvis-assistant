# 2026-12-22: Tests keep to themselves, and blank settings mean their defaults

> **Approved by the owner** (2026-12-22, "Start small fixes"). No protected file and no product code is changed.

| # | Problem | Change |
|---|---|---|
| 1 | Tests used this host's Redis: on the owner's PC, JARVIS's live cache (seen 2026-12-21 with `executionHonestyTest`). Every one of seven tests tried did, with 79 writes and 184 deletes. | `tests/runAll.ts` points every test at no Redis, as in CI. Exceptions: `memoryCacheTest` (its Redis checks need a real one; its entries are kept apart by its data folder) and the two dashboard tests that report on it. |
| 2 | A copy of `.env.example` had empty lines for settings where empty is a value: `JARVIS_TOOL_STOP_GRACE_MS=` meant 0 ms, not 5000; an empty `JARVIS_FALLBACK_BASE_URL=` made JARVIS count a backup provider with no address as set up. | Those lines (and `JARVIS_FALLBACK_MODEL=`) are commented out, with the default and the reason. |
| 3 | `devServerOwnershipTest` takes 380 s on the owner's PC; the runner stopped it at 310 s. `devStopDeadlineTest` takes 101 s of 120 s. | Their limits are 950 s and 250 s, about 2.5 times the measured time, as for the other slow tests. |
| 4 | `startupGuardTest` stopped with a TypeError when a project was refused, instead of a failed check. | It says that the server program never ran. |

**What the shared Redis did:** no sign of harm was found. Facts are kept apart by data folder and messages by a random
session id, and JARVIS reads no cached embeddings today. Entries expire, except small counters (`vector:gen:…`).

**Not changed:** how the protected sandbox reads an empty `JARVIS_TOOL_STOP_GRACE_MS`. An `.env` copied earlier can still
hold the empty lines; the owner's does not hold `JARVIS_TOOL_STOP_GRACE_MS` (checked 2026-12-22).

## Tests

- `tests/hostSettingsTest.ts` (new): 1 and 2; all four checks failed before the change.
- 1 also measured with a stand-in on the Redis port: after the change six of those tests sent it no command.
