"""
tests/python/test_tts_long_text.py
─────────────────────────────────────────────────────────────────────────────
Owner's PC, 2026-12-04: a 6-sentence bedtime story (about 650 characters)
timed out in edge-tts at 5 s, then at 4 s on the retry, and was read by the
offline voice. Short phrases take 1.7–2.4 s; edge-tts returns the audio for
the whole text at once, so a long text needs longer.
Run record: ai_workflows/runs/2026-12-04_tts-long-story/.

A long text now gets more time: at the normal limit the attempt is not
cancelled; JARVIS is told the speech needs more time, and the attempt may run
to the normal limit + JARVIS_TTS_EDGE_S_PER_100_CHARS for every 100
characters beyond JARVIS_TTS_EDGE_LONG_FROM_CHARS, at most
JARVIS_TTS_EDGE_LONG_MAX in total.

  1. long text slower than the normal limit, within its own: edge-tts, attempt 1,
     one speaking_delay (synthesis_long_text)
  2. a short text as slow: timed out at the normal limit and retried, as before
  3. a very long text: its limit stops at JARVIS_TTS_EDGE_LONG_MAX
  4. the retry of a long text gets the extra time too
  5. the first phrase of a run, long: the longer of the two limits
  6. JARVIS_TTS_EDGE_S_PER_100_CHARS=0: no extra time (the old behaviour)
  7. the log says how long synthesis took, so the limit can be tuned

Runs without edge-tts, pygame, websockets or the network: stand-ins replace them.
"""
import asyncio
import json
import logging
import os
import sys
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "voice"))

os.environ["JARVIS_TTS_EDGE_TIMEOUT"] = "0.2"
os.environ["JARVIS_TTS_EDGE_RETRY_TIMEOUT"] = "0.3"
os.environ["JARVIS_TTS_EDGE_FIRST_TIMEOUT"] = "0.6"
os.environ["JARVIS_TTS_EDGE_LONG_FROM_CHARS"] = "100"
os.environ["JARVIS_TTS_EDGE_S_PER_100_CHARS"] = "0.4"
os.environ["JARVIS_TTS_EDGE_LONG_MAX"] = "1.5"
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


class Lines(logging.Handler):
    def __init__(self):
        super().__init__()
        self.lines = []

    def emit(self, record):
        self.lines.append(record.getMessage())


lines = Lines()
tts.log.addHandler(lines)
tts.log.setLevel(logging.INFO)


class FakeWS:
    def __init__(self):
        self.sent = []

    async def send(self, raw):
        self.sent.append(json.loads(raw))


def engine(first=False):
    e = tts.TTSEngine()
    e.websocket = FakeWS()
    e._edge_first_phrase = first
    return e


def delay_reasons(e):
    return [(m["payload"].get("reason"), m["payload"].get("extra_ms")) for m in e.websocket.sent if m["type"] == "speaking_delay"]


def text_of(chars):
    sentence = "The little mouse listened to the rails hum a low and steady tune. "
    return (sentence * (chars // len(sentence) + 1))[:chars].strip()


LONG = text_of(350)        # 250 beyond 100: + 1.0 s → limit 1.2 s (retry 1.3 s)
VERY_LONG = text_of(3000)  # + 11.6 s, stopped at 1.5 s
SHORT = "Yes, sir. I'm listening."

print("\n=== TTS: a long reply gets time to be synthesised ===\n")


async def scenarios():
    print("--- 1. Long text (350 characters): 0.8 s; normal limit 0.2 s, its own 1.2 s ---")
    delays[:] = [0.8]
    calls.clear()
    e = engine()
    ok("1. spoken by edge-tts", await e._synthesize_with_retry(LONG))
    ok("1. on the first attempt (no restart)", len(calls) == 1, f"{len(calls)} attempt(s)")
    ok("1. JARVIS is told the speech needs 1000 ms more", delay_reasons(e) == [("synthesis_long_text", 1000)], str(delay_reasons(e)))

    print("\n--- 2. Short text, as slow ---")
    delays[:] = [0.8, 0.05]
    calls.clear()
    e = engine()
    ok("2. spoken after a retry", await e._synthesize_with_retry(SHORT))
    ok("2. timed out at the normal limit and retried, as before", len(calls) == 2 and delay_reasons(e) == [("synthesis_retry", 300)], f"{len(calls)} attempt(s); {delay_reasons(e)}")

    print("\n--- 3. Very long text (3000 characters): the limit stops at 1.5 s ---")
    delays[:] = [1.9, 0.05]
    calls.clear()
    e = engine()
    ok("3. spoken after a retry", await e._synthesize_with_retry(VERY_LONG))
    ok("3. waited 1.5 s in all, not 11.8 s, then retried",
       len(calls) == 2 and delay_reasons(e)[:2] == [("synthesis_long_text", 1300), ("synthesis_retry", 300)], f"{len(calls)} attempt(s); {delay_reasons(e)}")

    print("\n--- 4. Long text: the retry gets the extra time too ---")
    delays[:] = [1.4, 0.8]
    calls.clear()
    e = engine()
    ok("4. spoken by edge-tts on the retry", await e._synthesize_with_retry(LONG) and len(calls) == 2, f"{len(calls)} attempt(s)")
    ok("4. both attempts were given the long-text limit",
       delay_reasons(e) == [("synthesis_long_text", 1000), ("synthesis_retry", 300), ("synthesis_long_text", 1000)], str(delay_reasons(e)))

    print("\n--- 5. The first phrase of a run, long ---")
    delays[:] = [0.8]
    calls.clear()
    e = engine(first=True)
    ok("5. the longer limit applies (1.2 s, not the first-phrase 0.6 s)",
       await e._synthesize_with_retry(LONG) and len(calls) == 1 and delay_reasons(e) == [("synthesis_long_text", 1000)], f"{len(calls)} attempt(s); {delay_reasons(e)}")

    print("\n--- 6. JARVIS_TTS_EDGE_S_PER_100_CHARS=0 ---")
    saved = getattr(tts, "TTS_EDGE_S_PER_100_CHARS", None)
    tts.TTS_EDGE_S_PER_100_CHARS = 0.0
    try:
        delays[:] = [0.8, 0.05]
        calls.clear()
        e = engine()
        ok("6. no extra time: timed out and retried",
           await e._synthesize_with_retry(LONG) and len(calls) == 2 and delay_reasons(e) == [("synthesis_retry", 300)], f"{len(calls)} attempt(s); {delay_reasons(e)}")
    finally:
        if saved is None:
            del tts.TTS_EDGE_S_PER_100_CHARS
        else:
            tts.TTS_EDGE_S_PER_100_CHARS = saved

    print("\n--- 7. The log says how long it took ---")
    lines.lines.clear()
    delays[:] = [0.8]
    e = engine()
    await e._synthesize_with_retry(LONG)
    said = [l for l in lines.lines if "Synthesis OK" in l]
    ok("7. the time taken and the limit are logged",
       len(said) == 1 and " in 0.8s" in said[0] and "limit 1.2s" in said[0], str(said))
    ok("7. the extra wait is logged with the text length",
       any("350 characters" in l and "1.2s" in l for l in lines.lines), str([l for l in lines.lines if "characters" in l]))


asyncio.run(scenarios())
print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
