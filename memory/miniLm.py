"""
memory/miniLm.py
─────────────────────────────────────────────────────────────────────────────
The embedding model all-MiniLM-L6-v2 without PyTorch, for memory/vectorMemory.py.

On the owner's PC (hard disk) a first start spent most of 195 s loading PyTorch
to run this 90 MB model (2026-12-23). It is a small BERT, so NumPy runs it here,
from the model file sentence-transformers already keeps on the PC: 6 layers, the
mean of the word vectors, length 1. Nothing is downloaded.

load() checks the result for one known text before anyone uses the model, and
raises Unavailable, with the reason, for every other model or a missing file:
vectorMemory.py then loads sentence-transformers as before.

    python memory/miniLm.py    compares it with the vectors already in the store
"""

from __future__ import annotations

import json
import math
import os
import struct
import sys

import numpy as np

NAMES = ("all-MiniLM-L6-v2", "sentence-transformers/all-MiniLM-L6-v2")
HEADS = 12
MAX_TOKENS = 256  # the model's own limit in sentence-transformers

# The first numbers of the vector for CHECK_TEXT, from the published ONNX export of the same model.
CHECK_TEXT = "The user's favourite food is biryani, sir."
CHECK_VECTOR = (-0.01852, 0.01787, -0.01003, -0.02998, -0.06991, 0.01310, 0.14462, -0.02510)


class Unavailable(Exception):
    """This model cannot be run here; the message says why."""


def _model_folder() -> str:
    """The downloaded copy, where huggingface_hub keeps it."""
    env = os.environ.get
    home = env("HF_HOME") or os.path.join(env("XDG_CACHE_HOME") or os.path.join("~", ".cache"), "huggingface")
    hub = env("SENTENCE_TRANSFORMERS_HOME") or env("HF_HUB_CACHE") or env("HUGGINGFACE_HUB_CACHE") or os.path.join(home, "hub")
    repo = os.path.join(os.path.expanduser(hub), "models--sentence-transformers--all-MiniLM-L6-v2")
    try:
        with open(os.path.join(repo, "refs", "main"), encoding="utf-8") as f:
            folder = os.path.join(repo, "snapshots", f.read().strip())
    except OSError:
        raise Unavailable("the model is not in the local cache") from None
    for name in ("model.safetensors", "tokenizer.json"):
        if not os.path.isfile(os.path.join(folder, name)):
            raise Unavailable(f"the local copy has no {name}")
    return folder


def _read_weights(path: str) -> dict[str, np.ndarray]:
    """A .safetensors file: the header's length, a JSON header, then the numbers."""
    with open(path, "rb") as f:
        header = json.loads(f.read(struct.unpack("<Q", f.read(8))[0]))
        start = f.tell()
        weights = {}
        for name, t in header.items():
            if name == "__metadata__" or t["dtype"] != "F32":
                continue
            first, end = t["data_offsets"]
            f.seek(start + first)
            weights[name] = np.frombuffer(f.read(end - first), dtype="<f4").reshape(t["shape"])
    return weights


def _erf(x: np.ndarray) -> np.ndarray:
    """The error function, to 1.5e-7 (Abramowitz and Stegun 7.1.26); NumPy has none."""
    t = 1.0 / (1.0 + 0.3275911 * np.abs(x))
    tail = ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t
    return np.sign(x) * (1.0 - tail * np.exp(-x * x))


def embed(w: dict[str, np.ndarray], ids: list[int], heads: int) -> np.ndarray:
    """The vector, of length 1, for one text's token ids (BERT, then the mean over the tokens)."""
    n = len(ids)

    def dense(x: np.ndarray, name: str) -> np.ndarray:
        return x @ w[f"{name}.weight"].T + w[f"{name}.bias"]

    def norm(x: np.ndarray, name: str) -> np.ndarray:
        x = x - x.mean(-1, keepdims=True)
        return x / np.sqrt((x * x).mean(-1, keepdims=True) + 1e-12) * w[f"{name}.weight"] + w[f"{name}.bias"]

    x = w["embeddings.word_embeddings.weight"][ids] + w["embeddings.position_embeddings.weight"][:n] + w["embeddings.token_type_embeddings.weight"][0]
    x = norm(x, "embeddings.LayerNorm")
    layer = 0
    while f"encoder.layer.{layer}.output.dense.weight" in w:
        at = f"encoder.layer.{layer}"
        q, k, v = (dense(x, f"{at}.attention.self.{part}").reshape(n, heads, -1).transpose(1, 0, 2) for part in ("query", "key", "value"))
        scores = q @ k.transpose(0, 2, 1) / math.sqrt(q.shape[-1])
        scores = np.exp(scores - scores.max(-1, keepdims=True))
        seen = (scores / scores.sum(-1, keepdims=True) @ v).transpose(1, 0, 2).reshape(n, -1)
        x = norm(x + dense(seen, f"{at}.attention.output.dense"), f"{at}.attention.output.LayerNorm")
        h = dense(x, f"{at}.intermediate.dense")
        h = h * 0.5 * (1.0 + _erf(h / math.sqrt(2.0)))  # GELU
        x = norm(x + dense(h, f"{at}.output.dense"), f"{at}.output.LayerNorm")
        layer += 1
    mean = x.mean(0)
    return mean / np.linalg.norm(mean)


class MiniLm:
    """What vectorMemory.py uses of a SentenceTransformer."""

    def __init__(self, folder: str):
        from tokenizers import Tokenizer  # installed with sentence-transformers and faster-whisper
        self._tokens = Tokenizer.from_file(os.path.join(folder, "tokenizer.json"))
        self._tokens.no_padding()
        self._tokens.enable_truncation(MAX_TOKENS)
        self._weights = _read_weights(os.path.join(folder, "model.safetensors"))

    def encode(self, text: str, **_: object) -> np.ndarray:
        """A float32 vector of length 1. The options are sentence-transformers' own; this model always normalizes."""
        return embed(self._weights, self._tokens.encode(text.strip()).ids, HEADS)


def load(model_name: str) -> MiniLm:
    if model_name not in NAMES:
        raise Unavailable(f"it can run only {NAMES[0]}")
    folder = _model_folder()
    try:
        model = MiniLm(folder)
        got = model.encode(CHECK_TEXT)
    except Exception as e:
        raise Unavailable(f"{e.__class__.__name__}: {e}"[:200]) from e
    if got.dtype != np.float32 or not np.allclose(got[:len(CHECK_VECTOR)], CHECK_VECTOR, atol=1e-3):
        raise Unavailable("the result for a known text is not right")
    return model


def _compare_with_store() -> int:
    """How close this model comes to the vectors PyTorch made: read only, and no saved text is shown."""
    import time
    store = os.environ.get("JARVIS_VECTOR_STORE_DIR") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "data", "vector")
    started = time.time()
    model = load(os.environ.get("EMBEDDING_MODEL", NAMES[0]))
    print(f"Model loaded in {time.time() - started:.1f} s; PyTorch loaded: {'torch' in sys.modules}")
    with open(os.path.join(store, "texts.json"), encoding="utf-8") as f:
        texts = json.load(f)["texts"]
    saved = np.load(os.path.join(store, "embeddings.npy"))
    started = time.time()
    made = np.array([model.encode(t) for t in texts])
    each = (time.time() - started) / max(1, len(texts))
    same = (made * saved).sum(1)
    change = np.abs(made @ made.T - saved @ saved.T).max()
    good = bool(len(texts)) and same.min() > 0.9999 and change < 0.001
    print(f"{len(texts)} saved texts, {each * 1000:.0f} ms each")
    print(f"Closest to the saved vector: {same.max():.6f}, furthest: {same.min():.6f} (1 is the same)")
    print(f"Largest change in a search score: {change:.6f}")
    print("RESULT: the same" if good else "RESULT: NOT the same")
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(_compare_with_store())
