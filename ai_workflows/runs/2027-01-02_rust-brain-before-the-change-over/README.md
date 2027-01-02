# Rust brain: what is left before the change-over (phase 9)

Asked for by the owner, 2027-01-02: go on with the Rust brain until it is finished. **State: PARTIALLY COMPLETE**, ready for some days of
daily use by the owner. This continues `2026-12-29_rust-brain-acceptance/`; a line that is not named here stands as it was there.

| What | New since then | Still missing |
|---|---|---|
| Brain in Rust | Hearing works in Rust on the owner's PC: a command with the name, the name alone and then the command, a story (`JARVIS_HEARING=rust`) | Speaking. Today's voice stays in `voice/tts.py` until the owner has credit for the Gemini voice or chooses Windows' voices. Both are built |
| Approvals | On the owner's PC, by voice: "approve" closed Notepad, "cancel" left it open. Google wrote "cancer" once; nothing was done | The owner skipped two tests: saying nothing after a question, and "yes" |
| Window, self-aware layer | They open and connect with the Rust brain on the owner's PC | |
| Speed | On the owner's PC ready after 2.8 s cold and 0.2 s warm | `pnpm run measure` for the numbers of phase 1 |
| Memory | The Rust brain read the owner's 31 facts | The comparison with the old brain on a copy |

## Repaired

Asked about his self-aware layer, JARVIS said "I don't have a self-aware layer", while it was open. The model was never told. Now a question
about it, or about what JARVIS is made of, brings one sentence with it: that there is one, whether it runs now, and that it is no
consciousness (`interface/health/src/now.rs`). Only the Rust brain has this. Whether the model then answers well was not tried here.

## Not solved

JARVIS cannot hear "Jarvis, stop" while he speaks (`JARVIS_STOP_WORD`, pull request 179). In the old brain the microphone is off while he speaks, too, so this does not
hold up the change-over.
