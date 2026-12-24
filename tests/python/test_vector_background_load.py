"""
tests/python/test_vector_background_load.py
─────────────────────────────────────────────────────────────────────────────
Owner's PC, 2026-11-30: importing faster_whisper took 9.5 s on its own but
49.2 s during `pnpm start`, while vectorMemory.py loaded its embedding model
(sentence-transformers and PyTorch) at the same time from the same drive.
Run record: ai_workflows/runs/2026-11-30_whisper-slow-load/.

On Windows the vector service now loads its model in background processing
mode (SetPriorityClass PROCESS_MODE_BACKGROUND_BEGIN / _END), so the speech
services get the disk and CPU first.

  1. Windows: background mode begins before the model loads and ends after
  2. Windows, the model fails to load: background mode still ends
  3. Windows, background mode cannot begin: the model loads, no END call
  4. Not Windows: no call
  5. JARVIS_VECTOR_BACKGROUND_LOAD=false: no call
  6. a load longer than JARVIS_VECTOR_BACKGROUND_MAX_S (default 30 s; the
     owner's PC took 236 s): background mode ends at the limit, once, and the
     rest of the load runs at normal priority

A stand-in kernel32 records the calls; a stand-in sentence_transformers
module replaces the real one.
"""
import asyncio
import importlib
import os
import sys
import tempfile
import time
import types
import warnings

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "memory"))
os.environ["JARVIS_VECTOR_TORCH"] = "true"  # its stand-in for sentence-transformers is used, also on a PC with the real model

BEGIN = 0x00100000
END = 0x00200000
PSEUDO_HANDLE = -1

passed = failed = 0


def ok(label, condition, detail=""):
    global passed, failed
    if condition:
        print(f"  PASS: {label}" + (f" ({detail})" if detail else ""))
        passed += 1
    else:
        print(f"  FAIL: {label}" + (f" ({detail})" if detail else ""))
        failed += 1


class FakeKernel32:
    """Records SetPriorityClass calls; begin_ok=False makes BEGIN fail."""

    def __init__(self, begin_ok=True):
        self.begin_ok = begin_ok
        self.calls = []          # (handle, mode)
        self.background = False

    def GetCurrentProcess(self):
        return PSEUDO_HANDLE

    def SetPriorityClass(self, handle, mode):
        self.calls.append((handle, mode))
        if mode == BEGIN:
            if not self.begin_ok or self.background:
                return 0
            self.background = True
            return 1
        if mode == END:
            if not self.background:
                return 0
            self.background = False
            return 1
        return 1


events = []  # what happened, in order: "begin", "model", "end"


def install_fake_sentence_transformers(kernel, fail=False, load_s=0.0):
    class SentenceTransformer:
        def __init__(self, *args, **kwargs):
            events.append(("model", kernel.background))
            if load_s:
                time.sleep(load_s)
                events.append(("model_done", kernel.background))
            if fail:
                raise OSError("model files unreadable")

        def encode(self, text, **_):
            return np.ones(4, dtype=np.float32) / 2.0

        def get_sentence_embedding_dimension(self):
            return 4

    fake = types.ModuleType("sentence_transformers")
    fake.SentenceTransformer = SentenceTransformer
    sys.modules["sentence_transformers"] = fake


def fresh_module(kernel, windows=True, setting=None, max_s=None):
    os.environ["JARVIS_VECTOR_STORE_DIR"] = tempfile.mkdtemp(prefix="jarvis-vec-bg-")
    if max_s is None:
        os.environ.pop("JARVIS_VECTOR_BACKGROUND_MAX_S", None)
    else:
        os.environ["JARVIS_VECTOR_BACKGROUND_MAX_S"] = str(max_s)
    os.environ["JARVIS_VECTOR_PERSIST"] = "false"
    if setting is None:
        os.environ.pop("JARVIS_VECTOR_BACKGROUND_LOAD", None)
    else:
        os.environ["JARVIS_VECTOR_BACKGROUND_LOAD"] = setting
    sys.modules.pop("vectorMemory", None)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        mod = importlib.import_module("vectorMemory")
    mod._IS_WINDOWS = windows
    mod._kernel32 = lambda: kernel
    return mod


def run_load(mod):
    asyncio.run(mod._load_model_in_background())


def modes(kernel):
    return [mode for _, mode in kernel.calls]


print("\n=== Vector model loads in background mode on Windows ===\n")

print("--- 1. Windows: BEGIN before the model loads, END after ---")
events.clear()
k = FakeKernel32()
install_fake_sentence_transformers(k)
vm = fresh_module(k)
run_load(vm)
ok("1. BEGIN then END", modes(k) == [BEGIN, END], f"modes={[hex(m) for m in modes(k)]}")
ok("1. the model loaded while in background mode", events == [("model", True)], f"events={events}")
ok("1. both calls name the current process", all(h == PSEUDO_HANDLE for h, _ in k.calls))
ok("1. background mode has ended", k.background is False)
ok("1. the service is ready", vm._model_ready is True)

print("\n--- 2. Windows, the model fails to load ---")
events.clear()
k = FakeKernel32()
install_fake_sentence_transformers(k, fail=True)
vm = fresh_module(k)
run_load(vm)
ok("2. background mode still ends", modes(k) == [BEGIN, END] and k.background is False,
   f"modes={[hex(m) for m in modes(k)]}")
ok("2. the error is reported, not ready", vm._model_ready is False and bool(vm._model_error))

print("\n--- 3. Windows, background mode cannot begin ---")
events.clear()
k = FakeKernel32(begin_ok=False)
install_fake_sentence_transformers(k)
vm = fresh_module(k)
run_load(vm)
ok("3. no END after a failed BEGIN", modes(k) == [BEGIN], f"modes={[hex(m) for m in modes(k)]}")
ok("3. the model still loads", vm._model_ready is True and events == [("model", False)], f"events={events}")

print("\n--- 4. Not Windows ---")
events.clear()
k = FakeKernel32()
install_fake_sentence_transformers(k)
vm = fresh_module(k, windows=False)
run_load(vm)
ok("4. no priority call", k.calls == [], f"calls={k.calls}")
ok("4. the model loads", vm._model_ready is True)

print("\n--- 5. Switched off with JARVIS_VECTOR_BACKGROUND_LOAD=false ---")
events.clear()
k = FakeKernel32()
install_fake_sentence_transformers(k)
vm = fresh_module(k, setting="false")
run_load(vm)
ok("5. no priority call", k.calls == [], f"calls={k.calls}")
ok("5. the model loads", vm._model_ready is True)

print("\n--- 6. A load longer than the limit ---")
events.clear()
k = FakeKernel32()
install_fake_sentence_transformers(k, load_s=0.8)
vm = fresh_module(k, max_s=0.2)
run_load(vm)
ok("6. background mode ended once", modes(k) == [BEGIN, END], f"modes={[hex(m) for m in modes(k)]}")
ok("6. it ended before the load finished", events == [("model", True), ("model_done", False)], f"events={events}")
ok("6. the service is ready", vm._model_ready is True)
ok("6. the default limit is 30 s", fresh_module(FakeKernel32())._background_max_s() == 30.0)

os.environ.pop("JARVIS_VECTOR_BACKGROUND_LOAD", None)
os.environ.pop("JARVIS_VECTOR_BACKGROUND_MAX_S", None)
print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
