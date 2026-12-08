# runs/ — Maintenance Run Records

Each maintenance run keeps its artifacts here, in its own folder, from
Stage 01 to Stage 07. This is the record of one run (see
`_config/SOURCES_OF_TRUTH.md`); it is not a runtime issue database.

## Folder Layout

```
runs/
└── YYYY-MM-DD_<slug>/
    ├── issue_brief.md      01_intake
    ├── diagnosis.md        02_diagnosis
    ├── reproduction.md     02b_reproduction
    ├── patch_plan.md       03_patch_plan (with the approval record)
    ├── change_log.md       04_implementation
    ├── verification.md     05_verification
    ├── review.md           05b_review
    ├── final_report.md     06_final_report
    └── closure.md          07_closure
```

## How It Works

1. Stage 01 creates the folder: date the run started, short slug
   (`2026-11-02_tts-silent-after-wake`).
2. Each stage copies its template from `stages/<stage>/output/` into the
   folder and fills in the copy. The templates stay blank.
3. A stage that did not run still gets a line in `closure.md` saying why.
   For the code-repair path, the report `data/repairs/code/<repairId>.json`
   stays on the PC that runs JARVIS; quote its fields, do not copy runtime data.
4. A failed attempt stays in the folder (for example `change_log.md`
   section "Attempt 1", or `attempt-1/`). Never delete evidence to make a
   run look clean.
5. Stage 07 adds a row to the table below and commits the folder by name:
   ```
   git add -- ai_workflows/runs/<run>/<file> ... ai_workflows/runs/README.md
   git diff --cached --name-only
   ```
   Never `git add .` or `git add -A`. Pushing needs the owner's approval.
6. Never put credentials, `.env` contents or unredacted personal data in a run.

## Runs

| Date | Run folder | Finding / issue ID | Closure status |
|---|---|---|---|
| 2026-10-23 | `2026-10-23_voice-route-test-launches-browser/` | TEST-05 | COMPLETE WITH LIMITATIONS (Windows not observed; review by a separate agent session, not a human) |
| 2026-10-25 | `2026-10-25_voice-route-test-weak-checks/` | TEST-06 | COMPLETE WITH LIMITATIONS (Windows not observed; B2 open; review by a separate agent session, not a human) |
| 2026-10-25 | `2026-10-25_close-by-name-and-window-close/` | TRA-04, TRA-18, TRA-06 (phase A1) | COMPLETE WITH LIMITATIONS (Windows and the owner's PC not observed; review by a separate agent session, not a human) |
| 2026-10-27 | `2026-10-27_jarvis-owned-chrome/` | TRA-03, TRA-16, TRA-17 (phase A2; D1, D3) | COMPLETE WITH LIMITATIONS (Windows and the owner's PC not observed; three deviations await the owner; review by a separate agent session, not a human) |
| 2026-10-28 | `2026-10-28_browser-tool-load-and-honest-replies/` | A2 follow-up: F1, F4–F6 (fixes A, B, C) | COMPLETE WITH LIMITATIONS (A and B passed on the owner's PC; C's live case not observed, its test passed on the PC; review by a separate agent session, not a human) |
| 2026-11-29 | `2026-11-29_voice-weather-fixes/` | PC run: presence check, Gemini stream counts, "are you listen", weather reply (PR #12–#14) | COMPLETE WITH LIMITATIONS (verified on the owner's PC; stream counts on the real Gemini service not seen; record written after the changes; no separate review) |
| 2026-11-29 | `2026-11-29_fallback-missing-args/` | A fallback tool ran without its required arguments (get_weather → web_search) | IMPLEMENTED, LINUX-VERIFIED (PC check pending; no separate review) |
| 2026-11-29 | `2026-11-29_stopped-speech-turn/` | A stopped reply's speaking_end was ignored; the bus stayed "speaking" 12–40 s with the wake word paused | IMPLEMENTED, LINUX-VERIFIED (PC check pending; no separate review) |
| 2026-11-30 | `2026-11-30_whisper-slow-load/` | Whisper took 49 s to load at start (9.5 s alone); the vector model now loads in Windows background mode | IMPLEMENTED, LINUX-VERIFIED (PC check pending; no separate review) |
| 2026-11-30 | `2026-11-30_watcher-read-not-change/` | The file watcher restarted TTS and STT at start for scripts that were only opened (Windows last-access events) | IMPLEMENTED, LINUX-VERIFIED (PC check pending; no separate review) |
| 2026-11-30 | `2026-11-30_llm-status-same-millisecond/` | A provider failure in the same millisecond as a success was not shown (providerHealthTest failed on GitHub windows) | IMPLEMENTED, LINUX-VERIFIED (GitHub windows check pending; no separate review) |
| 2026-11-30 | `2026-11-30_tts-first-phrase-timeout/` | The greeting timed out in edge-tts at start (first connection 3.7 s on a quiet PC, over 5 s at start); the first phrase now gets up to 10 s | IMPLEMENTED, LINUX-VERIFIED (PC check pending; no separate review) |
| 2026-11-30 | `2026-11-30_ps-first-query-timeout/` | The first PowerShell window query timed out at start (1.4 s on a quiet PC, over 15 s at start); the background window poll now starts 30 s after start | IMPLEMENTED, LINUX-VERIFIED (PC check pending; no separate review) |
| 2026-11-30 | `2026-11-30_repair-id-same-second/` | Two code-repair proposals for one issue in the same second got the same branch (codeRepairPhase3Test failed in CI coverage) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-11-30 | `2026-11-30_probe-summary-loading/` | The health summary said "1 failed" while the vector model was only loading | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-11-30 | `2026-11-30_deep-search-fallback-query/` | deep_search's fallback web_search got no query (topic → query mapping) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-11-30 | `2026-11-30_overall-offline-llm-degraded/` | The dashboard said "System: OFFLINE" while Gemini was only busy (503); a degraded LLM now gives "degraded" | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-11-30 | `2026-11-30_weather-when-llm-down/` | A weather question got the outage sentence while Gemini was down; the fallback now runs get_weather for the place | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-11-30 | `2026-11-30_planning-still-working/` | JARVIS was silent for 42 s while Gemini was slow; after 8 s of planning it now says once "Still working on it, sir." | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-11-30 | `2026-11-30_timeout-failover-sooner/` | The backup answered only after three 20 s Gemini time-outs (61 s); with a fallback set up, a time-out now goes to it at once | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-01 | `2026-12-01_story-request-web-search/` | "Tell me a story about the moon" was offered web_search and answered with night-time weather; a story, poem or joke now gets no tools | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-01 | `2026-12-01_wake-command-cut-off/` | "Jarvis tell me a story about" was sent at once and "the moon" dropped; a command ending on an unfinished word now waits up to 4 s for the rest | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-01 | `2026-12-01_usage-line-served-model/` | The usage line named the asked model, not the fallback's; it now shows both | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-01 | `2026-12-01_story-length/` | A story was cut to 3 spoken sentences whatever was asked; a story, poem or joke is now written and spoken at the length asked for (short, medium, full or N sentences) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-02 | `2026-12-02_story-taste/` | Memory intelligence foundation on the Obsidian second brain: story, poem and joke preferences are learned from normal sentences, updated, superseded, recalled and forgotten, and used in stories | IMPLEMENTED, LINUX-VERIFIED (PC vault check pending; no separate review) |
| 2026-12-03 | `2026-12-03_story-mood/` | A story ignored the owner's mood and situation; "I'm sad", "I can't sleep", "for my kids" (said now or in the last 20 minutes) now shape it; nothing is saved | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-03 | `2026-12-03_wake-alone-command-lost/` | "Jarvis", a pause, then the command: the command (already recorded) was dropped and STT timed out; a lone wake word now waits for the phrase recorded after it | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-03 | `2026-12-03_failover-sooner/` | The backup answered only after Gemini's full 20 s limit (29 s in all); with a backup, the first attempt now gets JARVIS_LLM_FAILOVER_TIMEOUT_MS (10 s) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-03 | `2026-12-03_wake-alone-still-speaking/` | After PR #25, a command still being said when "Jarvis" was handled was lost; the wake listener now keeps listening up to 6 s for it | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_tts-long-story/` | A 6-sentence story timed out in edge-tts (5 s, then 4 s) and was read by the offline voice; a long text now gets 2 s more per 100 characters beyond 150, at most 30 s | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_gemini-slow-story/` | Gemini missed the 10 s failover limit on 3 stories out of 3 (13–16 s per story); step 1, a timing script (`scripts/llmStoryTiming.ts`) to measure where the time goes | CLOSED: PC-measured; Gemini slow at those times, JARVIS's request not the cause; no code change |
| 2026-12-04 | `2026-12-04_ps-warmup-restart/` | At a cold start the window session's first query (PowerShell starting, helper compiling) ran past 30 s and the session was killed and restarted, losing the work; the first query now gets 120 s before the session counts as stuck | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_whisper-tell-me/` | Whisper heard "tell me a story" as "10 mi story", so the story rules (length, mood, preferences, spoken in full) were skipped; "10/ten mi/me" before a story, joke, poem … is now read as "tell me" | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_vector-delete-queue/` | Start-up removals from the search index failed while the vector service loaded and were never retried; they are now queued and done when it is up (protected `memory/memoryManager.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_dev-stop-port-lag/` | A dev server stop that worked was reported as failed: the port was checked once, at once, and on Windows it closes a moment after the process; it now gets up to 5 s (JARVIS_DEV_PORT_CLOSE_MS) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_forget-reaches-vault/` | forget_memory left the fact's Obsidian copy, which planning still read; its JARVIS note is now marked forgotten (kept; the owner's notes untouched) (protected `memory/secondBrain.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-04 | `2026-12-04_jev-decisions-step1/` | Phase 2 step 1: a client for Jev 1.13 through OpenRouter's Decisions API (`core/decisions/jevClient.ts`), off by default and not yet called by JARVIS; request and answer checks, ZDR, redaction, its own 429 breaker; live check `scripts/jevProbe.ts` | IMPLEMENTED, LINUX-VERIFIED (no live call yet) |
| 2026-12-05 | `2026-12-05_jev-goal-judge/` | Phase 2 step 2 (owner chose option A): a goal's judge criterion asks Jev first (`core/goalVerifier.ts` `jevFirstJudge`), and the review model only when Jev is unsure (20–80%), refuses or fails, or when JARVIS_MODEL_REVIEW is set; off unless JARVIS_JEV_ENABLED | IMPLEMENTED, LINUX-VERIFIED (not yet on a real goal) |
| 2026-12-05 | `2026-12-05_goal-criteria-in-objective/` | "Create a background goal: … Success criteria: a; b" kept the criteria inside the objective and saved none, so a wrong result was marked done and the goal judge (Jev first) never ran; goal_create now splits them out as judge criteria | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-05 | `2026-12-05_voice-double-and-split/` | One sentence answered twice (the wake word was resumed while STT was still recording, so both heard it) and one sentence split into two commands (a follow-up was sent while its second half was still with Google STT); protected `jarvis.ts` and `voice/wakeWords.py`, owner-approved | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-05 | `2026-12-05_research-answers-the-question/` | A research goal about note-taking apps was answered with GitHub projects "that fit JARVIS": the model's plan is now checked (GitHub only for code questions, the fit judge only when asked), web search drops "open source" for other questions, and the final answer answers the request (protected `core/agents/behaviors/research.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-05 | `2026-12-05_gemini-tts-step-a/` | Gemini voice through OpenRouter, Step A: settings (economy/quality, models on/off, failover, voice, style, ZDR), the speech request with audio checks, the failover chain with recovery, and a listening test (EN/UR/PS); JARVIS does not speak with it until Step B | IMPLEMENTED, LINUX-VERIFIED (no live call yet) |
| 2026-12-05 | `2026-12-05_gemini-tts-step-b/` | Gemini voice through OpenRouter, Step B: the bridge makes each sentence's audio with Gemini (in order, cancelled on stop) and tts.py plays it, else edge-tts / offline as before; tts.py plays only its own Gemini files; health shows the Gemini status. Off by default (protected `bridge/nodeBridge.ts`, `voice/tts.py`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no live call yet) |
| 2026-12-05 | `2026-12-05_memory-keeps-a-change/` | A changed fact was lost: "not"/"no"/"like" are stop words, so "I am not vegetarian" then "I am vegetarian" was filed as "seen again" on the old note. remember() now tells the two apart by polarity, saves the new fact and marks the old note superseded (linked, nothing deleted); forget keeps the opposite fact; retired notes are never updated (protected `memory/secondBrain.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-06 | `2026-12-06_fact-list-keeps-a-change/` | The owner's PC showed "remember" facts go through save_relation into the long-term fact list, which dropped "User IS vegetarian" as a >95 %-similar duplicate of "User IS_NOT vegetarian". The opposite fact on the same subject now replaces the older one (never an outside fact over the owner's), the duplicate merge needs the same polarity, and IS_NOT is read as "not" (new `memory/factPolarity.ts`; protected `memory/memoryManager.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-06 | `2026-12-06_voice-approval-answer/` | On the owner's PC a spoken "approve" was heard and dropped (JARVIS opened the no-wake-word window only when idle) and "approved Jarvis" interrupted the task and cancelled the approval. The gate now announces its answer window; jarvis.ts opens the wake-word listener for it, and a wake word in it starts the answer instead of interrupting (protected `jarvis.ts`, `security/approvalGate.ts`, owner-approved; new `core/voiceApprovalListen.ts`) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-06 | `2026-12-06_unfinished-sentence-endings/` | "Jarvis remember that I am not" was sent before "vegetarian" (and "remember that I am" from the follow-up window): the existing wait for the rest only knew endings like "that"/"to". It now also knows "because/if/when/than/I'm…", and "am"/"not"/"was" in context ("I am", "I am not", "it is not"; not "7 am", "why not") (protected `voice/wakeWords.py`, owner-approved after a Gate 0 audit) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-06 | `2026-12-06_background-speech-follow-up/` | Speech nearby ("the tranco mein") became commands in the follow-up window, which every phrase heard kept open. Phase 1: the window is capped at 30 s from opening; follow-ups are labelled; each follow-up's loudness is logged against the owner's "Jarvis" (threshold off until real numbers); in an approval window a non-answer follow-up neither denies nor runs; romanized Urdu/Hindi follow-ups are ignored as an extra safeguard. Local STT stays English-only (protected `voice/wakeWords.py`, `jarvis.ts`, `security/approvalGate.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-06 | `2026-12-06_slow-provider-cooldown/` | The owner's usage log showed Gemini's planning time-outs in bursts, each request waiting the full 10 s on Gemini again before the backup answered, and only 1 of 17 time-outs recorded. After a time-out, a provider with a backup is now skipped for 180 s (`JARVIS_LLM_SLOW_AFTER`, `JARVIS_LLM_SLOW_COOLDOWN_S`; an answer ends it), and its failed attempt is written to the usage log (protected `bridge/modelRouter.ts`, `bridge/providerGuard.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-07 | `2026-12-07_research-code-question/` | The research check for a code question matched letters anywhere ("weather report" = repo, "best tools for taking notes", "holiday package"), so everyday questions got a GitHub search. Now whole words only; GitHub, repo, open source, SDK, npm, PyPI, API, library and framework count on their own; tool, package, project and plugin only with a code word (protected `core/agents/behaviors/research.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-07 | `2026-12-07_offline-voice-freeze/` | On the owner's PC edge-tts timed out (internet drop), pyttsx3 hung for its full 20 s, and the mic was off for 85 s; the next phrase would have tried pyttsx3 again. An offline voice that froze is now skipped for 10 min (`JARVIS_TTS_OFFLINE_SKIP_S`) and each offline voice's time is logged; the first freeze still costs 20 s (owner's later goals recorded) (protected `voice/tts.py`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-07 | `2026-12-07_research-command-word/` | "research the best tool for taking notes" searched for "research tool taking notes" and was answered for researchers: the command word stayed in the question. A research command at the start ("research", "please research", "do some research on …") is now removed; "research" inside the question stays (protected `core/agents/behaviors/research.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-07 | `2026-12-07_answer-before-wake-and-wordless-input/` | Two PC problems in one change: "approved Jarvis" lost "approved" (only words after the wake word were kept), and a typed `\` went to Gemini. A single answer word before the wake word is now the command; typed input with no letter or digit is ignored (new `core/cliInput.ts`; protected `voice/wakeWords.py`, `jarvis.ts`, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-07 | `2026-12-07_usage-report-and-tracker/` | Phase 7: model usage was saved but shown nowhere; `pnpm usage` now prints each provider's calls, failures, time-outs, answer times, backup answers, tokens and cost (numbers only, no error text or keys). The implementation tracker brought up to date with evidence (1A complete, 2 and 3 verifying, 1B still blocked; P2, P5, P6 already done) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-08 | `2026-12-08_crash-window/` | Phase 4 step 1 (R2): the crash count never went down, so three crashes hours apart switched a voice service off for the rest of the run. Three restarts are allowed and the fourth crash within 30 minutes switches it off (`JARVIS_SELFHEAL_RESTART_WINDOW_MIN`); the restart wait uses the same window | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-08 | `2026-12-08_approval-timing-test/` | `approvalBudgetR31Test` T2 failed twice on GitHub's Windows runner (1.3 ms and about 300 ms outside a fixed 400 ms allowance) while the approval code was fine. The test now measures the time that passed and allows exactly that (stricter on a fast machine), and checks the same cases on a busy machine; no approval, timeout or security check weakened | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
| 2026-12-08 | `2026-12-08_repeat-failures-and-protection/` | Phase 4 step 2: a failure that came back 3 times after being fixed is still restarted, but the reply, report, spoken result, "why can't you fix it" and the issue say restarts are not holding and a deeper cause is likely (R1, `JARVIS_REPAIR_RECURRENCE_LIMIT`); the self-healing safety files are protected from code repair (R3) (protected `core/repairRun.ts`, `core/worktreeExecutor.ts`, the protected list, owner-approved) | IMPLEMENTED, LINUX-VERIFIED (no separate review) |
