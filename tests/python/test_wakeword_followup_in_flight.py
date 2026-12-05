"""
tests/python/test_wakeword_followup_in_flight.py
─────────────────────────────────────────────────────────────────────────────
A follow-up is not sent while the rest of it is still being turned into text.

Owner's PC, 2026-12-05 12:52:41. In the follow-up window the owner said one
sentence with a short pause: "…name three apps give the price" / "in
Pakistani rupees". Google STT takes 1–3 s per phrase. The first phrase's text
arrived, 0.8 s of quiet passed and it was sent, while the second phrase was
still with Google STT. The second became its own command, "please open
Pakistani rupe", and JARVIS opened Google.

The follow-up buffer now waits while a phrase is queued or being recognised
(_phrase_pending, as the unfinished wake command already does), up to a hard
limit.

  1. The owner's case, end to end: the consumer loop and the flush loop run
     together; the second phrase is slow to recognise. One command.
  2. A phrase being recognised: not sent; when its text comes, one command.
  3. A phrase recorded and still queued: not sent.
  4. Past the hard limit: sent anyway, so a stuck recognition never holds a
     command for ever.
  5. Nothing pending: sent after 0.8 s of quiet, as before.

Google STT and the bridge are stand-ins; no microphone or network.
"""
import asyncio
import json
import os
import sys
import time
import types


class Clip:
    """A recorded phrase: its text, and how long Google STT takes for it."""
    def __init__(self, text, delay):
        self.text = text
        self.delay = delay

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
        if isinstance(audio, Clip):
            time.sleep(audio.delay)
            return audio.text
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

class Bridge:
    """The bridge's side of the socket: what the listener sends."""
    open = True
    def __init__(self):
        self.sent = []
    async def send(self, msg):
        self.sent.append(json.loads(msg))
    def commands(self):
        return [m["payload"]["text"] for m in self.sent if m["type"] == "stt_result"]
    def wakes(self):
        return [m for m in self.sent if m["type"] == "wake_word"]

class Capture:
    def __init__(self):
        self.paused = 0
        self.is_listening = True
    def force_pause(self):
        self.paused += 1

def detector():
    det = wakeWords.WakeWordDetector()
    det._ws = Bridge()
    det._capture_thread = Capture()
    return det

def hear(det, text):
    HEARD["text"] = text
    asyncio.run(det._recognize(object()))

def wait_ends(det):
    """The wait runs out: what the listener's 0.3 s loop does then."""
    flush = getattr(det, "_flush_unfinished_if_due", None)
    if flush is None:
        return
    det._unfinished_until = 0.0
    asyncio.run(flush())


import time as _time

print("\n=== A follow-up waits for the rest still being recognised ===\n")

def quiet_for(det, seconds):
    """The follow-up buffer's last speech was `seconds` ago; the flush loop runs once."""
    det._last_speech_time = _time.time() - seconds
    async def one_round():
        try:
            await asyncio.wait_for(det._buffer_flusher(), 0.45)
        except asyncio.TimeoutError:
            pass
    asyncio.run(one_round())

FIRST = "ok so find the three best free note-taking apps for Windows success criteria name three apps give the price"
REST = "in Pakistani rupees"

# 1. End to end: both loops, the rest slow to recognise.
det = detector()
det._activate_context_capture(15)
det._running = True
det._audio_queue.put_nowait(Clip(FIRST, 0.1))
det._audio_queue.put_nowait(Clip(REST, 1.6))
async def both_loops():
    consumer = asyncio.create_task(det._consumer_loop())
    flusher = asyncio.create_task(det._buffer_flusher())
    await asyncio.sleep(3.6)
    det._running = False
    flusher.cancel()
    try:
        await flusher
    except asyncio.CancelledError:
        pass
    await consumer
asyncio.run(both_loops())
ok("1. the owner's sentence is one command", det._ws.commands() == [f"{FIRST} {REST}"], json.dumps(det._ws.commands()))

# 2. Being recognised.
det = detector()
det._activate_context_capture(15)
hear(det, FIRST)
det._recognizing = 1
quiet_for(det, 1.0)
ok("2. the rest is with Google STT: not sent after 1 s of quiet", det._ws.commands() == [], json.dumps(det._ws.commands()))
det._recognizing = 0
hear(det, REST)
quiet_for(det, 1.0)
ok("2. …its text joins it: one command", det._ws.commands() == [f"{FIRST} {REST}"], json.dumps(det._ws.commands()))

# 3. Still queued.
det = detector()
det._activate_context_capture(15)
hear(det, FIRST)
det._audio_queue.put_nowait(object())
quiet_for(det, 1.0)
ok("3. a phrase still queued: not sent", det._ws.commands() == [], json.dumps(det._ws.commands()))

# 4. Hard limit.
det = detector()
det._activate_context_capture(15)
hear(det, FIRST)
det._recognizing = 1
quiet_for(det, 20.0)
ok("4. past the hard limit: sent anyway", det._ws.commands() == [FIRST], json.dumps(det._ws.commands()))

# 5. Nothing pending.
det = detector()
det._activate_context_capture(15)
hear(det, "what time is it")
quiet_for(det, 1.0)
ok("5. nothing pending: sent after 0.8 s, as before", det._ws.commands() == ["what time is it"], json.dumps(det._ws.commands()))

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
