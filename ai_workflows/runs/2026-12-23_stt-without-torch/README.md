# 2026-12-23: Speech recognition loads without PyTorch

> **Protected file changed:** `voice/stt.py`. **Approved by the owner** (2026-12-23, "Approve stt.py change"), after
> the diagnosis and plan below.

## 02 Diagnosis

The start is slow only when Windows has to read the files from the disk (the owner's logs, 30 November to 23 December):

| | First start | Another start soon after |
|---|---|---|
| `faster_whisper imported in` | 90 to 169 s | 11 to 13 s |
| Vector `Embedding model ready after` | 119 to 196 s | 47 to 57 s in most runs |

The disk is a hard disk (`WDC WD1001FALS`). Two processes read PyTorch from it at the same time: `vectorMemory.py`,
which needs it, and `stt.py`, which does not:

- ctranslate2 before 4.8.2 imports `torch` and `transformers` at the top of its model converters
  (`converters/transformers.py`, `specs/model_spec.py`), inside `try … except ImportError`. Checked with 17 released
  versions and a stand-in `torch`: 4.6.0 to 4.8.1 import it, 4.8.2 and later do not.
- `stt.py` imported `torch` itself, only to ask whether there is an NVIDIA GPU.

Measured on the owner's PC (ctranslate2 4.7.1, files already in memory): **11.0 s, torch loaded; 1.1 s without it.**

The November work (`2026-11-30_whisper-slow-load`) found that ctranslate2 was 9.1 s of the 9.5 s, but not why.

## 03 Plan and change (`voice/stt.py`)

1. `_import_whisper()` hides `torch` and `transformers` while `faster_whisper` is imported, then shows them again. If
   that import fails, Whisper is loaded the usual way. Used by the start and by the load at the first command.
2. The GPU question goes to ctranslate2, which runs Whisper (`get_cuda_device_count()`).
3. New, because of 2: ctranslate2 may see a GPU whose CUDA libraries are missing. A model loaded on a GPU is tried once,
   and the CPU is used when that fails. No effect without an NVIDIA GPU, as on the owner's PC.

Recording, the model (tiny), the language and the text sent to JARVIS are unchanged.

Not chosen: requiring ctranslate2 4.8.2. It would work too, but changes the program that runs Whisper on the owner's PC.

## 05 Verification

| Check | Result |
|---|---|
| `tests/python/test_stt_model_loading.py`, 10 new checks with stand-in packages | before: 5 fail; after: 15 of 15 pass |
| The change broken on purpose, in four ways | the test fails each time |
| The other three speech tests | pass (7, 10, 5) |
| The real faster-whisper 1.2.1 and ctranslate2 4.7.1 on Linux, `_import_whisper()` | loads; torch not imported |
| Full suite on Linux | 342 pass, no unexpected failure; `sttReliabilityTest`, which needs a `.venv`, run apart: pass |
| The owner's PC: a first start, and a spoken command | **not run yet** |

## Known

- The vector service still loads PyTorch, which it needs, so it stays slow on a first start. A separate step.
- Not tried with a real NVIDIA GPU.
