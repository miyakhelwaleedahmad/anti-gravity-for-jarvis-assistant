"""
wakeWords.py — Jarvis Wake Word Detection  (Production-Grade Rewrite)

HIGH-6: Added offline fallback — on Google STT RequestError (network down),
falls back to recognize_sphinx() if pocketsphinx is installed,
otherwise skips the audio chunk gracefully without crashing or freezing.
"""

from __future__ import annotations

import array
import asyncio
import json
import logging
import math
import os
import queue
import sys
import threading
import time
from typing import Optional, Any

import speech_recognition as sr
import websockets
from websockets.exceptions import ConnectionClosed, WebSocketException

# ─── Configuration ───────────────────────────────────────────────────────────

WS_URI             = os.getenv("BRIDGE_WS_URI", "ws://127.0.0.1:9000")
BRIDGE_TOKEN       = os.getenv("JARVIS_BRIDGE_TOKEN", "")
BRIDGE_DEV_MODE    = os.getenv("JARVIS_BRIDGE_DEV_MODE", "").lower() == "true"
WAKE_WORDS         = [
    "jarvis", "hey jarvis", "ok jarvis", "hi jarvis", "hello jarvis", "wake up jarvis"
]
RECONNECT_DELAY    = 3
MAX_RECONNECT_WAIT = 30
ENERGY_THRESHOLD   = 300
# COMMAND-SEG-FIX: Increased from 0.6s → 1.2s.
# 0.6s was too aggressive — natural speech has ~0.3-0.5s pauses between words
# (especially between the wake word and the command). This caused the recognizer
# to cut audio mid-sentence, returning only "Jarvis open" instead of
# "Jarvis open YouTube for me". 1.2s captures complete sentences while still
# being responsive enough for real-time wake word detection.
PAUSE_THRESHOLD    = float(os.getenv("JARVIS_WW_PAUSE_THRESHOLD", "1.2"))
LISTEN_TIMEOUT     = 8
# COMMAND-SEG-FIX: Increased from 5s → 8s.
# With inline commands like "Jarvis open YouTube for me and play some music",
# 5s was cutting off longer commands. 8s gives ample room for natural speech.
PHRASE_TIME_LIMIT  = int(os.getenv("JARVIS_WW_PHRASE_TIME_LIMIT", "8"))
HEARTBEAT_INTERVAL = 20
FUZZY_THRESHOLD    = 80
COMMAND_PREFIXES   = {"open", "launch", "start"}
COMMAND_CONTEXT_SECONDS = 10

# A command that stops on one of these words is unfinished: the owner paused
# mid-sentence, and the listener (PAUSE_THRESHOLD of quiet) ended the phrase.
# Owner's PC, 2026-12-01: "Jarvis tell me a story about" was sent at once, the
# bridge paused capture, and "the moon" was dropped. Such a command waits for
# the rest (JARVIS_WW_COMPLETION_WAIT_S, default 4 s; 0 = send at once).
UNFINISHED_ENDINGS = {
    "about", "of", "to", "for", "with", "the", "a", "an", "and", "or", "but",
    "in", "on", "at", "from", "into", "by", "my", "your", "his", "her", "its",
    "our", "their", "this", "that", "these", "those", "some", "is", "are",
    # Owner's PC, 2026-12-06: "Jarvis remember that I am not" was sent and
    # "vegetarian" dropped. A sentence never ends on these.
    "because", "if", "when", "while", "unless", "than", "whether",
    "i'm", "im", "i've", "i'll", "i'd",
}

# Unfinished only after certain words: "I am" (not "7 am"), "I am not" / "it
# is not" (not "why not", "or not"), "I was" / "they were".
UNFINISHED_AFTER = {
    "am": {"i"},
    "not": {"am", "is", "are", "was", "were", "do", "does", "did", "will", "would",
            "can", "could", "should", "have", "has", "had", "i'm", "im"},
    "was": {"i", "he", "she", "it", "we", "they", "you"},
    "were": {"i", "he", "she", "it", "we", "they", "you"},
}


def _completion_wait_s() -> float:
    """How long an unfinished command waits for the rest (0 = not at all)."""
    try:
        value = float(os.environ.get("JARVIS_WW_COMPLETION_WAIT_S", "4"))
    except ValueError:
        return 4.0
    return value if value >= 0 else 4.0


def _wake_alone_wait_s() -> float:
    """
    How long the wake listener keeps listening for the command after a lone
    "Jarvis" before the mic goes to STT (0 = at once, unless a phrase is already
    recorded). Owner's PC, 2026-12-03 20:23:52: the command was still being said
    when "Jarvis" was handled; the hand-over dropped it and STT heard nothing.
    """
    try:
        value = float(os.environ.get("JARVIS_WW_WAKE_ALONE_WAIT_S", "6"))
    except ValueError:
        return 6.0
    return value if value >= 0 else 6.0


# The longest an unfinished command waits past its wait for a phrase that is
# still being recorded or turned into text (review finding on PR #21).
UNFINISHED_HARD_LIMIT_S = 10.0


def _followup_max_s() -> float:
    """
    The longest a follow-up window stays open, counted from when it opened
    (JARVIS_FOLLOWUP_MAX_S, default 30). Each phrase heard in it extended it,
    so talk or a TV nearby kept it open for good (owner's PC, 2026-12-06: "the
    tranco mein" from the room became a web search).
    """
    try:
        value = float(os.environ.get("JARVIS_FOLLOWUP_MAX_S", "30"))
    except ValueError:
        return 30.0
    return value if value > 0 else 30.0


def _followup_min_level() -> float:
    """
    Follow-ups quieter than this share of the owner's last "Jarvis" phrase
    are ignored (JARVIS_FOLLOWUP_MIN_LEVEL, 0..1; default 0 = off). The level
    is logged for every follow-up, so a value can be chosen from real numbers:
    English STT cannot tell the owner's English from a TV's, but a voice
    across the room is quieter at the microphone than the owner's.
    """
    try:
        value = float(os.environ.get("JARVIS_FOLLOWUP_MIN_LEVEL", "0"))
    except ValueError:
        return 0.0
    return min(1.0, max(0.0, value))


def _speech_level(audio: Any) -> Optional[float]:
    """
    How loud a phrase is: the mean RMS of its loudest quarter of 20 ms frames
    (16 kHz, 16-bit), so pauses do not lower it. None when the audio cannot
    be read. Python's array module only: no new package.
    """
    try:
        raw = audio.get_raw_data(convert_rate=16000, convert_width=2)
    except Exception:
        return None
    samples = array.array("h")
    samples.frombytes(raw[: len(raw) - len(raw) % 2])
    if sys.byteorder == "big":
        samples.byteswap()
    frame = 320
    levels = []
    for i in range(0, len(samples) - frame + 1, frame):
        chunk = samples[i:i + frame]
        levels.append(math.sqrt(sum(x * x for x in chunk) / frame))
    if not levels:
        return None
    levels.sort(reverse=True)
    top = levels[: max(1, len(levels) // 4)]
    return sum(top) / len(top)


def _looks_unfinished(command: str) -> bool:
    words = command.lower().replace("\u2019", "'").rstrip(",.!? ").split()
    if not words:
        return False
    last = words[-1]
    if last in UNFINISHED_ENDINGS:
        return True
    before = UNFINISHED_AFTER.get(last)
    return bool(before) and len(words) > 1 and words[-2] in before


# An answer said before the wake word ("approved Jarvis", owner's PC,
# 2026-12-05/06): with nothing after the wake word, a single answer word before
# it is the command (owner-approved, 2026-12-07). Other words before the wake
# word are not used, so talk nearby is not sent as a command, but for the rule below.
ANSWER_BEFORE_WAKE = {
    "approve", "approved", "confirm", "confirmed", "yes",
    "no", "deny", "denied", "cancel", "stop",
}


def _answer_before_wake(before: str) -> str:
    """The answer word said just before the wake word, or ""."""
    word = before.strip().strip(",.!? ")
    return word if word.lower() in ANSWER_BEFORE_WAKE else ""


# "close the Notepad Jarvis" (owner's PC, 2026-12-31; owner-approved): a command
# said before the name, when its first word is one of these. "play" is not one
# of them: "play music Jarvis" is the example of the rule above.
COMMAND_FIRST_WORDS = {
    "open", "close", "minimize", "minimise", "maximize", "maximise", "pause",
    "search", "show", "tell", "what", "create", "delete", "set", "turn", "take", "read", "write",
}


def _command_before_wake(text: str) -> str:
    """The command said just before the wake word, or ""."""
    words = text.strip(" ,.!?").split()
    return " ".join(words) if len(words) >= 2 and words[0].lower() in COMMAND_FIRST_WORDS else ""

# HIGH-6: Detect if pocketsphinx is available for offline fallback
try:
    import pocketsphinx  # noqa: F401
    _SPHINX_AVAILABLE = True
except ImportError:
    _SPHINX_AVAILABLE = False

# INFO by default; JARVIS_WAKEWORD_LOG_LEVEL=DEBUG brings the detail back.
# With the root logger at DEBUG, the websockets library logged every frame —
# heartbeats, handshake headers, and the READY message carrying the bridge
# token — so it stays at WARNING whatever the level.
logging.basicConfig(
    level=getattr(logging, os.environ.get("JARVIS_WAKEWORD_LOG_LEVEL", "INFO").upper(), logging.INFO),
    format="%(asctime)s [WakeWord] %(levelname)-8s %(message)s",
    datefmt="%H:%M:%S",
)
logging.getLogger("websockets").setLevel(logging.WARNING)
log = logging.getLogger("wakeword")


def _bridge_ready_payload(role: str) -> dict:
    if BRIDGE_TOKEN:
        return {"role": role, "token": BRIDGE_TOKEN}
    if BRIDGE_DEV_MODE:
        log.debug("JARVIS_BRIDGE_TOKEN missing; using explicit insecure bridge dev mode.")
        return {"role": role}
    raise RuntimeError(
        "JARVIS_BRIDGE_TOKEN is required for NodeBridge authentication. "
        "Set it in .env, or set JARVIS_BRIDGE_DEV_MODE=true only for local insecure development."
    )

# ─── Fuzzy matching ──────────────────────────────────────────────────────────

def _fuzzy_score(a: str, b: str) -> float:
    import difflib
    return difflib.SequenceMatcher(None, a, b).ratio() * 100


def _is_wake_word(text: str) -> tuple[bool, str]:
    lower = text.lower().strip()
    for w in WAKE_WORDS:
        if w in lower:
            return True, w
        if _fuzzy_score(lower, w) >= FUZZY_THRESHOLD:
            return True, w
    return False, ""


# ─── Blocking Worker Thread ───────────────────────────────────────────────────

class AudioCaptureThread(threading.Thread):
    def __init__(self, audio_queue: queue.Queue) -> None:  # type: ignore[type-arg]
        super().__init__(daemon=True, name="AudioCapture")
        self._audio_queue = audio_queue
        self._stop_event  = threading.Event()
        self._listening   = True
        # Voice echo (N-PC1): pauses so far, and when capture last went from
        # paused to listening (time.monotonic()). See _recorded_across_pause.
        self._pause_count = 0
        self._resumed_at  = 0.0
        self.recognizer   = sr.Recognizer()
        self.recognizer.energy_threshold = ENERGY_THRESHOLD
        self.recognizer.dynamic_energy_threshold = True
        self.recognizer.pause_threshold  = PAUSE_THRESHOLD
        self.mic = None

    @property
    def is_listening(self) -> bool:
        return self._listening

    @is_listening.setter
    def is_listening(self, on: bool) -> None:
        # Every resume sets this (the bridge's resume, context_active), so the
        # moment capture comes back is recorded here, in one place.
        if on and not self._listening:
            self._resumed_at = time.monotonic()
        self._listening = on

    def stop(self) -> None:
        self._stop_event.set()
        self.force_pause()

    def force_pause(self):
        # A pause cannot stop a recording that listen() has already begun:
        # self.mic.stream is SpeechRecognition's MicrophoneStream wrapper, which
        # has only read() and close(). The stop_stream() call that was here
        # raised AttributeError, hidden by its except, so JARVIS's reply kept
        # being recorded (owner's PC, SpeechRecognition 3.16.0). Stopping the
        # PyAudio stream from this thread while listen() reads it is not safe.
        # Instead the pause is counted, and the recording is dropped when
        # listen() returns (_recorded_across_pause).
        # Listening stops before the pause is counted, and the capture loop
        # notes the count before it checks is_listening: a pause between the
        # loop's check and listen() is then either seen by the check or counted
        # (review finding 2).
        log.debug("Pausing audio capture; a recording in progress will be dropped.")
        self.is_listening = False
        self._pause_count += 1

    def _speech_began(self, audio: Any, returned_at: float) -> Optional[float]:
        """
        When the speech in a recording began (time.monotonic()), worked out
        from how SpeechRecognition's listen() builds it (_listen, 3.16/3.17),
        in buffers of mic.CHUNK samples: up to non_speaking_duration of quiet
        before the speech, counting the buffer that crossed the energy
        threshold; the speech; then listen() returns after pause_threshold of
        quiet and keeps non_speaking_duration of it. A phrase cut off by
        phrase_time_limit has no quiet wait at the end. None if the length of
        the recording cannot be read.
        """
        try:
            rate = float(audio.sample_rate)
            seconds = len(audio.frame_data) / (rate * float(audio.sample_width))
        except Exception:
            return None
        quiet = float(getattr(self.recognizer, "non_speaking_duration", 0.5) or 0.0)
        pause = float(getattr(self.recognizer, "pause_threshold", PAUSE_THRESHOLD) or 0.0)
        chunk = getattr(self.mic, "CHUNK", None)
        if chunk and rate > 0:
            per_buffer = float(chunk) / rate
            quiet_buffers = math.ceil(quiet / per_buffer)
            before = (quiet_buffers - 1) * per_buffer
            after = quiet_buffers * per_buffer
            waited = (math.ceil(pause / per_buffer) + 1) * per_buffer
        else:
            before, after, waited = quiet, quiet, pause
        if PHRASE_TIME_LIMIT and seconds >= PHRASE_TIME_LIMIT:
            return returned_at - seconds + before
        return returned_at - waited - (seconds - before - after)

    def _recorded_across_pause(self, audio: Any, pauses_before: int, returned_at: float) -> bool:
        """
        Whether this recording overlaps a pause (voice echo, N-PC1): a pause
        came while listen() was recording, and the speech in it began before
        capture was resumed. The bridge resumes about 0.15 s after JARVIS stops
        talking, before listen() ends the phrase (PAUSE_THRESHOLD of silence),
        so the check cannot rely on is_listening alone. Speech that began after
        the resume, in the same listen() call, is the owner's and is kept.
        """
        if self._pause_count == pauses_before:
            return False
        if not self._listening:
            return True
        began = self._speech_began(audio, returned_at)
        if began is None:
            return True   # length unknown: drop rather than risk sending JARVIS's own words
        return began < self._resumed_at

    def run(self) -> None:
        log.info("AudioCaptureThread started.")
        self.mic = sr.Microphone()

        while not self._stop_event.is_set():
            if not self.is_listening:
                time.sleep(0.05)
                continue

            try:
                with self.mic as source:
                    if getattr(self, '_first_run', True):
                        log.info("Adjusting for ambient noise (1 s)…")
                        self.recognizer.adjust_for_ambient_noise(source, duration=1)
                        log.info(f"Energy threshold → {self.recognizer.energy_threshold:.0f}")
                        log.info(f"Listening for wake words: {WAKE_WORDS}")
                        self._first_run = False

                    # Inner loop: stay connected to mic while listening
                    while True:
                        # Noted before the check (see force_pause).
                        pauses_before = self._pause_count
                        if not self.is_listening or self._stop_event.is_set():
                            break
                        try:
                            audio = self.recognizer.listen(
                                source,
                                timeout=LISTEN_TIMEOUT,
                                phrase_time_limit=PHRASE_TIME_LIMIT,
                            )
                            returned_at = time.monotonic()
                            if self._recorded_across_pause(audio, pauses_before, returned_at):
                                log.info("Dropped a phrase recorded while capture was paused (JARVIS speaking, or the mic handed to STT).")
                            elif self.is_listening:
                                self._audio_queue.put_nowait(audio)
                                log.debug("Audio chunk captured → queued for recognition.")
                        except sr.WaitTimeoutError:
                            log.debug("Silence window elapsed — still listening.")
                        except Exception as e:
                            log.debug(f"Stream interrupted (likely paused): {e}")
                            break
            except Exception as exc:
                if self.is_listening:
                    log.error(f"AudioCaptureThread listen error: {exc}")
                time.sleep(0.1)

        log.info("AudioCaptureThread exited.")


# ─── Wake Word Detector (Async Core) ─────────────────────────────────────────

class WakeWordDetector:
    def __init__(self) -> None:
        self._audio_queue: queue.Queue = queue.Queue(maxsize=10)  # type: ignore[type-arg]
        self._capture_thread: Optional[AudioCaptureThread] = None
        self._ws: Any = None
        self._running = False
        # BUG-3: the follow-up window. NodeBridge sends context_active when the
        # reply is handed over, often before TTS has even started; with a slow
        # voice the window ran out while JARVIS was still talking, and what the
        # owner said next was dropped without a word in the log.
        self.active_until = 0.0
        self._context_duration = 0.0
        self._context_unused = False   # opened, and nothing said in it yet
        # A command that stopped on an unfinished word, waiting for the rest.
        self._unfinished = ""
        self._unfinished_until = 0.0
        # A lone "Jarvis" waiting for the phrase already recorded after it
        # (owner's PC, 2026-12-03: that phrase was the command, and was dropped).
        self._awaiting_command = False
        # Recognitions in flight: a phrase that may be the rest of a command.
        self._recognizing = 0
        # Capture order: texts are handled in the order the phrases were recorded.
        self._seq_issued = 0
        self._next_seq = 0
        self._done: dict = {}
        # Each phrase's loudness, by capture number; the owner's last "Jarvis" phrase.
        self._levels: dict = {}
        self._owner_level: Optional[float] = None
        # When the follow-up window opened (its cap counts from here).
        self._context_opened_at = 0.0
        self._draining = False

    def _ws_open(self) -> bool:
        return self._ws is not None and getattr(self._ws, "open", True)

    async def _send_wake_event(self, has_command=False, partial_command="") -> None:
        if not self._ws_open():
            log.warning("WebSocket is not open — wake event dropped.")
            return
        msg = json.dumps({
            "type": "wake_word",
            "payload": {
                "detected": True,
                "time": time.time(),
                "has_command": has_command,
                "partial_command": partial_command,
            },
        })
        try:
            await self._ws.send(msg)  # type: ignore[union-attr]
            log.info("✅ Wake event sent to NodeBridge.")
        except (ConnectionClosed, WebSocketException) as exc:
            log.error(f"WebSocket send failed: {exc}")

    def _activate_context_capture(self, duration: int = COMMAND_CONTEXT_SECONDS) -> None:
        self.active_until = time.time() + duration
        self._context_opened_at = time.time()
        self._context_duration = float(duration)
        self._context_unused = True
        self._speech_buffer = []
        self._last_speech_time = time.time()
        if self._capture_thread:
            self._capture_thread.is_listening = True
        log.info(f"Command continuation active for {duration} seconds.")

    def _reopen_unused_context(self) -> None:
        """
        After the mic resumes (JARVIS finished speaking), a follow-up window
        that nobody used yet starts again in full: it counts from the end of
        the reply, not from when the reply was handed to TTS (BUG-3).
        """
        if self._context_unused and self._context_duration:
            self.active_until = time.time() + self._context_duration
            self._context_opened_at = time.time()
            log.info(f"Follow-up window reopened for {self._context_duration:.0f}s (counted from the end of the reply).")

    def _take_seq(self) -> int:
        """The next capture number: phrases are handled in the order they were recorded."""
        seq = self._seq_issued
        self._seq_issued += 1
        return seq

    async def _recognize(self, audio: sr.AudioData, seq: Optional[int] = None) -> None:
        """
        Recognise one phrase, then handle the texts in the order the phrases
        were recorded. Each phrase is recognised in its own task, so a short
        "the moon" could finish before "Jarvis tell me a story about" and was
        then ignored (second review finding on PR #21).
        """
        if seq is None:
            seq = self._take_seq()
        self._recognizing += 1
        text: Optional[str] = None
        try:
            self._levels[seq] = await asyncio.to_thread(_speech_level, audio)
            text = await self._transcribe(audio)
        finally:
            self._done[seq] = text
            self._recognizing -= 1
        if self._draining:
            return  # the task already draining picks this one up in order
        self._draining = True
        try:
            while self._next_seq in self._done:
                ready = self._done.pop(self._next_seq)
                level = self._levels.pop(self._next_seq, None)
                self._next_seq += 1
                if ready is not None:
                    await self._handle_text(ready, level)
        finally:
            self._draining = False

    async def _transcribe(self, audio: sr.AudioData) -> Optional[str]:
        """
        Offload recognition to a thread. Tries Google STT first.
        HIGH-6: On RequestError (network down), falls back to sphinx (offline)
        if available, otherwise skips gracefully.

        NOTE: We intentionally do NOT send speech_detected here.
        The wake-word detector must not trigger barge-in interrupts.
        speech_detected is only meaningful from the STT module
        during active TTS playback. Sending it unconditionally on
        every audio chunk caused IDLE → INTERRUPTED state corruption.
        """
        recognizer: Any = sr.Recognizer()
        text: str | None = None

        # Primary: Google STT (online)
        try:
            try:
                text = await asyncio.to_thread(recognizer.recognize_google, audio)
            except ConnectionError as exc:
                log.warning(f"Google STT dropped the connection ({exc}); trying once more.")
                text = await asyncio.to_thread(recognizer.recognize_google, audio)
            log.info(f"🎤 Google STT: \"{text}\"")
        except sr.UnknownValueError:
            # Audio not understood — normal, skip silently
            return None
        except sr.RequestError as exc:
            # HIGH-6: Network failure — attempt offline fallback
            log.warning(f"Google STT unavailable: {exc}. Trying offline fallback…")
            if _SPHINX_AVAILABLE:
                try:
                    text = await asyncio.to_thread(recognizer.recognize_sphinx, audio)
                    log.info(f"🎤 Sphinx (offline) STT: \"{text}\"")
                except Exception as sphinx_exc:
                    log.warning(f"Sphinx fallback also failed: {sphinx_exc}. Skipping chunk.")
                    return None
            else:
                log.warning("No offline STT available (pocketsphinx not installed). Skipping chunk.")
                return None
        except Exception as exc:
            log.error(f"Recognition error: {exc}")
            return None

        return text

    def _level_share(self, level: Optional[float]) -> Optional[float]:
        """A phrase's loudness as a share of the owner's last "Jarvis" phrase, if both are known."""
        if level is None or not self._owner_level:
            return None
        return level / self._owner_level

    async def _handle_text(self, text: str, level: Optional[float] = None) -> None:
        """What a recognised phrase means: a wake word, a follow-up, the rest of a command."""
        matched, word = _is_wake_word(text)

        # The rest of an unfinished command ("… about" + "the moon"). Held until
        # it comes or the flush below gives up, even past the wait: Google STT
        # takes 1–3 s, so the rest's text can arrive after the wait ends.
        if self._unfinished or self._awaiting_command:
            if not matched:
                command = f"{self._unfinished} {text.strip()}".strip()
                self._unfinished = ""
                self._awaiting_command = False
                log.info(f'Rest of the command: "{text.strip()}" → "{command}"')
                await self._dispatch(command)
                return
            # A new "Jarvis …" sentence replaces the unfinished one.
            log.info(f'A new wake sentence replaces the unfinished command "{self._unfinished}".' if self._unfinished
                     else 'A new wake sentence: the lone wake word before it is not sent.')
            self._unfinished = ""
            self._awaiting_command = False
            self._last_wake_time = 0.0

        is_active = getattr(self, 'active_until', 0) > time.time()

        if is_active and not matched:
            share = self._level_share(level)
            minimum = _followup_min_level()
            if share is not None and minimum > 0 and share < minimum:
                log.info(f"Ignored follow-up (too quiet: {share:.0%} of your last \"Jarvis\", needs {minimum:.0%}; "
                         f"say \"Jarvis\" first if it was you): '{text}'")
                return
            log.info(f"Context chunk: '{text}'" + (f" (level {share:.0%} of your last \"Jarvis\")" if share is not None else ""))
            if not hasattr(self, '_speech_buffer'):
                self._speech_buffer = []
            self._speech_buffer.append(text.strip())
            self._last_speech_time = time.time()
            # Conversation mode: while the owner keeps talking, the window stays open,
            # but only up to the cap from when it opened: talk nearby kept it open for good.
            self._context_unused = False
            if self._context_duration:
                cap_at = self._context_opened_at + max(_followup_max_s(), self._context_duration)
                self.active_until = min(max(self.active_until, time.time() + self._context_duration), cap_at)
            return

        if not matched and self._context_duration:
            # Heard clearly, but no wake word and the follow-up window is closed.
            log.info(f"Ignored (no wake word; follow-up window closed {time.time() - self.active_until:.0f}s ago): '{text}'")

        if matched:
            now = time.time()
            last_wake = getattr(self, '_last_wake_time', 0)
            if now - last_wake < 5.0:
                log.debug("Wake word debounce active. Ignoring duplicate trigger.")
                return

            log.info(f'🚀 Wake word matched: "{word}" in "{text}"')
            self._last_wake_time = now
            # The owner's voice at the microphone: follow-ups are compared with it.
            if level is not None:
                self._owner_level = level
            self._context_unused = False   # a new command: the old follow-up window is used up

            # ── COMMAND-SEG-FIX: Extract the COMPLETE command after the wake word ──
            # Strategy: strip the wake word prefix from the full transcript.
            # We try all known wake words (longest first) to find the best match.
            # This handles: "hey jarvis open YouTube" → "open YouTube"
            #               "jarvis open YouTube for me" → "open YouTube for me"
            lower_text = text.lower().strip()
            command = ""

            # Sort wake words longest-first so "hey jarvis" matches before "jarvis"
            sorted_wakes = sorted(WAKE_WORDS, key=len, reverse=True)
            for wake in sorted_wakes:
                wake_idx = lower_text.find(wake)
                if wake_idx != -1:
                    # Extract everything AFTER the wake word
                    after_wake = text[wake_idx + len(wake):].strip()
                    # Strip leading punctuation/comma that Google STT sometimes adds
                    after_wake = after_wake.lstrip(",.!? ")
                    if after_wake:
                        command = after_wake
                    else:
                        command = _answer_before_wake(text[:wake_idx]) or _command_before_wake(text[:wake_idx])
                    break

            log.info(f'  full transcript: "{text}"')
            log.info(f'  extracted command: "{command}" (has_command={bool(command.split())})')

            # "Jarvis" alone, and the next phrase is already recorded: that
            # phrase is the command. Held only while it is pending (the flush
            # below sends the wake word alone if it turns out to be nothing).
            # "Jarvis" alone: the wake listener keeps listening for the command
            # (it may still be being said), and takes the next phrase as it.
            # The flush below hands the mic to STT if nothing comes.
            wait_alone = _wake_alone_wait_s()
            if not command.split() and (wait_alone > 0 or self._phrase_pending()):
                self._awaiting_command = True
                self._unfinished_until = time.time() + wait_alone
                log.info(f'Wake word alone: listening up to {wait_alone:g}s for the command.' if wait_alone > 0
                         else 'Wake word alone, and the next phrase is already recorded: waiting for it as the command.')
                return

            # Stopped on an unfinished word: keep listening for the rest.
            wait = _completion_wait_s()
            if wait > 0 and _looks_unfinished(command):
                self._unfinished = command
                self._unfinished_until = time.time() + wait
                log.info(f'Command looks unfinished (ends with "{command.split()[-1]}"); waiting up to {wait:g}s for the rest.')
                return

            await self._dispatch(command)
        else:
            log.debug(f'No wake word in: "{text}"')

    async def _dispatch(self, command: str) -> None:
        """Send a wake event and, with a command, the command itself; then free the mic."""
        has_command = len(command.split()) >= 1 if command else False

        # Send wake event FIRST — NodeBridge needs to transition state
        await self._send_wake_event(has_command=has_command, partial_command="")

        if has_command:
            # ── COMPLETE inline command captured ──
            # Send the FULL command text to NodeBridge as stt_result.
            log.info(f'Wake word + inline command: "{command}"')
            msg = json.dumps({
                "type": "stt_result",
                "payload": {"text": command}
            })
            log.info(f'> stt_result text="{command}"')
            ws = self._ws
            if ws is not None and self._ws_open():
                await ws.send(msg)

            # COMMAND-SEG-FIX: Pause mic AFTER sending the command.
            # Previously force_pause() was called BEFORE extraction,
            # which could kill the audio stream mid-capture.
            if self._capture_thread:
                self._capture_thread.force_pause()
        else:
            # ── Wake word only (no inline command) ──
            # NodeBridge will send listen_start to STT for the user to speak.
            # Pause mic to release it for STT's exclusive use.
            log.info("Wake word only (no inline command) — STT listen_start will fire from NodeBridge.")
            if self._capture_thread:
                self._capture_thread.force_pause()

    async def _flush_unfinished_if_due(self) -> None:
        """
        No rest came within the wait: send the words heard as they are. Not
        while a phrase is still being recognised or waits in the audio queue
        (it may be the rest), up to UNFINISHED_HARD_LIMIT_S past the wait.
        """
        now = time.time()
        if not (self._unfinished or self._awaiting_command) or now < self._unfinished_until:
            return
        if self._phrase_pending() and now <= self._unfinished_until + UNFINISHED_HARD_LIMIT_S:
            return
        command, self._unfinished = self._unfinished, ""
        self._awaiting_command = False
        log.info(f'No more words within the wait; sending "{command}" as it is.' if command else 'No command came after the wake word; STT listens for it.')
        await self._dispatch(command)

    def _phrase_pending(self) -> bool:
        """A phrase recorded and not handled yet: queued, being recognised, or waiting its turn."""
        return self._recognizing > 0 or not self._audio_queue.empty() or bool(self._done)

    async def _consumer_loop(self) -> None:
        log.info("Consumer loop started.")
        while self._running:
            try:
                audio = self._audio_queue.get_nowait()
                asyncio.create_task(self._recognize(audio, self._take_seq()))
            except queue.Empty:
                await asyncio.sleep(0.05)
            except Exception as exc:
                log.error(f"Consumer loop error: {exc}")
                await asyncio.sleep(0.1)
        log.info("Consumer loop exited.")

    async def _heartbeat(self) -> None:
        while self._running:
            await asyncio.sleep(HEARTBEAT_INTERVAL)
            if self._ws_open():
                try:
                    await self._ws.ping()  # type: ignore[union-attr]
                    log.debug("💓 Heartbeat ping sent.")
                except Exception as exc:
                    log.warning(f"Heartbeat ping failed: {exc}")
                    break
            else:
                log.debug("Heartbeat skipped — WebSocket not open.")
                break

    async def _ws_receiver(self, ws: Any) -> None:
        last_action_time = 0
        async for raw_msg in ws:
            try:
                msg = json.loads(raw_msg)
                if msg.get("type") == "command":
                    action = msg.get("payload", {}).get("action")
                    if action == "pause":
                        log.info("Received pause command — pausing capture.")
                        if self._capture_thread:
                            self._capture_thread.force_pause()
                    elif action == "resume":
                        log.info("Received resume command — resuming capture.")
                        if self._capture_thread:
                            self._capture_thread.is_listening = True
                        self._reopen_unused_context()
                    elif action == "clear" or action == "reset":
                        log.info("Received clear/reset command — clearing buffer and queue.")
                        self._speech_buffer = []
                        while not self._audio_queue.empty():
                            try:
                                self._audio_queue.get_nowait()
                            except Exception:
                                break
                    elif action == "context_active":
                        duration = msg.get("payload", {}).get("duration", 15)
                        self._activate_context_capture(duration)
                        log.info(f"Context active for {duration} seconds. Listening without wake word.")
            except Exception:
                pass

    async def _run_session(self, ws: Any) -> None:
        self._ws = ws
        self._running = True

        self._capture_thread = AudioCaptureThread(self._audio_queue)
        self._capture_thread.start()

        consumer  = asyncio.create_task(self._consumer_loop())
        heartbeat = asyncio.create_task(self._heartbeat())
        receiver  = asyncio.create_task(self._ws_receiver(ws))
        flusher   = asyncio.create_task(self._buffer_flusher())

        try:
            done, pending = await asyncio.wait(
                [consumer, heartbeat, receiver, flusher],
                return_when=asyncio.FIRST_COMPLETED,
            )
            for task in pending:
                task.cancel()
            for task in done:
                if task.exception():
                    raise task.exception()  # type: ignore[misc]
        finally:
            self._running = False
            if self._capture_thread is not None:
                self._capture_thread.stop()
            self._ws = None
            log.info("Session cleaned up.")

    async def _buffer_flusher(self) -> None:
        while True:
            await asyncio.sleep(0.3)
            await self._flush_unfinished_if_due()
            if hasattr(self, '_speech_buffer') and self._speech_buffer:
                # PHASE1-WW-2: Reduced silence timeout 1.5s → 0.8s to match STT
                # pause_threshold. Previously a 1.5s gap was required before the
                # buffer would flush — causing commands to be delayed by 700ms.
                # A follow-up that stops on an unfinished word ("the story about")
                # waits for the rest, as a wake-word command does (owner's PC,
                # 2026-12-01 21:41:36).
                quiet_needed = 0.8
                if _looks_unfinished(" ".join(self._speech_buffer)):
                    quiet_needed = max(quiet_needed, _completion_wait_s())
                quiet = time.time() - getattr(self, '_last_speech_time', 0)
                # The rest of the sentence may still be with Google STT (1–3 s a
                # phrase): wait for it, up to the hard limit (owner's PC,
                # 2026-12-05 12:52:41: "…give the price" was sent and "in
                # Pakistani rupees" became its own command).
                if quiet > quiet_needed and self._phrase_pending() and quiet <= quiet_needed + UNFINISHED_HARD_LIMIT_S:
                    continue
                if quiet > quiet_needed:
                    final_text = " ".join(self._speech_buffer)
                    self._speech_buffer = []
                    ws = self._ws
                    if final_text.strip() and ws is not None and self._ws_open():
                        log.info(f"Flushing buffered context command: '{final_text}'")
                        try:
                            # Labelled: said without the wake word, so it may be anyone in the room.
                            await ws.send(json.dumps({
                                "type": "stt_result",
                                "payload": {"text": final_text.strip(), "via": "follow_up"}
                            }))
                        except Exception:
                            pass

    async def run(self) -> None:
        delay = RECONNECT_DELAY
        _startup_deadline = time.time() + 30.0  # STARTUP-PERF: fast-retry window
        while True:
            try:
                log.info(f"Connecting to {WS_URI}…")
                async with websockets.connect(
                    WS_URI,
                    ping_interval=None,
                    close_timeout=5,
                ) as ws:
                    log.info("✔ Connected to NodeBridge.")
                    delay = RECONNECT_DELAY

                    ready_msg = json.dumps({"type": "client_ready", "payload": _bridge_ready_payload("wakeword")})
                    await ws.send(ready_msg)
                    log.info("Sent READY handshake.")

                    await self._run_session(ws)

            except (ConnectionRefusedError, OSError) as exc:
                log.warning(f"Could not connect: {exc}")
            except (ConnectionClosed, WebSocketException) as exc:
                log.warning(f"WebSocket closed unexpectedly: {exc}")
            except Exception as exc:
                log.error(f"Unhandled session error: {exc}")

            # STARTUP-PERF: Fast retry during first 30s, then exponential backoff
            if time.time() < _startup_deadline:
                actual_delay = 0.5
            else:
                actual_delay = delay
                delay = min(delay * 2, MAX_RECONNECT_WAIT)
            log.info(f"Reconnecting in {actual_delay}s…")
            await asyncio.sleep(actual_delay)

    def stop(self) -> None:
        self._running = False
        if self._capture_thread:
            self._capture_thread.stop()
        log.info("WakeWordDetector stop requested.")


# ─── Entry Point ─────────────────────────────────────────────────────────────

if __name__ == "__main__":
    detector = WakeWordDetector()
    try:
        asyncio.run(detector.run())
    except KeyboardInterrupt:
        detector.stop()
        log.info("Shutdown complete.")
