"""What the model of the vector memory makes of a text, recorded from today's Python
(memory/miniLm.py): tests/recordings/meaning.jsonl. And the letters it changes, for
interface/memory/src/meaning/letters.txt.

    HF_HUB_CACHE=<folder with the model> python tests/record/meaning.py

It needs numpy, tokenizers (0.21) and the model, so it is run by hand; the test in
Rust needs none of them. Of the word list only the pieces that occur are kept: a
shorter list with every piece that was chosen gives the same choice.
"""

import json
import os
import sys
import unicodedata

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "memory"))

import numpy as np
from tokenizers import normalizers, pre_tokenizers

import miniLm

TEXTS = [
    "The user's favourite food is biryani, sir.", "User IS_A Vegetarian", "User IS_NOT Vegetarian", "hello world", "", " ", "a", "?", "I live in Peshawar.", "Where do I live?",
    "My mother's birthday is on 12/05/1968; don't forget!", "Müller naïve café Ångström ÉCOLE Straße", "ہاں جی بالکل، شکریہ", "नमस्ते दुनिया", "你好，世界 hello", "こんにちは世界 カタカナ", "안녕하세요", "Привет, мир", "Ελληνικά ΣΑΣ", "İstanbul ılık",
    "zero\u200bwidth\u00a0space\u2003em\tTab\nLine\r\nEnd", "\x00null\x07bell\ufffdreplaced", "supercalifragilisticexpialidocious antidisestablishmentarianism", "x" * 100, "x" * 101, "http://127.0.0.1:8000/embed?x=1&y=2", "C:\\Users\\me\\file.txt", "e-mail: a.b@c.example", "😀 smile 👨‍👩‍👧 family", "½ ² ① ﬁ Ⅷ",
    "[CLS] hello [SEP]", "[MASK]ed [mask] [UNK]", "cost: $5.00 (50% off) #1 @home *bold* _under_ ~x~ `code` ^up| {a} <b> = + -", "«quoted» “curly” ‘single’ – — … ¿que?", "don’t can't won't n't", "a\u0301 e\u0308 combined n\u0303", "word " * 300, "The model has a limit, " * 60, "JARVIS, open YouTube and play the last video", "10,000,000.55", "Ⅻ ℃ ™ © ® § ¶ † ‡ • ‰", "ǅ ǆ Ǆ ŉ ẞ ß", "\u202eright to left\u202c", "ＦＵＬＬ ｗｉｄｔｈ", "ا\u064eل\u0652ح", "क्षत्रिय किताब", "ก็ ไทย น้ำ", "\U0001d400\U0001d401 math", "𠀀 rare 㐀", "tab\u0085next\u2028line\u2029para",
]


def tiny(rng_state: int = 7):
    """A model of the same kind with 2 layers of 8 numbers, its weights from a simple rule."""
    count = 0

    def make(*shape):
        nonlocal count
        n = int(np.prod(shape))
        out = np.array([np.sin(0.7 * (count + i)) * 0.5 for i in range(n)], dtype="<f4").reshape(shape)
        count += n
        return out

    w = {
        "embeddings.word_embeddings.weight": make(20, 8), "embeddings.position_embeddings.weight": make(12, 8), "embeddings.token_type_embeddings.weight": make(2, 8),
        "embeddings.LayerNorm.weight": make(8) + np.float32(1), "embeddings.LayerNorm.bias": make(8),
    }
    for layer in range(2):
        at = f"encoder.layer.{layer}"
        for part, (o, i) in {"attention.self.query": (8, 8), "attention.self.key": (8, 8), "attention.self.value": (8, 8), "attention.output.dense": (8, 8), "intermediate.dense": (16, 8), "output.dense": (8, 16)}.items():
            w[f"{at}.{part}.weight"] = make(o, i)
            w[f"{at}.{part}.bias"] = make(o)
        for part in ("attention.output.LayerNorm", "output.LayerNorm"):
            w[f"{at}.{part}.weight"] = make(8) + np.float32(1)
            w[f"{at}.{part}.bias"] = make(8)
    return w


def letters() -> str:
    """Every letter that is not itself after cleaning, in ranges: what goes, what becomes a space, what
    stands alone, what loses its accent, and the signs between words."""
    clean = normalizers.BertNormalizer(clean_text=True, handle_chinese_chars=True, strip_accents=True, lowercase=False)
    split = pre_tokenizers.BertPreTokenizer()
    kinds: dict[str, list[int]] = {"gone": [], "space": [], "alone": [], "sign": []}
    other: list[tuple[int, str]] = []
    for code in range(0x110000):
        if 0xD800 <= code < 0xE000:
            continue
        c = chr(code)
        made = clean.normalize_str(f"a{c}b")[1:-1]
        if made == "":
            kinds["gone"].append(code)
        elif made == " ":
            kinds["space"].append(code)
        elif made == f" {c} ":
            kinds["alone"].append(code)
        elif 0xAC00 <= code < 0xD7A4:
            assert made == unicodedata.normalize("NFD", c), hex(code)  # by rule, in the program
        elif made != c:
            other.append((code, made))
        if made == c and len(split.pre_tokenize_str(f"a{c}b")) == 3:
            kinds["sign"].append(code)

    def ranges(codes):
        out = []
        for code in codes:
            if out and out[-1][1] == code - 1:
                out[-1][1] = code
            else:
                out.append([code, code])
        return " ".join(f"{a:x}" if a == b else f"{a:x}-{b:x}" for a, b in out)

    lines = [f"{kind} {ranges(codes)}" for kind, codes in kinds.items()]
    lines.append("becomes " + " ".join(f"{code:x}={'+'.join(f'{ord(c):x}' for c in made)}" for code, made in other))
    return "\n".join(lines) + "\n"


def main() -> None:
    model = miniLm.load("all-MiniLM-L6-v2")
    cases = []
    for text in TEXTS:
        got = model._tokens.encode(text.strip())
        vector = model.encode(text)
        cases.append({"in": {"text": text}, "out": {"pieces": got.tokens, "ids": got.ids, "vector": [round(float(x), 4) for x in vector[:8]]}})
    small = tiny()
    for ids in ([1, 2, 3], [19], [0, 5, 5, 7, 18, 2, 11, 3, 4, 9, 10, 12]):
        cases.append({"in": {"tiny": ids}, "out": [round(float(x), 5) for x in miniLm.embed(small, ids, 2)]})
    with open(os.path.join(here, "..", "recordings", "meaning.jsonl"), "w", encoding="utf-8", newline="\n") as f:
        for case in cases:
            f.write(json.dumps(case, ensure_ascii=False, separators=(",", ":")) + "\n")
    with open(os.path.join(here, "..", "..", "interface", "memory", "src", "meaning", "letters.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(letters())
    print(len(cases), "recorded")


if __name__ == "__main__":
    main()
