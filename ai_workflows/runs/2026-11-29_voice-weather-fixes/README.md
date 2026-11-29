# 2026-11-29 — Voice and weather fixes from the owner's PC run

> Owner requests 2026-11-29: "fix these three problems", then "push it" for
> each change. Status: **merged (PR #12, #13); PR #14 open**, each change
> verified on the owner's PC.
> Short-form record (like `2026-11-24_p2-goal-verifier-reason/`), written
> after the changes: the stage files were not filled in as the work went.
> That is a deviation from `ai_workflows/CLAUDE.md` (Stage Order), and from
> `_config/RUNTIME_PROTECTED_FILES.md` for the protected files below, whose
> written diagnosis and plan come here after the fact; the owner's approval
> was given before each push.

## Where the problems came from

The owner's PC run of `pnpm start` on 2026-11-29 (console output pasted in
the session), during the G0-15 voice checks.

| # | Seen on the PC | Root cause |
|---|---|---|
| 1 | "are you listening me" took 20 s: the planner called `list_capabilities`, a second model call wrote "Yes, sir, I am listening." | No fast route for a question that only asks whether JARVIS hears you |
| 2 | Every streamed Gemini reply was recorded as `? in / ? out tokens` | `bridge/groqProvider.ts` never asked for token counts in a stream (`stream_options.include_usage`) and never read them |
| 3 | Slow start: Whisper 119 s, memory model > 2 min | Cold disk cache on the W: drive; the second start took 14.8 s for Whisper. Not a code defect; no change made |
| 4 | After PR #12: Google STT heard "jarvis are you listen" (no "-ing"), which the new route did not match | The route's phrase list was too narrow |
| 5 | After PR #13: "what's the weather in Lahore" ran `get_weather`, then JARVIS said only "Task completed, sir." | `get_weather` is a simple-reply tool (`core/toolNameLists.ts`); that path in `core/orchestrator.ts` spoke any long text result as "Task completed, sir." |

## Changes

| PR | Files | Protected | Change |
|---|---|---|---|
| #12 (merged as `6f8d38e`) | `bridge/groqProvider.ts`, `core/deterministicRoutes.ts` | both | Streams ask for `stream_options.include_usage`; the last counts a stream reports are kept per request (Gemini `usage`, Groq `x_groq.usage`; never added up); a server that refuses the option is asked once more without it. Presence questions get "Yes, sir. I'm listening." without the model |
| #13 (merged as `6b82888`) | `core/deterministicRoutes.ts` | yes | The presence check also takes "are you listen", "r u / are u listening", "you listening", "response me"; "are you" or "you" is still required |
| #14 (open) | `core/orchestrator.ts`, `core/replyText.ts` | `orchestrator.ts` | `get_weather` is said in one sentence (`describeWeatherResult`); the full report goes to the console. Any other simple tool's long text result is printed and JARVIS says "Done, sir. The result is in the console." |

## Tests (each failed before its fix)

| Test | Checks | Failed before |
|---|---|---|
| `tests/geminiStreamUsageTest.ts` | 13 | 8 |
| `tests/presenceCheckTest.ts` | 29, then 36 after #13 | 20, then 6 |
| `tests/weatherReplyTest.ts` | 9 | 6 |

Full CI here (Linux): 266 passed, 0 failed, 9 skipped (#12, #13); 267 passed
for #14. GitHub checks (build-and-test, windows, python-checks) passed on #12
and #13.

## Owner's PC verification

- #12: typecheck clean; `geminiStreamUsageTest` 13/13; `presenceCheckTest` 29/29.
- #13: by voice, "jarvis are you listening" → "Yes, sir. I'm listening." in 32 ms, no model call.
- #14: by voice, "In Lahore it is 17.6°C and clear sky, feels like 17.7°C, sir." and
  "In Mardan it is 14.6°C and partly cloudy, feels like 14.4°C, sir."
  `weatherReplyTest` first failed 3 checks on the PC: the test's workspace was in
  `os.tmpdir()`, which on Windows is under AppData, and `read_file` correctly refuses
  AppData. The test now uses `data/verify-windows-weather-*/` on Windows (commit
  `47c5705`); on the PC afterwards: 9/9.

## Not verified / open

- Gemini stream token counts on the real service: seen on the owner's PC
  later the same day (`595 in / 32 out tokens ... streamed`); see
  `2026-11-29_fallback-missing-args/`. Closed.
- An unknown place: `get_weather` fails, and its fallback `web_search` is called
  without a query ("web search requires a query argument"). Fixed in
  `2026-11-29_fallback-missing-args/`.
- STT crashed once at start (`exit code 3221226356` = `0xC0000374`, heap
  corruption) on the PC and was restarted by self-healing within 3 s. Looked
  into on 2026-11-29: neither Windows log on the PC has an entry for it
  (`wevtutil` queries of "Application Error" and "Windows Error Reporting":
  no `python.exe` entry; the newest Application Error is from 2026-10-27).
  Not seen in the two later runs. No code change (no evidence of the cause);
  if it comes back, a crash dump (WER LocalDumps for python.exe, owner's
  approval) is the next step.
- Gemini latency on the PC (timeouts of 20 s, one `503 high demand`) is on the
  provider's side.
- Review: no separate review session; GitHub's review bots skipped (CodeRabbit:
  fewer than 10 stars).
- Tracker not updated (owner instruction).
