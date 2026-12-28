# Rust brain, phase 2: the foundation

## 01 Request

The owner, 2026-12-28: "complete each phase […] and when the PR is done in each phase, merge it from my side". Phase 2 is the
foundation: plain types, errors, settings, logs without secrets, events, stopping, an orderly end, one brain at a time
(`docs/implementation/JARVIS_RUST_BRAIN.md`, section 8). **Nothing changes for JARVIS as the owner uses it: the old brain works on.**

## 02 What was built

`interface/base` (used by every later part) and `interface/brain` (the program `jarvis-brain.exe`, 1 MB).

| Part | What it does | Takes over from |
|---|---|---|
| `pattern` | reads JARVIS's word rules as they are written today, letter for letter, and answers as JavaScript does | V8 |
| `settings`, `numbers` | the environment and `.env`; all 211 known names; finds a name that is typed wrong; a value is never shown | `dotenv`, `config/`, the small readers in 12 files |
| `secrets` | keys and passwords out of a text; a type for keys that cannot be printed | `security/redactor.ts` |
| `untrusted` | the mark around text from outside | `security/untrustedText.ts` |
| `log` | the lines the owner knows. Every line goes through `secrets`, and every key of the settings is taken out by its value, too (new) | `console.log` |
| `fault` | what went wrong: stopped, too slow, refused, missing, unreachable, wrong, broken | thrown errors |
| `stop` | one signal through all parts; the end of JARVIS stops every request, a stopped request stops only itself | `AbortController` in many places |
| `ending` | every part is stopped, one after the other, also when one fails or hangs | `system/shutdownSteps.ts` |
| `events` | what happened, to whoever listens; a slow listener holds up nobody | calls between parts |
| `only` | a lock file, so that only one Rust brain runs; the old brain is seen by its port | new |

`JARVIS_BRAIN_ENGINE` is `legacy` unless the owner says otherwise. With `shadow` or `rust` this program says that it cannot think yet
and does not start. A word nobody knows means `legacy`.

## 03 Decided on the way

1. **The word rules are not rewritten.** JARVIS has 1,438 fixed ones, and phase 0 expected 59 of them to be written anew, because
   the package `regex` cannot look ahead. A module of 1,000 lines reads JavaScript's own notation instead, look-ahead and look-behind
   included. So no rule can get lost in translation, and the package `regex` is not needed. Unlike in V8, no rule can hang on a long text.
2. **Windows' own encryption** (schannel) for the internet, not `rustls` with `ring`: the test program is 1.5 MB instead of 3.1 MB,
   no C compiler is needed, and Windows' certificates count. It comes in with phase 4, when the brain first goes online.
3. **The brain is built with its own profile.** The other programs end at once when something breaks. The brain must save first.
4. **The old brain does not take the lock**: that would be a change in `jarvis.ts`. Its port shows that it runs.

## 04 Not taken over

Five forgotten promises within a minute end the old brain (`system/crashPolicy.ts`). Rust has no forgotten promises: an error that
nobody looks at does not compile without a warning. Something that breaks ends the brain in order with code 1, as before.

## 05 Verification

| Check | Result |
|---|---|
| Every word rule, on 6,000 texts, against V8 | 1,438 of 1,438 the same |
| Keys and passwords, `.env` lines, numbers, switches, against the old brain | 58 of 58 and 86 of 86 the same |
| Every name in `.env.example` is known | yes, a test holds it |
| The program: start, stop, Ctrl+C or a signal, two at once, something breaks, no value shown | 7 tests |
| Broken on purpose | 10 things; 7 were noticed at once, 3 got a new test and are noticed now |
| The old brain's own tests on Linux | 378 passed, 0 failed (2 blocked, 5 need another PC, 3 skipped); nothing of it was changed |
| Built for Windows and started under Wine | yes: ready after 2 ms, ended cleanly |
| No AVX | the program says so itself, and GitHub shows it on every run |
| **The owner's PC** | **not started there yet** |
