"""
tests/python/test_tts_first_phrase.py
─────────────────────────────────────────────────────────────────────────────
Owner's PC, 2026-11-30: the greeting (the first phrase after a start) timed
out in edge-tts at 5 s, then again at 4 s on the retry, and was spoken by the
offline voice about 12 s late. Measured on the PC with JARVIS closed, the
first synthesis took 3.7 s (a new connection) and later ones 1.7 s and 2.4 s.
Run record: ai_workflows/runs/2026-11-30_tts-first-phrase-timeout/.

The first edge-tts phrase of a run may now take up to
JARVIS_TTS_EDGE_FIRST_TIMEOUT (default 10 s): at the normal limit the attempt
is not cancelled, JARVIS is told the speech needs more time, and it waits.

  1. first phrase slower than the normal limit, within the first-phrase limit:
     spoken by edge-tts on attempt 1, one speaking_delay (synthesis_first_phrase)
  2. a later phrase as slow: timed out at the normal limit and retried, as before
  3. first phrase slower than the first-phrase limit: timed out, then retried
  4. JARVIS_TTS_EDGE_FIRST_TIMEOUT not above the normal limit: no extra wait

Runs without edge-tts, pygame, websockets or the network: stand-ins replace them.
"""
import asyncio
import json
import os
import sys
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))

os.environ["JARVIS_TTS_EDGE_TIMEOUT"] = "0.2"
os.environ["JARVIS_TTS_EDGE_RETRY_TIMEOUT"] = "0.3"
os.environ["JARVIS_TTS_EDGE_FIRST_TIMEOUT"] = "0.6"
os.environ["JARVIS_TTS_FALLBACK"] = "off"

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


delays = []
calls = []


class Communicate:
    def __init__(self, text, voice=None, rate=None, pitch=None):
        calls.append(text)

    async def save(self, path):
        await asyncio.sleep(delays.pop(0) if delays else 0.0)
        with open(path, "wb") as f:
            f.write(b"ID3 audio")


edge = types.ModuleType("edge_tts")
edge.Communicate = Communicate
sys.modules["edge_tts"] = edge

import tts  # noqa: E402


class FakeWS:
    def __init__(self):
        self.sent = []

    async def send(self, raw):
        self.sent.append(json.loads(raw))


def engine():
    e = tts.TTSEngine()
    e.websocket = FakeWS()
    return e


def delay_reasons(e):
    return [(m["payload"].get("reason"), m["payload"].get("extra_ms")) for m in e.websocket.sent if m["type"] == "speaking_delay"]


print("\n=== TTS: the first phrase gets time for the first connection ===\n")


async def scenarios():
    print("--- 1. First phrase: 0.4 s (normal limit 0.2 s, first-phrase limit 0.6 s) ---")
    delays[:] = [0.4]
    calls.clear()
    e = engine()
    ok("1. spoken by edge-tts", await e._synthesize_with_retry("JARVIS version 2 is online, sir."))
    ok("1. on the first attempt (no restart)", len(calls) == 1, f"{len(calls)} attempt(s)")
    ok("1. JARVIS is told the speech needs 400 ms more", delay_reasons(e) == [("synthesis_first_phrase", 400)], str(delay_reasons(e)))

    print("\n--- 2. A later phrase, as slow ---")
    delays[:] = [0.4, 0.05]
    calls.clear()
    e.websocket = FakeWS()
    ok("2. spoken after a retry", await e._synthesize_with_retry("second phrase"))
    ok("2. timed out at the normal limit and retried", len(calls) == 2 and delay_reasons(e) == [("synthesis_retry", 300)], f"{len(calls)} attempt(s); {delay_reasons(e)}")

    print("\n--- 3. First phrase: 1.0 s, beyond the first-phrase limit ---")
    delays[:] = [1.0, 0.05]
    calls.clear()
    e = engine()
    ok("3. spoken after a retry", await e._synthesize_with_retry("hello"))
    ok("3. waited for the first phrase, then retried", len(calls) == 2 and delay_reasons(e) == [("synthesis_first_phrase", 400), ("synthesis_retry", 300)], f"{len(calls)} attempt(s); {delay_reasons(e)}")

    print("\n--- 4. First-phrase limit not above the normal limit ---")
    saved = tts.TTS_EDGE_FIRST_TIMEOUT
    tts.TTS_EDGE_FIRST_TIMEOUT = tts.TTS_EDGE_TIMEOUT
    try:
        delays[:] = [0.4, 0.05]
        calls.clear()
        e = engine()
        ok("4. no first-phrase wait: timed out and retried", await e._synthesize_with_retry("hello") and len(calls) == 2 and delay_reasons(e) == [("synthesis_retry", 300)], f"{len(calls)} attempt(s); {delay_reasons(e)}")
    finally:
        tts.TTS_EDGE_FIRST_TIMEOUT = saved


asyncio.run(scenarios())
print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
