# 2026-12-24: The memory's model runs without PyTorch

> **Protected file changed:** `memory/vectorMemory.py`. **Approved by the owner** (2026-12-24, "Approve memory
> change"), after the diagnosis and plan below. Follows `2026-12-23_stt-without-torch`.

## 02 Diagnosis

On a first start the vector service was ready after 119 to 196 s on the owner's PC (hard disk), and after 47 to 57 s in
most later starts. In the log of 2026-12-23 (195.6 s), "Loading embedding model" is written once sentence-transformers,
and with it PyTorch, has been imported: that was most of the time. The model itself is 90 MB, a BERT with 6 layers.

## 03 Plan and change

1. `memory/miniLm.py` (new) runs all-MiniLM-L6-v2 with NumPy, from the model file already in the local Hugging Face
   cache. `load()` checks the vector of one known text before the model is used.
2. `memory/vectorMemory.py` uses it. For another model, a missing or damaged file, a wrong check, or
   `JARVIS_VECTOR_TORCH=true`, it loads sentence-transformers as before, and the log says why.

Saved vectors stay valid: the numbers are the same. No download, no new package (NumPy is used already; `tokenizers`
comes with sentence-transformers and faster-whisper).

Not chosen: ONNX Runtime. It gives the same numbers, but needs another 90 MB model file.

## 05 Verification

| Check | Result |
|---|---|
| `miniLm.py` against the published ONNX export of the model, run by ONNX Runtime: 305 texts (this project's docs, empty, 5000 letters, Urdu, an emoji) | the same: largest change in a search score 0.0000007 |
| `miniLm.embed` against BERT written out by its definition, a small random model | the same, 0.00000009 |
| `test_vector_service_startup.py`, 16 new checks | before the change to `vectorMemory.py`: 13 fail; after: 39 of 39 pass |
| Broken on purpose, in six ways | the test fails each time |
| The real service with the real model on Linux | ready in 0.14 s, torch not loaded, three questions find the right fact |
| The other vector tests | pass (33, 17, 5, 23, 12); they now ask for their stand-in with `JARVIS_VECTOR_TORCH=true` |
| Full suite on Linux | 342 pass, no unexpected failure |
| The owner's PC: `python memory/miniLm.py` against the vectors PyTorch made, and a first start | **not run yet** |

The published ONNX copy came from npm, not from Hugging Face, which could not be reached from here; it was used only for
this comparison and is not in the project.

The three timings of the speech change, measured on the owner's PC on 2026-12-24 (its record was written before):
`faster_whisper` imported in 33.3 s on a first start (144.5 s before), ready in 61.5 s (148.7 s); 5.7 s soon after.
Whisper heard "What time is it?".
