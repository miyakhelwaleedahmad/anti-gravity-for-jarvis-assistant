# 2026-12-05 — Memory keeps a changed fact ("not vegetarian" → "vegetarian")

> Owner's choice (2026-12-05): "Memory loses a change". It was left open as
> a limitation in `2026-12-02_story-taste/` 07, and `memory/secondBrain.ts`
> is protected; the owner approved changing it by choosing this problem.

## 01 The problem

- `secondBrain.remember()` decides whether a new fact is one it already
  keeps by its content words: words of 4 or more letters that are not stop
  words. The fact's id is made from the same words.
- "not", "no" and "like" are stop words, and "don't" gives no word at all.
- So these pairs reduce to the same words, and get the same id:
  - "I am not vegetarian" and "I am vegetarian";
  - "I don't like spicy food" and "I like spicy food".
- The second fact was taken as the first said again. JARVIS added "seen
  again" to the old note, which still said "not vegetarian", and the change
  was lost.
- `forgetMemory()` matched by the same id, so forgetting "I am vegetarian"
  could also forget "I am not vegetarian".

## 02 The fix (`memory/secondBrain.ts`)

- **Polarity.** `negative(text)` is true when the fact has an odd number of
  "not", "no", "never", "nor", "cannot", "without", "n't",
  "dislike(s/d)" or "hate(s/d)".
- **New ids.** The id includes the polarity. Notes saved before keep their
  old id, so both ids are checked, and the polarity is read from the note's
  fact line.
- **`findKept()` replaces `findDuplicate()`.**
  - Same polarity, same id or nearly the same words: the note is updated, as
    before.
  - Opposite polarity, same id or the same subject: the owner's fact changed.
    The subject is the content words without "love", "hate", "prefer",
    "anymore", "longer", "still" and the like.
  - Superseded and forgotten notes are skipped. They are retired, and are
    never updated or replaced again.
- **A change.** A new note is saved with `supersedes:` and a history line,
  "replaces [[old]]". The old note gets `status: superseded`,
  `superseded_by:` and a history line quoting the owner. `search()` already
  skips superseded notes, so planning sees only the new fact. Nothing is
  deleted. This is the same lifecycle `memory/memoryIntelligence.ts` uses
  for story preferences.
- **Forget.** `forgetMemory()` matches by id only when the polarity is the
  same, so "forget that I am vegetarian" keeps "I am not vegetarian".
- **`RememberResult.replaced`.** The path of the replaced note. The
  `memory_brain` tool says "It replaces what I had noted before."

## 03 Verification (Linux)

- **`tests/memoryChangeTest.ts` (new, 21 checks).** It uses a disposable
  vault, never the owner's. Before the fix, 11 of its first 17 checks
  failed. After it, all 21 pass:
  1. not vegetarian → vegetarian: a new note, the old one superseded, links
     both ways, search finds only the new one, nothing deleted.
  2. The same fact again: updated, with no new note.
  3. Back again, by other words and then word for word: the current note is
     replaced, and the retired one is left alone.
  4. "don't like" → "like", and "dislike" → "like".
  5. A note saved before this fix (old id) is replaced too.
  6. Unrelated facts with "not" are untouched, and a negative fact said
     again is updated.
  7. Forget keeps the opposite fact, including an old-id note.
- **Deliberate bugs.**
  - Without the polarity check in forget, 2 checks fail.
  - Without skipping retired notes, 2 checks fail. The word-for-word check
    was added because the first version of the test missed this.
- **Existing memory tests pass unchanged:**
  - `secondBrainTest` 108/108
  - `secondBrainIntegrationTest` 50/50
  - `memoryForgetTest` 16/16
  - `memoryIntelligenceTest` 109/109
  - `memoryTrustTest` 6/6
  - `unverifiedMemoryTest` 17/17
- Typecheck clean.
- Full CI (Linux, `tests/runAll.ts --ci`): 299 passed, 0 failed, 9 skipped
  (the usual 9).

## 04 Limits and what is left

- **What counts as a change.** Only a change of polarity on the same
  subject. "I love coffee" → "I hate coffee" is a change ("love" and "hate"
  are stance words). "I drink coffee" → "I drink tea" is two facts, and both
  are kept.
- **While the vault is offline,** a fact is queued as a plain write, and no
  note is superseded when the queue is replayed. This is unchanged.
- **The JSON fact store** (`memory/jarvis_memory.json`, `rememberFact`) was
  not changed or checked here.
- **Not yet tested on the owner's PC.** Say "Remember that I am not
  vegetarian", then "Remember that I am vegetarian". In Obsidian, the first
  note should show `status: superseded`.
