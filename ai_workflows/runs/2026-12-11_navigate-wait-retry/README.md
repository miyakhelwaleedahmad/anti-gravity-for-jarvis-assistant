# 2026-12-11: "Open YouTube in JARVIS Chrome" opened YouTube, then said Chrome was not running

> **Approved by the owner** (2026-12-11): "Proceed with the proposed fix on
> the new branch `claude/navigate-wait-retry`." No protected file changed; no
> new dependency.

## What the owner saw (PC log, 2026-12-11)

`browser_navigate` started JARVIS's Chrome ("answers on 127.0.0.1:50972"),
YouTube opened in it, and about 15 seconds later the step failed with
"Chrome is not reachable for JARVIS on 127.0.0.1:50972: JARVIS's own Chrome is
not running". JARVIS says that as "My own Chrome is not running, sir, so I
couldn't do that."

## Root cause

After a change is sent (open an address, click, Enter, new tab, close a tab),
JARVIS reads Chrome's tab list (`GET /json/list`) while it waits for the
result. One read that failed at the connection (`CdpUnavailableError`) was not
caught, so it ended the whole action as "not running", although Chrome had
answered seconds before and the change had been made.

Why that one read failed on the PC is not known: the network error was not
recorded. 632 reads against a real Chromium here, at different speeds, all
succeeded.

## Change

- `control/browserAgent.ts`: `readTabs()` reads the tab list again, up to 3
  more times 250 ms apart, when the connection fails. Only this read is
  repeated; nothing sent to the page is. A read Chrome took but did not answer
  in time keeps its own reply and is not repeated. When the reads keep failing
  after a change was sent, the error says JARVIS lost contact with its Chrome,
  what it asked for, the network error, and what may have happened, with the
  unknown-outcome mark (`core/outcomeUnknown.ts`), so nothing retries it.
  Before any change, the reply is the one it was. Used by navigate, the click
  and Enter watch, new tab, and tab close.
- `perception/cdpClient.ts`: `CdpUnavailableError` keeps the network error
  under "fetch failed" (`networkErrorOf()`); each retry logs it.
- `core/reflectionEngine.ts`: the lost-contact outcome is said as "I lost
  contact with my Chrome during "…", sir, so I can't tell whether it worked;
  the page may have opened. Please check before asking me to try again."
- `tests/runAll.ts`: the new test needs Chromium (host-dependent list).

## Verification (Linux)

`tests/navigateWaitRetryTest.ts` (new, real headless Chromium; tab-list reads
fail on purpose only after the navigation or mouse release was sent):

| | Result |
|---|---|
| Before the change | 12 passed, 14 failed; the spoken reply was "My own Chrome is not running, sir…" with the page open, as on the PC |
| After | 30 passed, 0 failed |

Covered: temporary failures (navigate, click: done, checked, sent once);
persistent failures (navigate, click: lost contact, may have happened,
network error, given up in under 1 s, sent once, page really open); failure
before anything was sent (unchanged reply, nothing sent); a timed-out read
(not repeated, own reply); a long address (what may have happened is still said).

Deliberate breaks, each caught: no retry; retry of every error; unbounded
retry; lost contact said as a plain failure; no unknown-outcome mark;
navigate without its change; click watch without retry; network error not
recorded; reflection reply removed.

Related tests (19 that import the changed files): all pass. Full suite: 322
passed, 0 failed, 2 blocked (no pygame here), 9 skipped. Typecheck clean.
After the full suite, the spoken-reply pattern in `core/reflectionEngine.ts`
was anchored on its fixed wording (an address may contain ";"); the new test
(30/0, with ";" in the long address), the nine breaks and the eight tests that
check spoken replies were run again: all pass.

The network error is now at the end of the reply, so a long one is cut
before what may have happened. No test fails if this order is reversed: with a
short error like "read ECONNRESET" the reply fits either way.

## Known limits

- **The underlying connection failure is not yet identified.** Why the read
  failed on the PC is unknown; it could not be reproduced here. The next time it
  happens, the log line `[BrowserAgent] Reading Chrome's tab list failed (…)`
  names the network error.
- Only the tab-list reads are retried. A failed connection on the page's own
  DevTools socket (the navigation or click itself) is unchanged.
- The fast "close … tab" route (`control_browser`) uses another path and is
  unchanged.

## Not checked on the PC

"Open YouTube in JARVIS Chrome": YouTube opens and JARVIS says it opened; if a
read fails, the log shows the retry line with the network error.
