"""
tests/python/test_stt_model_loading.py
─────────────────────────────────────────────────────────────────────────────
BUG-17: importing faster_whisper took 123 s on the owner's PC (STT ready
after 135 s). Whisper already loads in a background thread, but a command
spoken meanwhile waited up to 60 s in _transcribe and was lost.

  1. While Whisper is loading, a command waits JARVIS_STT_MODEL_WAIT_S
     (default 5 s), then Google STT transcribes it.
  2. The result says which engine answered (the dashboard label, BUG-7).
  3. Google STT failing gives '' (the session ends with stt_no_speech).
  4. Once Whisper is loaded, Whisper transcribes as before.
  5. Whisper is loaded without PyTorch (2026-12-23: 11.0 s with it on the
     owner's PC, 1.1 s without; 144 s on a first start, from a hard disk).
     ctranslate2 before 4.8.2 imports torch and transformers only for its model
     converters, and stt.py asked torch whether there is a GPU. When the import
     without it fails, Whisper is loaded the usual way.

No microphone, Whisper, network or speech_recognition: stand-ins.
"""
import asyncio
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))
os.environ["JARVIS_STT_MODEL_WAIT_S"] = "0.3"
sys.modules.setdefault("websockets", types.ModuleType("websockets"))

import stt  # noqa: E402

passed = failed = 0


def ok(label, condition, detail=""):
    global passed, failed
    print(f"  {'PASS' if condition else 'FAIL'}: {label}" + (f" ({detail})" if detail else ""))
    if condition:
        passed += 1
    else:
        failed += 1


GOOGLE = {"text": "open notepad", "fail": False}


class Recognizer:
    def recognize_google(self, audio):
        if GOOGLE["fail"]:
            raise RuntimeError("no network")
        return GOOGLE["text"]


fake_sr = types.ModuleType("speech_recognition")
fake_sr.Recognizer = Recognizer


class Audio:
    def get_raw_data(self, convert_rate=16000, convert_width=2):
        return b"\x00\x00" * 1600


class Socket:
    def __init__(self):
        self.sent = []

    async def send(self, text):
        self.sent.append(json.loads(text))


def timed(fn, limit=3.0):
    """fn() in a thread; (result, seconds), or (None, None) if it is still running after `limit`."""
    box = {}
    t0 = time.time()
    th = threading.Thread(target=lambda: box.setdefault("r", fn()), daemon=True)
    th.start()
    th.join(limit)
    return (box.get("r"), time.time() - t0) if "r" in box else (None, None)


print("\n=== STT while Whisper is loading (BUG-17) ===\n")

stt._imports_ready_event.wait(10)
stt._model_ready_event.wait(10)      # the real loader finds no Whisper here and gives up
stt._model_ready_event.clear()       # as if it were still importing faster_whisper
stt.model = None
stt.sr = fake_sr

engine = stt.STTEngine()
text, secs = timed(lambda: engine._transcribe(Audio()))
ok("a command while Whisper loads is transcribed, not held for 60 s", text == "open notepad", f"{text!r} after {secs if secs is None else round(secs, 2)}s")
ok("…by Google STT, after the configured wait", getattr(engine, "_last_engine", None) == "Google STT" and secs is not None and 0.25 <= secs < 2, f"{getattr(engine, '_last_engine', None)}, {secs}")

engine.websocket = Socket()
engine._last_sent_text = ""
asyncio.run(engine._send_result(text or "open notepad"))
sent = engine.websocket.sent[-1]["payload"] if engine.websocket.sent else {}
ok("the result names the engine that heard it", sent.get("engine") == "Google STT", json.dumps(sent))

GOOGLE["fail"] = True
text, secs = timed(lambda: engine._transcribe(Audio()))
ok("Google STT failing too: '' (the session then ends with stt_no_speech)", text == "", repr(text))
GOOGLE["fail"] = False


class Segment:
    text = " play sanam re"


class Whisper:
    def transcribe(self, audio, **kw):
        return [Segment()], None


stt.model = Whisper()
stt._model_ready_event.set()
text, secs = timed(lambda: engine._transcribe(Audio()))
ok("Whisper loaded: Whisper transcribes, as before", text == "play sanam re" and engine._last_engine == "Whisper", f"{text!r}, {engine._last_engine}")

# ── 5. Without PyTorch ───────────────────────────────────────────────────────
# Each case is a new Python process with stand-in packages, since stt.py loads Whisper as it is imported.
print("\n--- Whisper is loaded without PyTorch ---")
PACKAGES = {
    "torch": "import seen; seen.log.append('torch')\nclass cuda:\n    @staticmethod\n    def is_available(): return False\n",
    "transformers": "import seen; seen.log.append('transformers')\n",
    # As ctranslate2 4.7.1 does it (converters/transformers.py, specs/model_spec.py).
    "ctranslate2": "import os\ntry:\n    import torch\n    import transformers\nexcept ImportError:\n    pass\ndef get_cuda_device_count(): return int(os.environ.get('GPUS', '0'))\n",
    "faster_whisper": '''
import os, seen
import ctranslate2
if os.environ.get('NEEDS_TORCH'):
    import torch
class WhisperModel:
    def __init__(self, size, device, compute_type):
        seen.log.append(f'{size}/{device}/{compute_type}')
        if os.environ.get('FAIL_LOADS', '') == device or (os.environ.get('FAIL_FIRST') and len([x for x in seen.log if '/' in x]) == 1):
            raise RuntimeError('stand-in: cannot load')
        self.device = device
    def transcribe(self, audio, **kw):
        def segments():
            if self.device == 'cuda' and os.environ.get('GPU_BROKEN'):
                raise RuntimeError('Library cublas64_12.dll is not found')
            yield type('S', (), {'text': ' play sanam re'})()
        return segments(), None
''',
    "seen": "log = []\n",
    "websockets": "",
}
PROGRAM = '''
import json, sys
import stt, seen
stt._model_ready_event.wait(20)
out = {"model": getattr(stt.model, "device", None), "log": list(seen.log), "torch": "torch" in sys.modules}
class Audio:
    def get_raw_data(self, convert_rate=16000, convert_width=2): return bytes(3200)
engine = stt.STTEngine()
out["text"] = engine._transcribe(Audio())
out["log_after"] = list(seen.log)
out["torch_after"] = "torch" in sys.modules
try:
    import torch
    out["torch_importable"] = hasattr(torch, "cuda")
except ImportError:
    out["torch_importable"] = False
print("OUT:" + json.dumps(out))
'''


def load(without=(), **env):
    with tempfile.TemporaryDirectory() as d:
        for name, source in PACKAGES.items():
            if name in without:
                continue
            os.mkdir(os.path.join(d, name))
            with open(os.path.join(d, name, "__init__.py"), "w", encoding="utf-8") as f:
                f.write(source)
        clean = {k: v for k, v in os.environ.items() if k not in ("GPUS", "NEEDS_TORCH", "FAIL_LOADS", "FAIL_FIRST", "GPU_BROKEN")}
        run = subprocess.run([sys.executable, "-c", PROGRAM], capture_output=True, text=True, encoding="utf-8", timeout=60,
                             env={**clean, **env, "PYTHONPATH": os.pathsep.join([d, os.path.join(ROOT, "voice")]), "PYTHONIOENCODING": "utf-8"})
    line = next((x for x in run.stdout.splitlines() if x.startswith("OUT:")), None)
    out = json.loads(line[4:]) if line else {"model": "?", "log": [], "log_after": [], "text": None, "torch": None, "torch_after": None, "torch_importable": None}
    out["said"] = run.stdout + run.stderr
    return out


CPU = "tiny/cpu/int8"
GPU = "tiny/cuda/float16"
r = load()
ok("Whisper is loaded as before (tiny, CPU, int8)", r["model"] == "cpu" and CPU in r["log"], r["log"])
ok("…without importing torch or transformers", r["torch"] is False and "transformers" not in r["log"], r["log"])
ok("…it transcribes, and torch is still not imported", r["text"] == "play sanam re" and r["torch_after"] is False, f"{r['text']!r}, {r['log_after']}")
ok("…torch is not blocked for anything that imports it later", r["torch_importable"] is True)
r = load(NEEDS_TORCH="1")
ok("a version that cannot do without torch: loaded the usual way", r["model"] == "cpu" and "torch" in r["log"] and r["text"] == "play sanam re", f"{r['model']}, {r['log']}")
r = load(GPUS="1")
ok("an NVIDIA GPU is still used, without asking torch", r["model"] == "cuda" and GPU in r["log"] and r["torch"] is False, r["log"])
r = load(GPUS="1", FAIL_LOADS="cuda")
ok("…it cannot be loaded on it: the CPU, as before", r["model"] == "cpu" and r["log"][-2:] == [GPU, CPU], r["log"])
r = load(GPUS="1", GPU_BROKEN="1")
ok("…it loads but cannot run on it: the CPU", r["model"] == "cpu" and r["text"] == "play sanam re", f"{r['model']}, {r['text']!r}")
r = load(FAIL_FIRST="1")
ok("the first load failed: loaded at the first command, still without torch", r["model"] is None and r["text"] == "play sanam re" and r["torch_after"] is False, f"{r['text']!r}, {r['log_after']}")
r = load(without=("faster_whisper",))
ok("faster_whisper is not installed: said, and nothing hangs", r["model"] is None and "faster_whisper" in r["said"] and r["text"] is not None, r["said"].strip().splitlines()[-1][:120] if r["said"].strip() else "")

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
