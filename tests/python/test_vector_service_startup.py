"""
tests/python/test_vector_service_startup.py
─────────────────────────────────────────────────────────────────────────────
The vector service's startup and write path, as seen in a real Windows log:

  - The model loaded inside FastAPI's startup hook, and uvicorn accepts no
    connections until that returns: on a slow PC, three and a half minutes of
    refused connections. The model now loads in the background; /liveness
    answers at once and the endpoints report 503 until it is ready.
  - The write queue resolved its futures with future.get_event_loop(), which
    asyncio.Future does not have. Every write raised in the worker, its future
    was never resolved, and the request hung until the 30 s timeout.
  - Every start made ~25 requests to huggingface.co although the model was
    cached. The cache is tried first (local_files_only), with a download only
    when that fails, and a plain load on sentence-transformers < 2.3.
  - BatchEmbedReq used Pydantic v1's min_items / max_items.
  - Loading PyTorch was most of a 195 s first start (2026-12-23). The model
    now runs with NumPy (memory/miniLm.py); sentence-transformers is loaded
    only when that cannot be done.

Runs without sentence-transformers or the network: a stand-in module with a
slow constructor replaces it.
"""
import asyncio
import hashlib
import importlib
import json
import logging
import math
import os
import re
import struct
import sys
import tempfile
import time
import types
import warnings

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "memory"))

# The first sections are about loading with sentence-transformers, also on a PC that has the real model.
os.environ["JARVIS_VECTOR_TORCH"] = "true"

passed = failed = 0


def ok(label, condition, detail=""):
    global passed, failed
    if condition:
        print(f"  PASS: {label}" + (f" ({detail})" if detail else ""))
        passed += 1
    else:
        print(f"  FAIL: {label}" + (f" ({detail})" if detail else ""))
        failed += 1


LOAD_SECONDS = 1.0
calls = []  # kwargs of every SentenceTransformer(...) construction


class _Encoder:
    DIM = 16

    def encode(self, text, convert_to_numpy=True, normalize_embeddings=True, **_):
        if isinstance(text, list):
            return np.vstack([self.encode(t) for t in text])
        # Words hashed into buckets with a stable hash: the same in every run
        # (Python's hash() is salted per process, so the old random vectors
        # sometimes scored every fact below 0 and a search found nothing).
        v = np.zeros(self.DIM, dtype=np.float32)
        for word in re.findall(r"[a-z0-9']+", text.lower()):
            v[int(hashlib.sha256(word.encode()).hexdigest(), 16) % self.DIM] += 1.0
        if not v.any():
            v[0] = 1.0
        return v / np.linalg.norm(v)

    def get_sentence_embedding_dimension(self):
        return self.DIM


def install_fake_sentence_transformers(behaviour):
    """behaviour: 'cached' | 'not_cached' | 'old_version' | 'download_blocked'."""
    calls.clear()

    if behaviour == "old_version":
        class SentenceTransformer(_Encoder):  # no local_files_only parameter
            def __init__(self, model_name_or_path=None, modules=None, device=None):
                calls.append({})
                time.sleep(LOAD_SECONDS)
    else:
        class SentenceTransformer(_Encoder):
            def __init__(self, model_name_or_path=None, local_files_only=False, **kwargs):
                calls.append({"local_files_only": local_files_only})
                if behaviour in ("not_cached", "download_blocked") and local_files_only:
                    raise OSError("model not found in the local cache")
                if behaviour == "download_blocked":
                    raise OSError("403 Forbidden")
                time.sleep(LOAD_SECONDS)

    fake = types.ModuleType("sentence_transformers")
    fake.SentenceTransformer = SentenceTransformer
    sys.modules["sentence_transformers"] = fake


def fresh_module():
    os.environ["JARVIS_VECTOR_STORE_DIR"] = tempfile.mkdtemp(prefix="jarvis-vec-start-")
    os.environ["JARVIS_VECTOR_PERSIST"] = "false"
    sys.modules.pop("vectorMemory", None)
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        mod = importlib.import_module("vectorMemory")
    return mod, caught


async def wait_ready(mod, limit=10.0):
    t0 = time.time()
    while not mod._model_ready and time.time() - t0 < limit:
        await asyncio.sleep(0.05)
    return time.time() - t0


async def status_of(coro, limit=5.0):
    """HTTP status an endpoint coroutine would produce (200 on success).

    A call that does not finish within `limit` counts as 504, so a write that
    hangs (the get_event_loop bug) fails the test instead of hanging it.
    """
    from fastapi import HTTPException
    try:
        await asyncio.wait_for(coro, limit)
        return 200
    except HTTPException as exc:
        return exc.status_code
    except asyncio.TimeoutError:
        return 504


print("\n=== Vector Service Startup Test ===\n")

print("--- Cached model: server answers while the model loads ---")
install_fake_sentence_transformers("cached")
mod, import_warnings = fresh_module()


async def cached_scenario():
    t0 = time.time()
    cm = mod.lifespan(mod.app)
    await cm.__aenter__()
    entered = time.time() - t0
    ok("startup returns before the model has loaded", entered < LOAD_SECONDS / 2, f"{entered:.2f}s")
    ok("/liveness answers at once, model not ready, state loading",
       mod.api_liveness() == {"status": "alive", "model_ready": False, "model_state": "loading"}, str(mod.api_liveness()))
    ok("/health is 503 while loading", (await status_of(asyncio.to_thread(mod.api_health))) == 503)
    ok("/embed is 503 while loading", (await status_of(mod.api_embed(mod.EmbedReq(text="early")))) == 503)

    waited = await wait_ready(mod)
    ok("the model becomes ready in the background", mod._model_ready, f"{waited:.2f}s")
    ok("/health is 200 once ready", (await status_of(asyncio.to_thread(mod.api_health))) == 200)

    # Before the fix this hung until the 30 s request timeout.
    t1 = time.time()
    try:
        result = await asyncio.wait_for(mod.api_embed(mod.EmbedReq(text="my favourite food is biryani", fact_id="f1")), 3)
        ok("a write completes instead of hanging", True, f"{time.time() - t1:.3f}s → {str(result)[:60]}")
    except asyncio.TimeoutError:
        ok("a write completes instead of hanging", False, "no answer within 3 s")

    found = await mod.api_search(mod.SearchReq(query="my favourite food is biryani", top_k=1))
    hit = (found.get("results") or [{}])[0]
    ok("the written fact is searchable, with its id", hit.get("fact_id") == "f1", str(hit)[:80])

    batch = await asyncio.wait_for(mod.api_batch_embed(mod.BatchEmbedReq(texts=["alpha", "beta"])), 3)
    ok("a batch write completes", batch.get("count") == 2, str(batch)[:60])

    await cm.__aexit__(None, None, None)


asyncio.run(cached_scenario())
ok("the cached copy was tried first (local_files_only=True)", calls[:1] == [{"local_files_only": True}], str(calls))
ok("and nothing else was needed", len(calls) == 1, f"{len(calls)} construction(s)")
# The check is for vectorMemory.py using Pydantic v1 names (min_items, …):
# Pydantic's own deprecation warnings, or any deprecation raised from
# vectorMemory.py. A library's own deprecation inside its code is not ours:
# fastapi 0.165 imports opentelemetry._logs, deprecated in opentelemetry-api
# 1.46 (python-checks CI, 2026-12-05). It is still shown in the detail.
def _deprecation(w):
    return "Deprecat" in type(w.message).__name__ or "deprecated" in str(w.message)


def _pydantic_or_ours(w):
    src = str(w.filename).replace("\\", "/")
    return "Pydantic" in type(w.message).__name__ or "/pydantic/" in src or src.endswith("/vectorMemory.py")


ok("importing emits no Pydantic deprecation warnings",
   not any(_deprecation(w) and _pydantic_or_ours(w) for w in import_warnings),
   "; ".join(f"{str(w.message)[:60]} ({os.path.basename(str(w.filename))})" for w in import_warnings))
ok("per-request HTTP logging from the HF client is silenced", logging.getLogger("httpx").level >= logging.WARNING)

print("\n--- Batch size limits (Pydantic v2 names) ---")
from pydantic import ValidationError  # noqa: E402

for label, texts, valid in (("empty batch rejected", [], False), ("65 texts rejected", ["x"] * 65, False), ("64 texts accepted", ["x"] * 64, True)):
    try:
        mod.BatchEmbedReq(texts=texts)
        ok(label, valid)
    except ValidationError:
        ok(label, not valid)

print("\n--- Model not cached yet: downloaded once ---")
install_fake_sentence_transformers("not_cached")
mod, _ = fresh_module()


async def not_cached_scenario():
    cm = mod.lifespan(mod.app)
    await cm.__aenter__()
    await wait_ready(mod)
    ok("the model still loads", mod._model_ready)
    await cm.__aexit__(None, None, None)


asyncio.run(not_cached_scenario())
ok("cache first, then a normal (downloading) load", calls == [{"local_files_only": True}, {"local_files_only": False}], str(calls))

print("\n--- sentence-transformers < 2.3 (no local_files_only) ---")
install_fake_sentence_transformers("old_version")
mod, _ = fresh_module()


async def old_version_scenario():
    cm = mod.lifespan(mod.app)
    await cm.__aenter__()
    await wait_ready(mod)
    ok("the model loads with the old signature", mod._model_ready)
    await cm.__aexit__(None, None, None)


asyncio.run(old_version_scenario())
ok("one plain load after the TypeError", len(calls) == 1, str(calls))

print("\n--- The download is blocked: reported as failed, not loading forever ---")
install_fake_sentence_transformers("download_blocked")
mod, _ = fresh_module()


async def blocked_scenario():
    from fastapi import HTTPException
    cm = mod.lifespan(mod.app)
    await cm.__aenter__()
    t0 = time.time()
    while mod.api_liveness().get("model_state") == "loading" and time.time() - t0 < 5:
        await asyncio.sleep(0.05)
    live = mod.api_liveness()
    ok("/liveness says failed, with the reason", live.get("model_state") == "failed" and "403 Forbidden" in live.get("model_error", ""), str(live))
    try:
        mod.api_health()
        ok("/health is 503 with state failed", False, "answered 200")
    except HTTPException as exc:
        ok("/health is 503 with state failed (not just 'not ready')", exc.status_code == 503 and exc.detail.get("state") == "failed", str(exc.detail))
    ok("the model is not marked ready", not mod._model_ready)
    await cm.__aexit__(None, None, None)


asyncio.run(blocked_scenario())

# ── The model without PyTorch (memory/miniLm.py) ─────────────────────────────
print("\n--- The model runs with NumPy, without PyTorch ---")
try:
    import miniLm
except ImportError:
    miniLm = None


def tiny_model(seed=7, words=40, size=8, layers=2, inner=16):
    """A BERT of the same shape as all-MiniLM-L6-v2, small and with random numbers."""
    rng = np.random.default_rng(seed)
    shapes = {"embeddings.word_embeddings": (words, size), "embeddings.position_embeddings": (300, size), "embeddings.token_type_embeddings": (2, size)}
    w = {f"{n}.weight": rng.normal(size=sh) for n, sh in shapes.items()}
    dense = {"attention.self.query": (size, size), "attention.self.key": (size, size), "attention.self.value": (size, size),
             "attention.output.dense": (size, size), "intermediate.dense": (inner, size), "output.dense": (size, inner)}
    for i in range(layers):
        for n, sh in dense.items():
            w[f"encoder.layer.{i}.{n}.weight"] = rng.normal(size=sh)
            w[f"encoder.layer.{i}.{n}.bias"] = rng.normal(size=sh[0])
    for n in ["embeddings.LayerNorm"] + [f"encoder.layer.{i}.{p}.LayerNorm" for i in range(layers) for p in ("attention.output", "output")]:
        w[f"{n}.weight"] = rng.normal(1, 0.1, size=size)
        w[f"{n}.bias"] = rng.normal(size=size)
    return {k: v.astype(np.float32) for k, v in w.items()}


def by_the_book(w, ids, heads, layers=2):
    """BERT written out one number at a time, from its definition, to check miniLm.embed against."""
    size = w["embeddings.word_embeddings.weight"].shape[1]
    per = size // heads

    def dense(row, name):
        W, b = w[f"{name}.weight"], w[f"{name}.bias"]
        return [sum(float(W[o][i]) * row[i] for i in range(len(row))) + float(b[o]) for o in range(len(b))]

    def norm(row, name):
        mean = sum(row) / len(row)
        spread = math.sqrt(sum((v - mean) ** 2 for v in row) / len(row) + 1e-12)
        return [(v - mean) / spread * float(w[f"{name}.weight"][i]) + float(w[f"{name}.bias"][i]) for i, v in enumerate(row)]

    rows = [norm([float(w["embeddings.word_embeddings.weight"][t][i] + w["embeddings.position_embeddings.weight"][p][i] + w["embeddings.token_type_embeddings.weight"][0][i])
                  for i in range(size)], "embeddings.LayerNorm") for p, t in enumerate(ids)]
    for layer in range(layers):
        at = f"encoder.layer.{layer}"
        q, k, v = ([dense(r, f"{at}.attention.self.{n}") for r in rows] for n in ("query", "key", "value"))
        out = []
        for a in range(len(rows)):
            joined = []
            for h in range(heads):
                part = range(h * per, (h + 1) * per)
                scores = [math.exp(sum(q[a][i] * k[b][i] for i in part) / math.sqrt(per)) for b in range(len(rows))]
                joined += [sum(scores[b] * v[b][i] for b in range(len(rows))) / sum(scores) for i in part]
            mixed = dense(joined, f"{at}.attention.output.dense")
            row = norm([rows[a][i] + mixed[i] for i in range(size)], f"{at}.attention.output.LayerNorm")
            inner = [x * 0.5 * (1 + math.erf(x / math.sqrt(2))) for x in dense(row, f"{at}.intermediate.dense")]
            last = dense(inner, f"{at}.output.dense")
            out.append(norm([row[i] + last[i] for i in range(size)], f"{at}.output.LayerNorm"))
        rows = out
    mean = [sum(r[i] for r in rows) / len(rows) for i in range(size)]
    length = math.sqrt(sum(m * m for m in mean))
    return [m / length for m in mean]


class _Tokens:
    """Stands in for tokenizers.Tokenizer: one id per word."""
    limit = None

    @classmethod
    def from_file(cls, path):
        assert os.path.isfile(path)
        return cls()

    def no_padding(self):
        pass

    def enable_truncation(self, limit):
        self.limit = limit

    def encode(self, text):
        ids = [1] + [3 + int(hashlib.sha256(x.encode()).hexdigest(), 16) % 37 for x in re.findall(r"[a-z0-9']+", text.lower())]
        return types.SimpleNamespace(ids=ids[:self.limit - 1] + [2])


def cached_model(weights, files=("model.safetensors", "tokenizer.json"), broken=False):
    """A model folder as huggingface_hub keeps it."""
    hub = tempfile.mkdtemp(prefix="jarvis-hub-")
    repo = os.path.join(hub, "models--sentence-transformers--all-MiniLM-L6-v2")
    snapshot = os.path.join(repo, "snapshots", "abc123")
    os.makedirs(snapshot)
    os.makedirs(os.path.join(repo, "refs"))
    with open(os.path.join(repo, "refs", "main"), "w", encoding="utf-8") as f:
        f.write("abc123")
    header, at = {"__metadata__": {"format": "pt"}, "embeddings.position_ids": {"dtype": "I64", "shape": [1, 0], "data_offsets": [0, 0]}}, 0
    for name, a in weights.items():
        header[name] = {"dtype": "F32", "shape": list(a.shape), "data_offsets": [at, at + a.nbytes]}
        at += a.nbytes
    head = json.dumps(header).encode()
    if "model.safetensors" in files:
        with open(os.path.join(snapshot, "model.safetensors"), "wb") as f:
            f.write(b"not a model" if broken else struct.pack("<Q", len(head)) + head + b"".join(a.tobytes() for a in weights.values()))
    if "tokenizer.json" in files:
        open(os.path.join(snapshot, "tokenizer.json"), "w").close()
    return hub


PLACES = ("HF_HUB_CACHE", "HUGGINGFACE_HUB_CACHE", "HF_HOME", "SENTENCE_TRANSFORMERS_HOME", "XDG_CACHE_HOME", "EMBEDDING_MODEL", "JARVIS_VECTOR_TORCH")


def start(**env):
    """Loads the service's model with these settings: (the model, log lines)."""
    for name in PLACES:
        os.environ.pop(name, None)
    os.environ.setdefault("HOME", "/")
    os.environ.update(HF_HOME=tempfile.mkdtemp(prefix="jarvis-no-models-"))
    os.environ.update(env)
    install_fake_sentence_transformers("cached")
    mod, _ = fresh_module()
    lines = []
    handler = logging.Handler()
    handler.emit = lambda rec: lines.append(rec.getMessage())
    mod.log.addHandler(handler)
    try:
        mod._get_model()
    finally:
        mod.log.removeHandler(handler)
    return mod, "\n".join(lines)


if miniLm is None:
    ok("memory/miniLm.py exists", False)
else:
    LOAD_SECONDS = 0.0
    w = tiny_model()
    worst = 0.0
    for ids in ([1, 2], [1, 5, 9, 2], [1] + list(range(3, 38)) + [2]):
        worst = max(worst, float(np.abs(miniLm.embed(w, ids, 2) - by_the_book(w, ids, 2)).max()))
    ok("the same numbers as BERT worked out by its definition", worst < 1e-5, f"largest difference {worst:.1e}")
    x = np.linspace(-6, 6, 4001)
    ok("the error function is right", float(np.abs(miniLm._erf(x) - [math.erf(v) for v in x]).max()) < 2e-7)

    # From here the tiny model is "the real one": its own known text, and two heads.
    real_tokens = sys.modules.get("tokenizers")
    sys.modules["tokenizers"] = types.SimpleNamespace(Tokenizer=_Tokens)
    real = (miniLm.HEADS, miniLm.CHECK_VECTOR)
    miniLm.HEADS = 2
    t = _Tokens()
    t.enable_truncation(miniLm.MAX_TOKENS)
    miniLm.CHECK_VECTOR = by_the_book(w, t.encode(miniLm.CHECK_TEXT).ids, 2)
    hub = cached_model(w)
    try:
        mod, said = start(HF_HUB_CACHE=hub)
        ok("the service uses it, and sentence-transformers is not loaded", isinstance(mod._model, miniLm.MiniLm) and calls == [], f"{type(mod._model).__name__}, {calls}")
        v = mod._model.encode("open notepad", convert_to_numpy=True, normalize_embeddings=True)
        ok("…a vector as before: float32, length 1", v.dtype == np.float32 and v.shape == (8,) and abs(float(np.linalg.norm(v)) - 1) < 1e-5, f"{v.dtype} {v.shape}")
        ok("…a very long text is cut at the model's limit, not refused", mod._model.encode("word " * 5000).shape == (8,))

        async def numpy_scenario():
            cm = mod.lifespan(mod.app)
            await cm.__aenter__()
            await wait_ready(mod)
            await asyncio.wait_for(mod.api_embed(mod.EmbedReq(text="my favourite food is biryani", fact_id="f1")), 3)
            found = await mod.api_search(mod.SearchReq(query="my favourite food is biryani", top_k=1))
            ok("…a fact is saved and found through the service", mod._model_ready and (found.get("results") or [{}])[0].get("fact_id") == "f1", str(found)[:100])
            await cm.__aexit__(None, None, None)
        asyncio.run(numpy_scenario())

        for name, value in (("HUGGINGFACE_HUB_CACHE", hub), ("SENTENCE_TRANSFORMERS_HOME", hub)):
            mod, said = start(**{name: value})
            ok(f"the model is found through {name}", calls == [], said.splitlines()[-1][:120])
        home = tempfile.mkdtemp(prefix="jarvis-hf-home-")
        os.rename(hub, os.path.join(home, "hub"))
        hub = os.path.join(home, "hub")
        mod, said = start(HF_HOME=home)
        ok("the model is found through HF_HOME", calls == [], said.splitlines()[-1][:120])

        print("\n--- When it cannot: sentence-transformers, as before, and the log says why ---")
        other = cached_model(tiny_model(seed=8))
        for what, env, why in (
            ("the model is not on this PC", {}, "not in the local cache"),
            ("an old copy without model.safetensors", {"HF_HUB_CACHE": cached_model(w, files=("tokenizer.json",))}, "no model.safetensors"),
            ("a damaged file", {"HF_HUB_CACHE": cached_model(w, broken=True)}, "Error"),
            ("a file with other numbers", {"HF_HUB_CACHE": other}, "known text"),
            ("another model is chosen", {"HF_HUB_CACHE": hub, "EMBEDDING_MODEL": "all-mpnet-base-v2"}, "can run only"),
            ("JARVIS_VECTOR_TORCH=true", {"HF_HUB_CACHE": hub, "JARVIS_VECTOR_TORCH": "true"}, "JARVIS_VECTOR_TORCH"),
        ):
            mod, said = start(**env)
            ok(what, len(calls) == 1 and not isinstance(mod._model, miniLm.MiniLm) and why in said, said.replace("\n", " | ")[:200])
        sys.modules["tokenizers"] = None
        mod, said = start(HF_HUB_CACHE=hub)
        ok("the tokenizers package is missing", len(calls) == 1 and "tokenizers" in said, said.replace("\n", " | ")[:200])
    finally:
        miniLm.HEADS, miniLm.CHECK_VECTOR = real
        if real_tokens is None:
            sys.modules.pop("tokenizers", None)
        else:
            sys.modules["tokenizers"] = real_tokens

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
