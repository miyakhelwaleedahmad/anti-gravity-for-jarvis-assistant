# Rust brain, phase 1, piece 6: measuring, and hearing in Rust as an experiment

## 01 Request

The owner, 2026-12-28: "Start phase 1." Phase 1 ends with numbers the new brain must reach, and with a try whether hearing works
in Rust on a processor without AVX (`docs/implementation/JARVIS_RUST_BRAIN.md`, sections 9 and 11).

## 02 The measuring

`pnpm run measure` (`scripts/measureJarvis.ts`), run twice:

1. **while JARVIS runs:** what each of its parts uses at rest, for three minutes. It only looks.
2. **while JARVIS does not run:** the brain is started three times from a copy in an empty folder. Measured are the start, the rest,
   ten questions, a memory search among 500 invented facts, and the end. A stand-in answers for the model, so nothing is paid and the
   model's time does not count.

The result is shown and kept in `data/measure/`. The Rust brain is measured by the same script (`JARVIS_BRAIN_UNDER_TEST`).

| Today's brain, on a Linux server (4 cores, 2.3 GHz) | |
|---|---|
| Ready to be spoken to | 1.8 seconds |
| Memory at rest, without the voice programs | 240 MB |
| Processor at rest | 1.8 % of one core |
| From the last word heard to the first word said, without the model | 3 to 12 milliseconds |
| Stopped | in 0.04 seconds |

**What this already says:** the brain itself is not what one waits for. A faster brain will not make an answer come noticeably
sooner; the model, the hearing and the voice take the time. What Rust can win is memory, the start on a slow disk, and one program
instead of Node, Python and their parts.

These are numbers of a Linux server, to show that the script works. **The numbers that count come from the owner's PC: not measured yet.**

## 03 Hearing in Rust

| Question | Answer |
|---|---|
| Does the small Whisper run in plain Rust? | Yes: 570 lines, no package at all (`hearing/main.rs`) |
| Without AVX? | Yes. The program holds no AVX instruction |
| Does it hear the same as the reference? | 22 of 22 pieces of speech give exactly the same text as the same model in ONNX Runtime |
| How fast here? | 3 seconds of speech in 0.3 to 0.6 seconds (4 threads to 1), 1 second to be ready |
| On the owner's PC? | **Not measured.** A test program of 0.5 MB is ready; it needs neither the model nor the microphone |
| The owner's voice? | **Not tried** |

Found on the way: on pieces of about one second the small model sometimes repeats a phrase without end. The reference does the same.
Three seconds of silence after the words cure most cases, ten seconds all that were tried; the Rust version needs that and a stop on
repeats. The model used is `tiny.en`, English only; JARVIS loads the version for many languages today.

Normal hearing today is Google's free service, for every sentence. It is a web request and moves to Rust without this. Whisper is
only the hearing after "Jarvis" alone, and the way to hear without internet.

The model came from the release `asr-models` of `k2-fsa/sherpa-onnx` (Whisper is by OpenAI, MIT licence). It is not in this repository.

## 05 Verification

| Check | Result |
|---|---|
| The measuring script on Linux, JARVIS running and not running | both run |
| Hearing, Rust against reference | 22 of 22 the same |
| The speed test under Wine | runs |
| The owner's PC | **not run yet** |
