"""
tests/python/test_wakeword_answer_before_name.py
─────────────────────────────────────────────────────────────────────────────
An answer said before the wake word: "approved Jarvis".

Owner's PC (2026-12-05/06): asked to approve, the owner said "approved
Jarvis". The wake listener keeps only the words after the wake word, so
"approved" was dropped and JARVIS acted on "Jarvis" alone. The approval gate
already takes "approved jarvis" (security/approvalRequest.ts strips a
trailing "jarvis"); the word never reached it.

Owner-approved rule (2026-12-07), voice/wakeWords.py:
  1. Nothing after the wake word, and the words before it in the same phrase
     are only an answer word (approve, approved, confirm, yes, no, deny,
     cancel, stop): that word is the command.
  2. Any other words before the wake word are not used ("play music Jarvis"
     is the wake word alone, as before), so background talk is not sent.
  3. Words after the wake word work as before ("Jarvis, open notepad").

Google STT and the bridge are stand-ins; no microphone or network.
"""
import asyncio
import json
import os
import sys
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))
# The wake word alone is sent at once here (no wait for a command), so its message is checked directly.
os.environ["JARVIS_WW_WAKE_ALONE_WAIT_S"] = "0"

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

class Bridge:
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

def heard(text):
    det = wakeWords.WakeWordDetector()
    det._ws = Bridge()
    det._capture_thread = Capture()
    det._ws_open = lambda: True
    HEARD["text"] = text
    asyncio.run(det._recognize(object()))
    return det._ws

print("\n=== An answer said before the wake word ===\n")

# 1. The answer words.
for said, want in [("approved Jarvis", "approved"), ("approve Jarvis", "approve"), ("Approved, Jarvis.", "Approved"),
                   ("yes Jarvis", "yes"), ("no Jarvis", "no"), ("stop Jarvis", "stop"), ("cancel jarvis", "cancel")]:
    b = heard(said)
    ok(f'1. "{said}" sends "{want}" as the command', b.commands() == [want] and len(b.wakes()) == 1, f"commands {b.commands()}, wakes {len(b.wakes())}")

# 2. Other words before the wake word are not used.
for said in ["play music Jarvis", "and then Jarvis", "the price was high Jarvis", "Jarvis"]:
    b = heard(said)
    ok(f'2. "{said}": the wake word alone, as before (nothing sent as a command)', b.commands() == [] and len(b.wakes()) == 1, f"commands {b.commands()}")

# 2b. A command said before the name (owner's PC, 2026-12-31: "close the Notepad Jarvis"
#     was heard as "Jarvis" alone, and the command was lost). Only when it begins like one.
for said, want in [("close the Notepad Jarvis", "close the Notepad"), ("Open Notepad, Jarvis.", "Open Notepad"),
                   ("what time is it hey Jarvis", "what time is it"), ("delete the file jarvis", "delete the file")]:
    b = heard(said)
    ok(f'2b. "{said}" sends "{want}" as the command', b.commands() == [want] and len(b.wakes()) == 1, f"commands {b.commands()}")
for said in ["I will close the door Jarvis", "he said open the window Jarvis", "close Jarvis", "the show was good Jarvis",
             "closed the shop Jarvis"]:
    b = heard(said)
    ok(f'2b. "{said}" is talk: nothing is sent as a command', b.commands() == [] and len(b.wakes()) == 1, f"commands {b.commands()}")
b = heard("close the Notepad Jarvis open the calculator")
ok('2b. the words after the name still win', b.commands() == ["open the calculator"], str(b.commands()))

# 3. Words after the wake word work as before, even with an answer word before it.
b = heard("Jarvis, open notepad")
ok('3. "Jarvis, open notepad" sends "open notepad", as before', b.commands() == ["open notepad"], str(b.commands()))
b = heard("yes Jarvis open notepad")
ok('3. "yes Jarvis open notepad": the words after the wake word are the command, as before', b.commands() == ["open notepad"], str(b.commands()))

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
