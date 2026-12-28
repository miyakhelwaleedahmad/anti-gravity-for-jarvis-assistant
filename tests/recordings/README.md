# What the brain decides, recorded

Phase 1 of the Rust brain (`docs/implementation/JARVIS_RUST_BRAIN.md`). Today's brain got fixed inputs, and its answers are
here as plain files. The brain in Rust must give the same answers. An answer that differs is a mistake, or a change the
owner knows about.

One line of JSON for each input: `{"in": …, "out": …}`.

| File | Answers | What it holds | Compared on |
|---|---|---|---|
| `words.jsonl` | 3,962 | every sentence the tests know: cleaned, fixed command, tools offered, 25 other rules about words | every system |
| `commands.jsonl` | 520 | commands: class, hidden meaning, allowed, asked, refused | Windows |
| `addresses.jsonl` | 365 | web addresses and names of apps, by who asks | Windows |
| `labels.jsonl` | 213 | what the words on a button make of a click | every system |
| `paths.jsonl` | 1,038 | paths: approved folders, protected, secret, programs | Windows |
| `risk.jsonl` | 668 | every tool and action, and calls whose arguments change the level | Windows |
| `questions.jsonl` | 31 | the question before a risky action, shown and said, and what may answer it | every system |
| `answers.jsonl` | 79 | spoken words as yes, no or neither | every system |
| `covered.jsonl` | 22 | whether a yes also answers a question inside the same call | every system |
| `secrets.jsonl` | 54 | keys and passwords in a text | every system |
| `remote.jsonl` | 30 | a request from another device (switched off today) | every system |
| `requests.jsonl` | 29 | whole requests: what the model is asked, which tools run, what the owner is asked, what is said, through which states | every system |
| `plans.jsonl` | 53 | plans: which steps wait, how they run, how a failure is read and what is done about it | every system |
| `replies.jsonl` | 393 | what may be said: a claim held against the steps, a reply spoken in pieces, results in words | every system |
| `tools.jsonl` | 91 | every tool as a model sees it, what JARVIS knows about it, which arguments are refused | every system |
| `models.jsonl` | 73 | which model is asked, who answers when one fails, the exact text sent to each provider | every system |

`phrases.json` and `inputs.json` are the inputs, collected from the tests that existed on 2026-12-28.

## How to read them

- `<work>`, `<home>`, `<tmp>` stand for the JARVIS folder, the user's folder and the temp folder; `<time>` for a clock time;
  `<id>` and `<code>` for a request's number and its code.
- What is not in an answer was "no" or nothing.
- `risk.jsonl`: `alone` is a call nobody asked for. `owner`, `repair` and `agent` are there only when the answer was different.
  `session`, `ask` and `trust` are the three settings of `JARVIS_LEVEL2_POLICY`; each has the answer at session level 0, 1 and 2.
- `requests.jsonl`: `turns` is the script: what is said, what the model answers, what the tools give, what the owner says to a
  question. `happened` is what JARVIS did with it, in order. `<system prompt>` stands for the text in its first line. `unused`
  counts the model's answers nobody asked for.
- Waiting times between two tries are shortened in `requests` and `plans`; the times themselves are in `core/taskGraphEngine.ts`.
- `secrets.jsonl`: a text in pieces; `["aB3", 35]` is "aB3" repeated to 35 letters. No whole key is in any file, not even an invented one.

## Compare and record

```
npx tsx tests/brainRecordingsTest.ts            compare
npx tsx tests/brainRecordingsTest.ts risk       only one
npx tsx tests/brainRecordingsTest.ts --record risk
```

Record again only for a change of behaviour that is meant, and look at the difference first. The Windows files are recorded on Windows.
Nothing is opened, clicked, sent or deleted, and no model is asked. The model, the tools, the owner's answers and the
providers' servers are written down in the script of a case; the network is switched off, and the folder is an empty one of its own.

## Mistakes of today's brain, recorded as they are

A recording says what the brain does, not what it should do. The Rust brain copies these only until the owner decides:

- Asked for the weather in two places, JARVIS says only the first.
- A refused command is explained with the pattern that caught it ("/format\s+[a-z]:/i"), read aloud.
- The owner's sentence goes to the model twice: as the last line of the talk and as the question.
- "What does the config say?" with a long file ends in "Done, sir. The result is in the console."
- `streamDirectChat` in `core/orchestrator.ts` is never reached: a fixed command answers every greeting before it.

## Not in here yet

The timing of an approval (two channels, waiting, the clock) is checked by `approvalGate*`, `voiceApproval*` and
`nestedApprovalTest`. Which branch `git_push` goes to is only recorded for a project without a branch.
