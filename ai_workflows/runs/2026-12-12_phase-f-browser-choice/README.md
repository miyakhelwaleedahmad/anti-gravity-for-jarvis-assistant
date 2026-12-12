# 2026-12-12: Phase F: automatic browser choice with Obscura

> **Approved by the owner** (2026-12-12): all seven Phase F decisions as recommended, with ten conditions:
> everyday Chrome and JARVIS Chrome preserved; explicit words win; follow-ups stay in the task's browser; with
> Obscura as the default a page that needs a window opens in the everyday Chrome and JARVIS says so; nothing of
> Chrome's copied into Obscura; what Obscura read kept apart from what Chrome shows, never called identical;
> background research agents still blocked; no protected files, no new packages; tests first; nothing committed,
> pushed or merged without approval.

## What changes for the owner

- **"Set Obscura as default browser"** works when `JARVIS_OBSCURA_PATH` is set; otherwise nothing changes and JARVIS
  says why. "Which browser is my default?" says what Obscura can do (public pages, no sign-ins) and cannot (no
  window).
- **"… in Obscura"** names it, like "… in my Chrome" and "… in JARVIS Chrome". Words always win over the default
  and the task's browser.
- **Follow-ups stay in Obscura** after an Obscura call ("now read the links"), without saying "Obscura" again.
- **Obscura's tools are offered automatically** when Obscura is the browser of the request (named, the task's, or
  the default) and the request is about a page or site.
- **Search results on screen in the everyday Chrome:** "show me GitHub results for X", "search X on YouTube" and
  the other sites JARVIS knows open the results page in the owner's own Chrome. Before, with the everyday Chrome
  as default, these were refused. Obscura then reads the same address separately, and JARVIS says what Obscura
  saw, that it was read without the owner's sign-in, and that the Chrome window may show different results.
- **With Obscura as the default**, such a page opens in the everyday Chrome and the reply starts "Obscura has no
  window, so I opened …". "Open YouTube" (open_app) likewise: "Obscura has no window, so I used your everyday
  Chrome. I started youtube, sir, …", only after a launch that worked.
- **"Play X on YouTube"** in the everyday Chrome opens the results and says JARVIS can't pick or play a video
  there.

## Change

| File | Change |
|---|---|
| `core/browserChoice.ts` | `obscura` as a third browser: named, default, task's browser (`noteObscuraTask`, `currentTaskBrowser`); a page `open_app` shows while Obscura is the default counts as the everyday Chrome; a new default starts a new task; `screenBrowser()`; `OBSCURA_BROWSER_LIMIT` for JARVIS-Chrome-only tools. |
| `core/tools/browserSettingsTool.ts` | `obscura` for `set`, only when Obscura is set up; honest status; a deliberate refusal is no longer reported as a failed check. |
| `core/planningToolSelection.ts` | Obscura's tools when Obscura is the request's browser, without JARVIS Chrome's page tools; `site_search` for "show / open GitHub … search / results". |
| `control/everydayChrome.ts` (new) | Shows a JARVIS-built address in the everyday Chrome: https only, the hosts JARVIS builds addresses for, no user name, password or port; Chrome's program with the address only. |
| `core/everydaySearch.ts` (new) | Shows the results, then reads them with Obscura (address only, 14 s limit inside the sandbox's 20 s budget); names the first GitHub repositories / YouTube videos; the reply. |
| `core/tools/youtubeTools.ts` | `site_search` and `youtube_search` use it when the request's browser is not JARVIS Chrome; agents and JARVIS Chrome requests keep the old path; every result carries its reply. |
| `core/toolNameLists.ts` | `site_search`, `youtube_search` reply from their own result (no reply model merges the two result sets). |
| `core/replyText.ts` | `desktopReply` returns the Phase F sentence. |
| `core/tools/obscuraBrowserTools.ts` | An Obscura call in a request makes Obscura the task's browser. |
| `core/orchestrator.ts` (**protected, owner-approved 2026-12-12**) | Its two open_app replies (the fast route and the AI-planned route) start with the notice from `openAppWindowNotice` when there is one. |
| `core/browserChoice.ts` (window notice) | `openAppWindowNotice(success, output)`: once per open_app, only when it sent the page to the everyday Chrome because Obscura was the browser and the launch worked (not a dry run, not JARVIS Chrome); always cleared. |
| `control/youtubeControl.ts` | `youtube_play` passes the browser limit through as it is (was wrapped in "debugging port is not reachable", so JARVIS said "unexpected error"; Phase B gap). |
| `tests/browserChoicePhaseFTest.ts` (new), `tests/fixtures/fakeObscuraMcp.mjs` (`links`) | 80 checks. |
| `tests/obscuraWindowNoticeTest.ts` (new) | 25 checks: both routes; launches that worked and failed; everyday Chrome and JARVIS Chrome as the default or named; not before the launch; never left over. |
| `tests/defaultBrowserTest.ts` | Its example of a JARVIS-Chrome-only tool was "search … on YouTube", which Phase F changes on purpose; now "pause the video" (still JARVIS-Chrome-only). Same check. |

One protected file changed, with the owner's approval: `core/orchestrator.ts` (the open_app replies). No package
added.

## Verification

- `tests/browserChoicePhaseFTest.ts`: 48 of 69 checks failed before the change; 80 of 80 pass after (checks added
  during review: the read-back limit, "jarvis's chrome", "pause the video").
- Deliberate breaks: 23 of 23 caught (each guarantee broken in turn, the file restored after).
- `tests/obscuraWindowNoticeTest.ts`: 7 of 19 checks failed before the window-notice change; 25 of 25 pass after;
  7 of 7 deliberate breaks caught (including the notice spoken before the launch's outcome).
- Full Linux suite and Windows CI: see the PR.

## Not verified / limits

- Not run on the owner's PC: nothing here has opened a real Chrome window or read a real page with the real
  Obscura through this path.
- **"Open YouTube" in a plan with other steps** (for example "open YouTube and tell me the time"): the reply is
  written by the reply model from the tool results, so the window notice is not added there; only the fast route
  and a plan with open_app alone say it.
- GitHub's and YouTube's results pages rely on scripts; Obscura v0.2.9 may not run them in time, and then JARVIS
  says it found no results it could name, or that it could not read them within 14 s.
- Result names come from the page (GitHub repository names, YouTube titles) and are spoken as they are, as the
  JARVIS Chrome YouTube path already does; the full link text goes back marked untrusted.
- The task's browser lasts for the run until another page is shown or the default changes (Phase B design).

**Status:** IMPLEMENTED, LINUX-VERIFIED (no separate review)
