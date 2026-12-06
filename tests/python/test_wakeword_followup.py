"""
tests/python/test_wakeword_followup.py
─────────────────────────────────────────────────────────────────────────────
BUG-3: follow-ups without the wake word were dropped in silence.

NodeBridge opens the follow-up window (context_active) when the reply is
handed to TTS, often before speech starts. With a slow voice the window ran
out while JARVIS was still talking, and Google STT's clear transcripts of
what the owner said next ("why you are not responding to my voice") were
neither routed nor logged.

  1. A window nobody used yet reopens in full when the mic resumes after
     the reply.
  2. While the owner keeps talking, each follow-up keeps the window open.
  3. A clear sentence outside the window is logged as ignored, not dropped
     silently.
  4. A wake word uses the window up: a later resume does not reopen it.
  5. Background speech: phrases heard extend the window only up to 30 s
     after it opened (talk nearby kept it open for good).
  6. Follow-ups are sent labelled via: follow_up; "Jarvis ..." commands not.
  7. Each phrase's loudness is measured; follow-ups log it as a share of the
     owner's last "Jarvis" phrase; JARVIS_FOLLOWUP_MIN_LEVEL (off by
     default) ignores quieter ones.
  8. The local recogniser stays English-only (no language passed).

Google STT is replaced; no microphone or network.
"""
import asyncio
import logging
import os
import sys
import time
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))

sr = types.ModuleType("speech_recognition")
class _Err(Exception): pass
sr.UnknownValueError = type("UnknownValueError", (_Err,), {})
sr.RequestError = type("RequestError", (_Err,), {})
sr.WaitTimeoutError = type("WaitTimeoutError", (_Err,), {})
sr.AudioData = object
sr.Microphone = object
HEARD = {"text": ""}
class Recognizer:
    def __init__(self, *a, **k):
        self.energy_threshold = 300
    def recognize_google(self, audio):
        return HEARD["text"]
sr.Recognizer = Recognizer
sys.modules["speech_recognition"] = sr
ws = types.ModuleType("websockets")
wse = types.ModuleType("websockets.exceptions")
wse.ConnectionClosed = type("ConnectionClosed", (Exception,), {})
wse.WebSocketException = type("WebSocketException", (Exception,), {})
ws.exceptions = wse
sys.modules["websockets"] = ws
sys.modules["websockets.exceptions"] = wse

import wakeWords  # noqa: E402

passed = failed = 0
def ok(label, condition, detail=""):
    global passed, failed
    print(f"  {'PASS' if condition else 'FAIL'}: {label}" + (f" ({detail})" if detail else ""))
    if condition:
        passed += 1
    else:
        failed += 1

records = []
class Grab(logging.Handler):
    def emit(self, record):
        records.append(record.getMessage())
wakeWords.log.addHandler(Grab())
wakeWords.log.setLevel(logging.DEBUG)

def hear(det, text):
    HEARD["text"] = text
    records.clear()
    asyncio.run(det._recognize(object()))
    return list(records)

print("\n=== Wake word follow-up window (BUG-3) ===\n")
det = wakeWords.WakeWordDetector()

# 1. Window opened while the reply is still being synthesised, then it runs out.
det._activate_context_capture(2)
det.active_until = time.time() - 5          # the slow voice took longer than the window
det._reopen_unused_context()                 # the mic resumes after the reply
ok("an unused window reopens in full after the reply", det.active_until > time.time() + 1.5, f"{det.active_until - time.time():.1f}s")

# 2. Follow-ups keep it open.
before = det.active_until
time.sleep(0.2)
logs = hear(det, "change the song to Sanam Re")
ok("a follow-up inside the window is taken (Context chunk)", any("Context chunk" in m for m in logs), str(logs))
ok("…and keeps the window open (conversation mode)", det.active_until > before, f"{det.active_until - before:.2f}s later")
det._reopen_unused_context()
ok("a window that was used is not reopened on the next resume", det.active_until < time.time() + 2.5)

# 3. Outside the window: logged, not silent.
det.active_until = time.time() - 3
logs = hear(det, "why you are not responding to my voice")
ok("a clear sentence outside the window is logged as ignored", any(m.startswith("Ignored (no wake word") and "why you are not responding" in m for m in logs), str(logs))

# 4. A wake word uses the window up.
det2 = wakeWords.WakeWordDetector()
det2._activate_context_capture(2)
det2._send_wake_event = lambda *a, **k: asyncio.sleep(0)
det2.active_until = time.time() - 1
hear(det2, "jarvis")
det2._reopen_unused_context()
ok("after a wake word, the old window is not reopened", det2.active_until < time.time())

# ── Background speech (owner's PC, 2026-12-06: "the tranco mein" from the room became
#    a web search; every phrase heard kept the window open, so talk nearby kept it open).
import json as _json
from array import array as _array

class Bridge:
    open = True
    def __init__(self):
        self.sent = []
    async def send(self, msg):
        self.sent.append(_json.loads(msg))
    def results(self):
        return [m["payload"] for m in self.sent if m["type"] == "stt_result"]

class Capture:
    def __init__(self):
        self.paused = 0
        self.is_listening = True
    def force_pause(self):
        self.paused += 1

class Audio:
    """A phrase of a given loudness: 1 s of 16-bit samples at 16 kHz."""
    def __init__(self, amplitude):
        self.amplitude = amplitude
    def get_raw_data(self, convert_rate=None, convert_width=None):
        return _array("h", [self.amplitude if i % 2 else -self.amplitude for i in range(16000)]).tobytes()

def hear_at(det, text, amplitude):
    HEARD["text"] = text
    records.clear()
    asyncio.run(det._recognize(Audio(amplitude)))
    return list(records)

def flush_round(det):
    det._last_speech_time = time.time() - 1.0
    async def one_round():
        try:
            await asyncio.wait_for(det._buffer_flusher(), 0.45)
        except asyncio.TimeoutError:
            pass
    asyncio.run(one_round())

def detector():
    d = wakeWords.WakeWordDetector()
    d._ws = Bridge()
    d._capture_thread = Capture()
    return d

# 5. The window is capped: phrases heard extend it only up to 30 s after it opened.
d = detector()
d._activate_context_capture(15)
d._context_opened_at = time.time() - 25      # opened 25 s ago; talk nearby since
hear(d, "and then they went to the market")
ok("5. a phrase late in the window extends it only to the 30 s cap", d.active_until <= time.time() + 5.5, f"{d.active_until - time.time():.1f}s left")
d._context_opened_at = time.time() - 31
d.active_until = time.time() - 0.5
logs = hear(d, "and the price was very high")
ok("5. past the cap, speech without the wake word is ignored", any(m.startswith("Ignored (no wake word") for m in logs), str(logs))
d = detector()
d._activate_context_capture(40)              # a longer window than the cap keeps its own length
d._context_opened_at = time.time() - 20
hear(d, "keep going with the list")
ok("5. a window longer than the cap is not cut below its own length", d.active_until >= time.time() + 15, f"{d.active_until - time.time():.1f}s left")
d = detector()
d._activate_context_capture(15)
d.active_until = time.time() - 5
d._context_opened_at = time.time() - 100
d._reopen_unused_context()
ok("5. a window reopened after the reply counts its cap from then", d._context_opened_at > time.time() - 1)

# 6. Follow-ups are labelled; "Jarvis ..." commands are not.
d = detector()
d._activate_context_capture(15)
hear(d, "what time is it")
flush_round(d)
ok("6. a follow-up is sent with via: follow_up", d._ws.results() == [{"text": "what time is it", "via": "follow_up"}], _json.dumps(d._ws.results()))
d = detector()
hear(d, "Jarvis open notepad")
ok("6. a 'Jarvis ...' command has no follow-up label", d._ws.results() == [{"text": "open notepad"}], _json.dumps(d._ws.results()))

# 7. Loudness: measured against the owner's last "Jarvis" phrase; off by default.
os.environ.pop("JARVIS_FOLLOWUP_MIN_LEVEL", None)
d = detector()
logs = hear_at(d, "Jarvis open notepad", 8000)
ok("7. the level of the owner's 'Jarvis' phrase is kept", abs((d._owner_level or 0) - 8000) < 1, f"{d._owner_level}")
d._activate_context_capture(15)
logs = hear_at(d, "the tranco mein", 1000)
ok("7. a follow-up logs its level as a share of the owner's", any("Context chunk" in m and "level 12% of your last" in m for m in logs), str(logs))
ok("7. off by default: a quiet follow-up is not rejected", d._speech_buffer == ["the tranco mein"], str(d._speech_buffer))
os.environ["JARVIS_FOLLOWUP_MIN_LEVEL"] = "0.4"
d._speech_buffer = []
logs = hear_at(d, "what is the weather today", 1000)
ok("7. with a minimum set: a quiet follow-up is ignored", d._speech_buffer == [] and any("too quiet" in m for m in logs), str(logs))
logs = hear_at(d, "and tomorrow", 7000)
ok("7. …a follow-up as loud as the owner is taken", d._speech_buffer == ["and tomorrow"], str(d._speech_buffer))
d2 = detector()
d2._activate_context_capture(15)
hear_at(d2, "no reference yet", 500)
ok("7. with no 'Jarvis' level known yet, nothing is rejected", d2._speech_buffer == ["no reference yet"], str(d2._speech_buffer))
os.environ.pop("JARVIS_FOLLOWUP_MIN_LEVEL", None)

# 8. The local recogniser stays English-only: no language is passed to Google STT.
src = open(os.path.join(ROOT, "voice", "wakeWords.py"), encoding="utf-8").read()
ok("8. Google STT is called without a language setting (English, as before)", "recognize_google, audio)" in src and "language=" not in src)

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
