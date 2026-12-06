# 2026-12-06 — Background speech in the follow-up window (phase 1)

> **Owner's PC, 2026-12-06.**
> - "the tranco mein" (people talking nearby, in the follow-up window after
>   a reply) became a web search.
> - "what's the weather today" was also picked up.
>
> **The work so far.**
> - Gate 0 audit given.
> - The owner set the language rules: the local PC voice stays English-only
>   (no language change, nothing multilingual), and the future Gemini voice
>   is separate and multilingual and answers in English.
> - The owner asked for romanized Urdu/Hindi detection only as an extra
>   safeguard, and for no assumption that English STT can tell the owner's
>   English from a TV's.
> - Revised plan approved: "approve all and push it". `voice/wakeWords.py`,
>   `jarvis.ts` and `security/approvalGate.ts` are protected and were
>   changed with that approval.

## 01 Root cause

- **The follow-up window.** After each reply, `jarvis.ts` opens it for 15 s
  (`JARVIS_FOLLOWUP_SECONDS`). In it, `voice/wakeWords.py` sends everything
  Google STT hears, without "Jarvis", as a command.
- **Every phrase heard extended the window by 15 s,** so talk or a TV nearby
  kept it open for good.
- **JARVIS could not tell a follow-up from a "Jarvis …" command.** Both
  arrive as the same `stt_result`. The only filter was "under 2 words".
- **In an approval window, any phrase without "Jarvis" that was not an
  answer denied the request and then ran as a command.**
- The local STT is English-only, so Urdu or Hindi speech nearby comes out as
  romanized words ("mein").

## 02 Phase 1 (this change)

1. **A cap** (`wakeWords.py`). Phrases heard extend the window only up to
   `JARVIS_FOLLOWUP_MAX_S`, default 30 s, after it opened (or the window's own
   length, if longer). A window reopened after the reply counts from then.
2. **A label** (`wakeWords.py`). Follow-up text is sent with
   `"via": "follow_up"`. "Jarvis …" commands are unchanged.
3. **Loudness, measured** (`wakeWords.py`).
   - Each phrase's level is the mean RMS of its loudest quarter of 20 ms
     frames, computed with Python's `array` module, so no new package.
   - The owner's last "Jarvis" phrase is the reference, and each follow-up
     logs "level N % of your last Jarvis".
   - `JARVIS_FOLLOWUP_MIN_LEVEL` (0..1) ignores quieter follow-ups. It is **off
     by default**, so a value can be chosen from real numbers (phase 2).
4. **Approvals** (`approvalGate.ts`, `jarvis.ts`).
   - In an approval window, a follow-up that is not an answer is ignored and
     logged: it neither denies nor runs.
   - "approve" and "no" from the window work as before.
   - Words said with "Jarvis" are handled as before.
5. **Romanized Urdu/Hindi detection** (new `core/followUpFilter.ts`, called
   from `jarvis.ts` for follow-ups only, after the approval answer). This is
   an extra safeguard, not the background filter.
   - A follow-up with words like "mein", "hai", "nahi", "kya" or "aur" is not
     a command, and the log says to say "Jarvis" first.
   - Words that are also English ("main", "tab", "hum", "mere", "zara",
     "yeh") are left out.
   - The file says it must not be used for the future Gemini voice.
- **Unchanged:** the local STT language (no language passed to Google STT,
  and `stt.py` untouched), wake-word commands, and the timings.
- **`.env.example`:** `JARVIS_FOLLOWUP_MAX_S` and `JARVIS_FOLLOWUP_MIN_LEVEL`.

## 03 Verification (Linux)

- **`tests/python/test_wakeword_followup.py`:** +13 checks, 19 in all. The 6
  earlier ones are unchanged.
  - The cap holds even while speech continues; past the cap, speech is
    ignored.
  - A longer window keeps its length, and a reopened window counts from
    then.
  - Follow-ups are labelled; "Jarvis …" commands are not.
  - The owner level is kept, and the follow-up level is logged.
  - The minimum is off by default; with a value, a quiet follow-up is
    ignored and a loud one taken; with no reference yet, nothing is
    rejected.
  - Google STT gets no language setting.
  - Before the change, the new checks failed (a missing attribute stopped
    the run); after it, all 19 pass.
- **`tests/followUpFilterTest.ts` (new, 12 checks):**
  - the language table: Urdu/Hindi blocked, English (including "main",
    "tab", "hum", "yeah") passing;
  - approvals: background speech does not deny or run, "approve" and "no"
    work, and unlabelled words behave as before;
  - `jarvis.ts` order (answer first, then the filter for follow-ups only);
  - `core/tts` does not use the filter.
  - Its speaker stand-in is listed in `tests/boundary-doubles.json`.
- **Deliberate bugs:**
  - Without the gate's follow-up rule, 3 checks fail.
  - Without the cap, 1 check fails.
- **The other wake-word tests and these pass unchanged:**
  - `voiceApprovalListenTest` 14
  - `voiceApprovalTest` 35
  - `approvalPathsTest` 7
  - `bargeInEchoTest`
  - `listeningRecoveryTest` 17
  - `boundaryDoublesTest` 60
- Typecheck clean. `compileall` clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 302 passed, 0 failed, 9 skipped
  (the usual 9).

## 04 What is left

- **Phase 2** (needs the owner's approval). Read the logged follow-up levels
  for a few days, then set `JARVIS_FOLLOWUP_MIN_LEVEL`.
- **Honest limit.** English speech close to the microphone, about as loud as
  the owner, still passes. Only the wake word excludes it.
  `JARVIS_FOLLOWUP_SECONDS=0` makes JARVIS wake-word only.
- **Not yet tested on the owner's PC.**
