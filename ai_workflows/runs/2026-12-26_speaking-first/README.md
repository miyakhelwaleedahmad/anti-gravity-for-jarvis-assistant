# 2026-12-26: Speaking first

> No protected file changed. Phase 6 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> The owner's choice ("Start 6 and 7", 2026-12-26): at most 3 a day, none from 22:00 to 08:00, two weeks of only showing.

## 03 Change

- `jarvis-mind` 0.6.0 proposes a subject and the moment (`interface/mind/src/attention.rs`), by fixed rules: a goal due
  within an hour, a goal that waits for the owner, what ended while the owner was away for 20 minutes or more, a tool that
  worked and stopped. It gets ids and times of goals, no words, and sends no words.
- `core/firstWords.ts` (new) decides, whatever the layer proposes: the switch, the daily limit, quiet hours, 45 minutes
  between two, a subject once a day, a good moment, no approval waiting, JARVIS quiet. A kind the owner did not want twice
  stays away for 30 days. The words come from JARVIS's own records; no model is asked. A damaged file never makes it speak.
- One switch: off, only show (the start), speak. By the owner's words (tool `speak_first`) and in the window's
  Notifications screen, where each message can be marked "Useful" or "Not wanted" (window version 0.9.6). After two weeks
  the window asks whether JARVIS may speak; nothing changes by itself. An agent cannot change it.
- News of background goals, which the owner asked for, now waits for a good moment too (`core/goalService.ts`).

On disk (`data/mind/first_words.json`): the switch, kinds, ids, times and verdicts. The words are not kept.

## 05 Verification

| Check | Result |
|---|---|
| `tests/firstWordsTest.ts` (new) and the related tests | pass on Linux |
| Rust tests, 7 new, and lint | pass on Linux |
| The real Windows program under Wine with JARVIS's real connector and a goal due in 40 minutes | proposed and shown after 31 s: "Sir, "Send the report" must be done in 39 minutes." |
| The owner's PC | **not run yet** |

## Known limits

- What agents say at the end of a task the owner gave them does not wait for a good moment.
- Reminders at a set time, a calendar and mail are not part of this.
