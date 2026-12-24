"""
tests/python/test_vector_polarity.py
─────────────────────────────────────────────────────────────────────────────
Opposite facts are never duplicates in the vector store (memory/vectorMemory.py,
owner-approved 2026-12-10).

On the owner's PC the store refused "User IS_A Vegetarian" as a near-duplicate
(score 0.970) of a stale "User IS_NOT Vegetarian": an embedding model puts a
fact and its opposite almost on top of each other, and the guard did not read
"not". The fact list (memory/factPolarity.ts) has told them apart since
2026-12-06; the store must agree.

  1. _is_negative() agrees with memory/factPolarity.ts negative() on every line
     of tests/fixtures/fact-polarity.json
  2. /embed: a fact said the other way round is stored, not refused
  3. a near-duplicate said the same way round is still refused, as before
  4. the dedup scan keeps both of an opposite pair and still removes a
     same-polarity near-duplicate
  5. the store lists its entries (text and fact id) for the fact list's
     clean-up, read only: GET /entries

Runs without sentence-transformers: the encoder is a stand-in that ignores
"not" and small words, as a real embedding model nearly does.
"""
import hashlib
import importlib
import json
import os
import re
import shutil
import sys
import tempfile

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "memory"))
os.environ["JARVIS_VECTOR_TORCH"] = "true"  # its stand-in for sentence-transformers is used, also on a PC with the real model

passed = failed = 0


def ok(label, condition, detail=""):
    global passed, failed
    if condition:
        print(f"  PASS: {label}" + (f" ({detail})" if detail else ""))
        passed += 1
    else:
        print(f"  FAIL: {label}" + (f" ({detail})" if detail else ""))
        failed += 1


IGNORED = {"not", "no", "never", "is", "a", "an", "the", "i", "am", "do", "does", "don't", "don’t", "user"}


class OppositeBlindModel:
    """Words hashed into 32 buckets; negations and small words ignored, so a
    fact and its opposite get the same vector (score 1.0 ≥ 0.97)."""
    DIM = 32

    def encode(self, text, convert_to_numpy=True, normalize_embeddings=True):
        if isinstance(text, list):
            return np.vstack([self.encode(t) for t in text])
        v = np.zeros(self.DIM, dtype=np.float32)
        for word in re.findall(r"[a-z0-9'’]+", text.lower().replace("_", " ")):
            if word in IGNORED:
                continue
            v[int(hashlib.sha256(word.encode()).hexdigest(), 16) % self.DIM] += 1.0
        if not v.any():
            v[0] = 1.0
        return v / np.linalg.norm(v)


def fresh_module(store_dir):
    os.environ["JARVIS_VECTOR_STORE_DIR"] = store_dir
    os.environ["JARVIS_VECTOR_PERSIST"] = "false"
    sys.modules.pop("vectorMemory", None)
    mod = importlib.import_module("vectorMemory")
    mod._get_model = lambda: OppositeBlindModel()
    return mod


print("\n=== Opposite facts in the vector store ===\n")
store = tempfile.mkdtemp(prefix="jarvis-vec-polarity-")
try:
    m = fresh_module(store)

    # 1. The same polarity rule as memory/factPolarity.ts.
    with open(os.path.join(ROOT, "tests", "fixtures", "fact-polarity.json"), encoding="utf-8") as fh:
        cases = json.load(fh)["cases"]
    is_negative = getattr(m, "_is_negative", None)
    ok("1. vectorMemory has _is_negative()", callable(is_negative))
    if callable(is_negative):
        wrong = [t for t, want in cases if is_negative(t) != want]
        ok(f"1. it agrees with factPolarity.ts on all {len(cases)} examples", not wrong, "; ".join(wrong))

    # 2. The opposite fact is stored.
    mem = m.VectorMemory()
    mem._embed_sync("User IS_NOT Vegetarian", fact_id="1796880789596-aaaaaaa")
    r = mem._embed_sync("User IS_A Vegetarian", fact_id="1796880789597-bbbbbbb")
    ok("2. the stand-in encoder scores the pair as near-identical", float(np.dot(m._get_model().encode("User IS_A Vegetarian"), m._get_model().encode("User IS_NOT Vegetarian"))) >= m.NEAR_DEDUP_THRESHOLD)
    refused = ("near_duplicate", "exact_duplicate")
    ok("2. 'User IS_A Vegetarian' is stored next to 'User IS_NOT Vegetarian'", r.get("dedup") not in refused and len(mem._texts) == 2, json.dumps({k: v for k, v in r.items() if k != "embedding"}))
    r2 = mem._embed_sync("I don't like spicy food")
    r3 = mem._embed_sync("I like spicy food")
    ok("2. 'I like spicy food' is stored next to 'I don't like spicy food'", r2.get("dedup") not in refused and r3.get("dedup") not in refused and len(mem._texts) == 4)

    # 3. Same polarity is still a duplicate.
    r4 = mem._embed_sync("user is a vegetarian")
    ok("3. a same-polarity near-duplicate is still refused", r4.get("dedup") == "near_duplicate" and len(mem._texts) == 4, str(r4.get("dedup")))
    r5 = mem._embed_sync("User IS_NOT Vegetarian")
    ok("3. an exact duplicate is still refused", r5.get("dedup") == "exact_duplicate" and len(mem._texts) == 4, str(r5.get("dedup")))

    # 4. The dedup scan.
    scan = m.VectorMemory()
    scan._embed_sync("User IS_NOT Vegetarian", skip_dedup=True)
    scan._embed_sync("User IS_A Vegetarian", skip_dedup=True)
    scan._embed_sync("User LIKES coffee", skip_dedup=True)
    scan._embed_sync("user likes coffee!", skip_dedup=True)
    res = scan._dedup_scan_sync()
    ok("4. the scan keeps both of an opposite pair", "User IS_NOT Vegetarian" in scan._texts and "User IS_A Vegetarian" in scan._texts, str(scan._texts))
    ok("4. the scan still removes a same-polarity near-duplicate (the older one)", res["removed"] == 1 and "user likes coffee!" in scan._texts and "User LIKES coffee" not in scan._texts, str(res))

    # 5. Listing the entries.
    entries = getattr(mem, "entries", None)
    ok("5. the store lists its entries", callable(entries))
    if callable(entries):
        listed = entries()
        ok("5. each entry has its text and fact id", any(e.get("text") == "User IS_A Vegetarian" and e.get("fact_id") == "1796880789597-bbbbbbb" for e in listed) and len(listed) == len(mem._texts), str(listed[:2]))
    paths = [getattr(r, "path", "") for r in m.app.routes]
    ok("5. GET /entries is served", "/entries" in paths)
finally:
    shutil.rmtree(store, ignore_errors=True)

print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
