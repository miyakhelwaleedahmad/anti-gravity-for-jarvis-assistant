"""
tests/python/test_wakeword_connection_reset.py
─────────────────────────────────────────────────────────────────────────────
Owner's PC, 2026-12-30: "Recognition error: [WinError 10054] An existing
connection was forcibly closed by the remote host", twice in ten seconds. The
owner had spoken, and both phrases were lost: only sr.RequestError was treated
as a network failure, and a connection cut while the answer was read is none.

Fix: such a phrase is sent once more.

SpeechRecognition and websockets are replaced; no microphone or network.
"""
import asyncio
import http.client
import os
import sys
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))

sr = types.ModuleType("speech_recognition")
sr.UnknownValueError = type("UnknownValueError", (Exception,), {})
sr.RequestError = type("RequestError", (Exception,), {})
sr.WaitTimeoutError = type("WaitTimeoutError", (Exception,), {})
sr.AudioData = type("AudioData", (), {})
sr.Microphone = type("Microphone", (), {})

ANSWERS = []   # what Google does, in order: a text, or an exception
SENT = []      # the phrases it was given


class Recognizer:
    def recognize_google(self, audio, *a, **k):
        SENT.append(audio)
        answer = ANSWERS.pop(0)
        if isinstance(answer, Exception):
            raise answer
        return answer

    def recognize_sphinx(self, audio, *a, **k):
        raise AssertionError("the offline voice is not asked here")


sr.Recognizer = Recognizer
sys.modules["speech_recognition"] = sr
websockets = types.ModuleType("websockets")
websockets.exceptions = types.ModuleType("websockets.exceptions")
for name in ("ConnectionClosed", "WebSocketException"):
    setattr(websockets.exceptions, name, type(name, (Exception,), {}))
sys.modules["websockets"] = websockets
sys.modules["websockets.exceptions"] = websockets.exceptions

import wakeWords  # noqa: E402

wakeWords._SPHINX_AVAILABLE = False
passed = failed = 0


def check(label, condition, detail=""):
    global passed, failed
    if condition:
        passed += 1
        print(f"  PASS: {label}")
    else:
        failed += 1
        print(f"  FAIL: {label} ({detail})")


def hears(*answers):
    """What becomes of one phrase, and how often it was sent."""
    ANSWERS[:] = answers
    SENT.clear()
    phrase = object()
    text = asyncio.run(DETECTOR._transcribe(phrase))
    assert all(sent is phrase for sent in SENT)
    return text, len(SENT)


DETECTOR = wakeWords.WakeWordDetector()

print("\n=== A phrase whose connection was cut is sent once more ===\n")
CUT = ConnectionResetError(10054, "An existing connection was forcibly closed by the remote host")
for name, cut in (
    ("reset (WinError 10054)", CUT),
    ("aborted", ConnectionAbortedError(10053, "aborted")),
    ("closed without an answer", http.client.RemoteDisconnected("Remote end closed connection")),
):
    got = hears(cut, "jarvis open notepad")
    check(f"{name}: the phrase is heard after all", got == ("jarvis open notepad", 2), got)

got = hears(CUT, CUT, "never")
check("cut twice: given up, not tried for ever", got == (None, 2), got)
got = hears(CUT, sr.UnknownValueError())
check("cut, then not understood: silence, and no error", got == (None, 2), got)
got = hears(CUT, sr.RequestError("no internet"))
check("cut, then no internet: skipped", got == (None, 2), got)

print("\n--- As before ---")
got = hears("jarvis stop")
check("a good answer is asked for once", got == ("jarvis stop", 1), got)
got = hears(sr.UnknownValueError())
check("what is not understood is not sent again", got == (None, 1), got)
got = hears(sr.RequestError("no internet"))
check("no internet is not tried again", got == (None, 1), got)
got = hears(ValueError("something else"))
check("another error is not tried again", got == (None, 1), got)

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
