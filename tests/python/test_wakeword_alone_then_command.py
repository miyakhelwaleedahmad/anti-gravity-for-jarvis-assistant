"""
tests/python/test_wakeword_alone_then_command.py
─────────────────────────────────────────────────────────────────────────────
A command said right after a lone "Jarvis" is the command.

On the owner's PC (2026-12-03 19:20:41) "Jarvis", a short pause, then "I can't
sleep tell me a story": the lone "Jarvis" was sent first, the mic went to STT,
and the command (already recorded by the wake-word listener) was dropped. STT
heard nothing for 5 s and the owner had to say it all again.

  1. "Jarvis" while the next phrase is still being recognised: nothing is sent
     yet; the phrase comes → one wake event with the command
  2. "Jarvis" with nothing recorded yet (the command still being said, owner's
     PC 20:23:52): the wake listener keeps listening up to
     JARVIS_WW_WAKE_ALONE_WAIT_S (default 6 s) and takes the next phrase as
     the command; nothing said → the wake word alone, STT listens; 0 = as before
  3. "Jarvis", the pending phrase turns out to be nothing (noise): the wake
     word is sent alone once nothing is pending (as before)
  4. the two phrases recognised in the other order (the command is quicker):
     still one command, in the order said
  5. the pending phrase is a new "Jarvis …" sentence: that sentence is the
     command

Google STT and the bridge are stand-ins; no microphone or network.
"""
import asyncio
import json
import os
import sys
import time
import types


class Clip:
    """A recorded phrase: its text (None: nothing understood), and how long Google STT takes."""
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
            if audio.text is None:
                raise sr.UnknownValueError()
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
    det._ws_open = lambda: True
    return det

def hear(det, text):
    HEARD["text"] = text
    asyncio.run(det._recognize(object()))

def flush(det):
    asyncio.run(det._flush_unfinished_if_due())

def has_command(wake):
    p = wake.get("payload", wake)
    return bool(p.get("has_command"))

def consume(det, clips, seconds=1.2):
    """The listener's two loops, as in run(): the consumer picks up recorded
    phrases (each recognised in its own task), the flusher (every 0.3 s) sends
    what waited long enough."""
    det._running = True
    for c in clips:
        det._audio_queue.put_nowait(c)
    async def run():
        task = asyncio.create_task(det._consumer_loop())
        flusher = asyncio.create_task(det._buffer_flusher())
        await asyncio.sleep(seconds)
        det._running = False
        await task
        flusher.cancel()
        try:
            await flusher
        except (asyncio.CancelledError, Exception):
            pass
    asyncio.run(run())

print("\n=== A command right after a lone 'Jarvis' is the command ===\n")

# 1. The owner's case: the command is being recognised when "Jarvis" is handled.
det = detector()
det._recognizing = 1                      # "I can't sleep tell me a story" is with Google STT
hear(det, "Jarvis")
det._recognizing = 0
ok("1. 'Jarvis' with the next phrase pending: nothing sent yet", det._ws.sent == [] and det._capture_thread.paused == 0, json.dumps(det._ws.sent))
hear(det, "I can't sleep tell me a story")
ok("1. …the phrase is the command", det._ws.commands() == ["I can't sleep tell me a story"], json.dumps(det._ws.commands()))
ok("1. …one wake event, with a command; the mic is paused once", len(det._ws.wakes()) == 1 and has_command(det._ws.wakes()[0]) and det._capture_thread.paused == 1, json.dumps(det._ws.wakes()))

# 2. Nothing recorded yet (owner's PC, 2026-12-03 20:23:52: the command was still
#    being said when "Jarvis" was handled). The wake listener keeps listening.
det = detector()
hear(det, "Jarvis")
ok("2. 'Jarvis' with nothing recorded yet: nothing sent, the mic stays with the wake listener", det._ws.sent == [] and det._capture_thread.paused == 0, json.dumps(det._ws.sent))
hear(det, "I can't sleep tell me a story")
ok("2. …the command said a moment later is the command", det._ws.commands() == ["I can't sleep tell me a story"] and len(det._ws.wakes()) == 1 and has_command(det._ws.wakes()[0]), json.dumps(det._ws.sent))

det = detector()
hear(det, "Jarvis")
flush(det)                                  # the listener's loop, before the wait is over
ok("2. still within the wait: nothing sent", det._ws.sent == [], json.dumps(det._ws.sent))
det._unfinished_until = time.time() - 0.1   # the wait is over, nothing was said
flush(det)
ok("2. nothing said within the wait: the wake word goes alone, the mic is freed for STT", len(det._ws.wakes()) == 1 and not has_command(det._ws.wakes()[0]) and det._ws.commands() == [] and det._capture_thread.paused == 1, json.dumps(det._ws.sent))

os.environ["JARVIS_WW_WAKE_ALONE_WAIT_S"] = "0"
det = detector()
hear(det, "Jarvis")
ok("2. JARVIS_WW_WAKE_ALONE_WAIT_S=0: sent alone at once, as before", len(det._ws.wakes()) == 1 and not has_command(det._ws.wakes()[0]) and det._capture_thread.paused == 1, json.dumps(det._ws.sent))
del os.environ["JARVIS_WW_WAKE_ALONE_WAIT_S"]

# 3. The pending phrase is nothing.
det = detector()
det._recognizing = 1
hear(det, "Jarvis")
det._recognizing = 0                      # Google STT understood nothing
det._unfinished_until = time.time() - 0.1  # and the wait is over
flush(det)
ok("3. the pending phrase was noise: the wake word is sent alone", len(det._ws.wakes()) == 1 and not has_command(det._ws.wakes()[0]) and det._ws.commands() == [], json.dumps(det._ws.sent))

# 4. Recognised out of order, through the real consumer loop.
det = detector()
consume(det, [Clip("Jarvis", 0.4), Clip("I can't sleep tell me a story", 0.0)])
ok("4. out of order: one command, in the order said", det._ws.commands() == ["I can't sleep tell me a story"] and len(det._ws.wakes()) == 1, json.dumps(det._ws.sent))

# 4b. Through the loop, the second phrase is noise (a 0.5 s wait here).
os.environ["JARVIS_WW_WAKE_ALONE_WAIT_S"] = "0.5"
det = detector()
consume(det, [Clip("Jarvis", 0.0), Clip(None, 0.3)], seconds=1.5)
del os.environ["JARVIS_WW_WAKE_ALONE_WAIT_S"]
ok("4. through the loop, noise after 'Jarvis': the wake word alone", len(det._ws.wakes()) == 1 and not has_command(det._ws.wakes()[0]) and det._ws.commands() == [], json.dumps(det._ws.sent))

# 5. The pending phrase is a new wake sentence.
det = detector()
det._recognizing = 1
hear(det, "Jarvis")
det._recognizing = 0
det._last_wake_time = 0.0                 # as if said a few seconds later
hear(det, "Jarvis open notepad")
ok("5. a new 'Jarvis …' sentence: that is the command", det._ws.commands() == ["open notepad"] and len(det._ws.wakes()) == 1, json.dumps(det._ws.sent))

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
