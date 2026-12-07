"""
tests/python/test_tts_offline_freeze.py
─────────────────────────────────────────────────────────────────────────────
Owner's PC, 2026-12-07 18:28: edge-tts timed out twice (the internet had
dropped), the offline voice pyttsx3 then hung for its full 20 s, and the
Windows voice spoke after that. The mic was off for 85 s. The next phrase
would have tried pyttsx3 again (a new engine, 12.8 s to start on that PC).

  1. A voice that freezes (hits its time limit) is skipped for
     JARVIS_TTS_OFFLINE_SKIP_S; the next phrases go straight to the next voice.
  2. After the skip it is tried again; an answer from it ends the skip.
  3. The Windows voice timing out counts as frozen too.
  4. A quick failure is not a freeze: the voice is tried again next phrase.
  5. JARVIS_TTS_OFFLINE_SKIP_S=0 turns the skip off.
  6. Each offline voice's time is logged, so a shorter limit can be chosen
     from real numbers later.

Runs without edge-tts, pygame, pyttsx3, PowerShell, websockets or the network.
"""
import asyncio
import json
import logging
import os
import subprocess
import sys
import threading
import time
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))
os.environ["JARVIS_TTS_EDGE_TIMEOUT"] = "0.1"
os.environ["JARVIS_TTS_EDGE_RETRY_TIMEOUT"] = "0.1"
os.environ["JARVIS_TTS_FALLBACK_TIMEOUT"] = "0.3"
os.environ["JARVIS_TTS_OFFLINE_SKIP_S"] = "1"
sys.modules.setdefault("websockets", types.ModuleType("websockets"))

passed = failed = 0


def ok(label, condition, detail=""):
    global passed, failed
    if condition:
        print(f"  PASS: {label}" + (f" ({detail})" if detail else ""))
        passed += 1
    else:
        print(f"  FAIL: {label}" + (f" ({detail})" if detail else ""))
        failed += 1


class Communicate:   # stand-in edge-tts: refused, so the offline voices speak
    def __init__(self, *a, **k):
        pass

    async def save(self, path):
        raise RuntimeError("403, message='Invalid response status'")


edge = types.ModuleType("edge_tts")
edge.Communicate = Communicate
sys.modules["edge_tts"] = edge


class Music:
    def load(self, path): pass
    def play(self): pass
    def get_busy(self): return False
    def unload(self): pass
    def stop(self): pass


class Mixer:
    music = Music()
    def init(self): pass
    def get_init(self): return (44100, -16, 2)


pg = types.ModuleType("pygame")
pg.mixer = Mixer()
sys.modules["pygame"] = pg

# Stand-in pyttsx3: writes audio, or hangs in runAndWait while FREEZE is set.
FREEZE = {"on": True}
RELEASE = threading.Event()
P = {"engines": 0, "phrases": 0}


class FakeEngine:
    def __init__(self):
        self.path = ""

    def save_to_file(self, text, path):
        P["phrases"] += 1
        self.path = path

    def runAndWait(self):
        if FREEZE["on"]:
            RELEASE.wait()   # hangs, as on the PC
            return
        with open(self.path, "wb") as f:
            f.write(b"RIFF audio")


def _init():
    P["engines"] += 1
    return FakeEngine()


fake = types.ModuleType("pyttsx3")
fake.init = _init
sys.modules["pyttsx3"] = fake

import tts  # noqa: E402

# Stand-in PowerShell for the Windows voice.
SAPI = {"mode": "ok", "runs": 0}


def fake_run(cmd, capture_output=True, timeout=None, creationflags=0):
    SAPI["runs"] += 1
    if SAPI["mode"] == "hang":
        raise subprocess.TimeoutExpired(cmd, timeout)
    if SAPI["mode"] == "error":
        return types.SimpleNamespace(returncode=1, stderr=b"no voice installed")
    script = cmd[-1]
    import base64, re
    blob = re.findall(r"FromBase64String\('([^']+)'\)", script)[0]
    with open(base64.b64decode(blob).decode("utf-8"), "wb") as f:
        f.write(b"RIFF audio")
    return types.SimpleNamespace(returncode=0, stderr=b"")


tts.subprocess.run = fake_run


class Lines(logging.Handler):
    def __init__(self):
        super().__init__()
        self.lines = []

    def emit(self, record):
        self.lines.append(record.getMessage())


lines = Lines()
tts.log.addHandler(lines)


class FakeWS:
    def __init__(self):
        self.sent = []

    async def send(self, raw):
        self.sent.append(json.loads(raw))


def engine(voices):
    e = tts.TTSEngine()
    e.websocket = FakeWS()
    e._mixer_available = e._mixer_initialized = True
    e._pygame = pg
    e._fallback_engines = voices
    return e


async def say(e, text):
    e.websocket.sent.clear()
    e._end_sent_for_current_item = False
    e._turn_engine = ""
    started = time.monotonic()
    await e.speak(text)
    took = time.monotonic() - started
    await e._send_speaking_end("queue_empty", force=True)
    ends = [m["payload"] for m in e.websocket.sent if m["type"] == "speaking_end"]
    return (ends[-1] if ends else {}), took


PHRASE = "On it, sir. The Research Agent is working on it in the background."


async def scenarios():
    print("\n=== An offline voice that froze is not tried again for a while ===\n")
    pyttsx3 = ("pyttsx3", tts._speak_pyttsx3)
    sapi = ("windows-sapi", tts._speak_windows_sapi)

    # 1, 6: pyttsx3 freezes, the Windows voice speaks; the next phrase skips pyttsx3.
    e = engine([pyttsx3, sapi])
    end, took = await say(e, PHRASE)
    ok("1. pyttsx3 froze; the Windows voice spoke the phrase", end.get("engine") == "windows-sapi" and SAPI["runs"] == 1, f"{end}, {took:.2f}s")
    before = dict(P)
    lines.lines.clear()
    end, took = await say(e, "Second phrase.")
    ok("1. the next phrase does not try pyttsx3 again (no new engine, no phrase)", P == before, f"before {before}, after {P}")
    ok("1. …and goes straight to the Windows voice, without the frozen voice's wait", end.get("engine") == "windows-sapi" and took < 0.25, f"{end}, {took:.2f}s")
    ok("6. each offline voice's time is logged", any("windows-sapi wrote" in l and " in " in l for l in lines.lines), json.dumps([l for l in lines.lines if "Offline voice" in l]))

    # 2: after the skip, pyttsx3 is tried again; an answer ends the skip.
    time.sleep(1.1)
    FREEZE["on"] = False
    end, _ = await say(e, "Third phrase.")
    ok("2. after the skip pyttsx3 is tried again, and speaks", end.get("engine") == "pyttsx3", str(end))
    end, _ = await say(e, "Fourth phrase.")
    ok("2. …and stays first", end.get("engine") == "pyttsx3", str(end))

    # 3: the Windows voice timing out counts as frozen.
    def good(text, path):
        with open(path, "wb") as f:
            f.write(b"RIFF audio")
        return True

    SAPI.update(mode="hang", runs=0)
    e = engine([sapi, ("good", good)])
    await say(e, PHRASE)
    end, _ = await say(e, "Second phrase.")
    ok("3. the Windows voice timing out is skipped next phrase", SAPI["runs"] == 1 and end.get("engine") == "good", f"runs {SAPI['runs']}, {end}")

    # 4: a quick failure is not a freeze.
    SAPI.update(mode="error", runs=0)
    e = engine([sapi, ("good", good)])
    await say(e, PHRASE)
    await say(e, "Second phrase.")
    ok("4. a quick failure is not a freeze: the voice is tried again", SAPI["runs"] == 2, f"runs {SAPI['runs']}")

    # 5: the setting 0 turns the skip off.
    SAPI.update(mode="hang", runs=0)
    saved = getattr(tts, "TTS_OFFLINE_SKIP_S", None)
    tts.TTS_OFFLINE_SKIP_S = 0
    e = engine([sapi, ("good", good)])
    await say(e, PHRASE)
    await say(e, "Second phrase.")
    ok("5. JARVIS_TTS_OFFLINE_SKIP_S=0: the frozen voice is tried each phrase", SAPI["runs"] == 2, f"runs {SAPI['runs']}")
    tts.TTS_OFFLINE_SKIP_S = saved


asyncio.run(scenarios())
RELEASE.set()
print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
