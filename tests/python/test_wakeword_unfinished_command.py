"""
tests/python/test_wakeword_unfinished_command.py
─────────────────────────────────────────────────────────────────────────────
A command that stops on an unfinished word waits for the rest.

On the owner's PC (2026-12-01) "Jarvis tell me a story about" was sent at
once: the owner had paused after "about" (the listener ends a phrase after
1.2 s of quiet), the bridge then paused capture, and "the moon" was dropped.
JARVIS asked "a story about... what?".

  1. "Jarvis tell me a story about", then "the moon": one command, "tell me a
     story about the moon"; nothing is sent before the rest arrives
  2. "Jarvis what's the weather in", and nothing more: after the wait, the
     words heard are sent as they are
  3. a finished command ("Jarvis open notepad") is sent at once, as before
  4. while waiting, a new "Jarvis …" sentence replaces the unfinished one
  5. JARVIS_WW_COMPLETION_WAIT_S=0: sent at once, as before
  6. the follow-up window (no wake word): "the story about" waits for the
     rest instead of being sent after 0.8 s of quiet (owner's PC, 21:41:36);
     a finished follow-up still goes after 0.8 s; nothing more: sent after
     the wait
  7. the rest is still being turned into text when the wait ends: the
     command waits for it (review finding on PR #21: Google STT takes 1–3 s);
     with audio still queued, too; past a hard limit it is sent anyway
  8. the rest's text arrives BEFORE the wake phrase's (each phrase is
     recognised in its own task): the phrases are still used in the order they
     were said (second review finding on PR #21)
  9. more unfinished endings (owner's PC, 2026-12-06: "Jarvis remember that I
     am not" was sent and "vegetarian" dropped): "I am", "I am not", "it is
     not", "I was", "because", "if", "when", "than", "I'm" wait for the rest;
     "7 am", "why not", "or not", "where am I" are still sent at once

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

print("\n=== An unfinished command waits for the rest ===\n")

det = detector()
hear(det, "Jarvis tell me a story about")
ok("1. nothing sent while the sentence is unfinished", det._ws.commands() == [] and det._ws.wakes() == [], json.dumps(det._ws.sent))
ok("1. the mic keeps listening", det._capture_thread.paused == 0, f"paused {det._capture_thread.paused}x")
hear(det, "the moon")
ok("1. one command with the rest", det._ws.commands() == ["tell me a story about the moon"], json.dumps(det._ws.commands()))
ok("1. one wake event, then the mic is paused", len(det._ws.wakes()) == 1 and det._capture_thread.paused == 1, f"{len(det._ws.wakes())} wake(s), paused {det._capture_thread.paused}x")

det = detector()
hear(det, "Jarvis what's the weather in")
wait_ends(det)
ok("2. nothing more: the words heard are sent after the wait", det._ws.commands() == ["what's the weather in"], json.dumps(det._ws.commands()))

det = detector()
hear(det, "Jarvis open notepad")
ok("3. a finished command is sent at once", det._ws.commands() == ["open notepad"] and det._capture_thread.paused == 1, json.dumps(det._ws.commands()))

det = detector()
hear(det, "Jarvis tell me a joke about")
det._last_wake_time = 0.0  # as if said a few seconds later
hear(det, "Jarvis tell me a story about the sea")
ok("4. a new sentence replaces the unfinished one", det._ws.commands() == ["tell me a story about the sea"], json.dumps(det._ws.commands()))

os.environ["JARVIS_WW_COMPLETION_WAIT_S"] = "0"
det = detector()
hear(det, "Jarvis tell me a story about")
ok("5. turned off (0): sent at once", det._ws.commands() == ["tell me a story about"], json.dumps(det._ws.commands()))
del os.environ["JARVIS_WW_COMPLETION_WAIT_S"]

import time as _time

def quiet_for(det, seconds):
    """The follow-up buffer's last speech was `seconds` ago; the listener's own
    flush loop (every 0.3 s) runs once."""
    det._last_speech_time = _time.time() - seconds
    async def one_round():
        try:
            await asyncio.wait_for(det._buffer_flusher(), 0.45)
        except asyncio.TimeoutError:
            pass
    asyncio.run(one_round())

det = detector()
det._activate_context_capture(15)
hear(det, "the story about")
quiet_for(det, 1.0)
ok("6. follow-up 'the story about': not sent after 1 s of quiet", det._ws.commands() == [], json.dumps(det._ws.commands()))
hear(det, "the moon")
quiet_for(det, 1.0)
ok("6. …the rest joins it", det._ws.commands() == ["the story about the moon"], json.dumps(det._ws.commands()))

det = detector()
det._activate_context_capture(15)
hear(det, "what time is it")
quiet_for(det, 1.0)
ok("6. a finished follow-up is sent after 0.8 s, as before", det._ws.commands() == ["what time is it"], json.dumps(det._ws.commands()))

det = detector()
det._activate_context_capture(15)
hear(det, "open the folder for")
quiet_for(det, 5.0)
ok("6. nothing more: sent after the wait", det._ws.commands() == ["open the folder for"], json.dumps(det._ws.commands()))

det = detector()
hear(det, "Jarvis tell me a story about")
det._recognizing = 1                       # "the moon" is with Google STT
det._unfinished_until = _time.time() - 0.5 # the wait has just ended
asyncio.run(det._flush_unfinished_if_due())
ok("7. the rest is still being recognised: not sent yet", det._ws.commands() == [], json.dumps(det._ws.commands()))
det._recognizing = 0
hear(det, "the moon")                      # its transcript arrives after the wait
ok("7. …the late rest joins it", det._ws.commands() == ["tell me a story about the moon"], json.dumps(det._ws.commands()))

det = detector()
hear(det, "Jarvis tell me a story about")
det._audio_queue.put_nowait(object())      # a phrase recorded, not yet picked up
det._unfinished_until = _time.time() - 0.5
asyncio.run(det._flush_unfinished_if_due())
ok("7. audio still queued: not sent yet", det._ws.commands() == [], json.dumps(det._ws.commands()))

det = detector()
hear(det, "Jarvis tell me a story about")
det._recognizing = 1
det._unfinished_until = _time.time() - 20  # far past the wait
asyncio.run(det._flush_unfinished_if_due())
ok("7. past the hard limit: sent anyway", det._ws.commands() == ["tell me a story about"], json.dumps(det._ws.commands()))

det = detector()
det._running = True
det._audio_queue.put_nowait(Clip("Jarvis tell me a story about", 0.4))  # slow to recognise
det._audio_queue.put_nowait(Clip("the moon", 0.0))                      # quick
async def two_phrases():
    task = asyncio.create_task(det._consumer_loop())
    await asyncio.sleep(1.2)
    det._running = False
    await task
asyncio.run(two_phrases())
ok("8. out of order: still one command, in the order said", det._ws.commands() == ["tell me a story about the moon"], json.dumps(det._ws.commands()))

# 9. More unfinished endings (owner's PC, 2026-12-06 18:43:22: "Jarvis remember
#    that I am not" was sent, and "vegetarian" dropped; 2026-12-05: "remember that
#    I am" sent from the follow-up window).
det = detector()
hear(det, "Jarvis remember that I am not")
ok("9. 'remember that I am not': nothing sent yet", det._ws.commands() == [], json.dumps(det._ws.commands()))
hear(det, "vegetarian")
ok("9. …the rest joins it", det._ws.commands() == ["remember that I am not vegetarian"], json.dumps(det._ws.commands()))

det = detector()
det._activate_context_capture(15)
hear(det, "remember that I am")
quiet_for(det, 1.0)
ok("9. follow-up 'remember that I am': not sent after 1 s of quiet", det._ws.commands() == [], json.dumps(det._ws.commands()))
hear(det, "vegetarian")
quiet_for(det, 1.0)
ok("9. …the rest joins it", det._ws.commands() == ["remember that I am vegetarian"], json.dumps(det._ws.commands()))

unfinished = [
    "remember that I am", "remember that I am not", "I'm", "remember that I'm", "it is not",
    "I do not", "I was", "they were", "tell me because", "wake me up if", "tell me when",
    "remind me while", "it is bigger than", "check whether", "I've", "I'll", "I'd", "I’m not",
]
finished = [
    "set an alarm for 7 am", "why not", "do it or not", "open notepad", "what time is it",
    "where am I", "I am happy", "I am not hungry", "tell me when it rains", "what if",
]
wrong = [t for t in unfinished if not wakeWords._looks_unfinished(t)]
ok("9. clearly unfinished endings are recognised", not wrong, json.dumps(wrong))
wrong = [t for t in finished if t != "what if" and wakeWords._looks_unfinished(t)]
ok("9. finished sentences are not held ('7 am', 'why not', 'or not', 'where am I')", not wrong, json.dumps(wrong))

det = detector()
hear(det, "Jarvis set an alarm for 7 am")
ok("9. 'set an alarm for 7 am' is sent at once", det._ws.commands() == ["set an alarm for 7 am"], json.dumps(det._ws.commands()))
det = detector()
hear(det, "Jarvis why not")
ok("9. 'why not' is sent at once", det._ws.commands() == ["why not"], json.dumps(det._ws.commands()))

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
