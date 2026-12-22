#!/usr/bin/env python3
"""Generate deterministic benchmark input files for benchmark_unbiased."""
import os
import random
import hashlib
import time

BASE_DIR = os.path.dirname(os.path.abspath(__file__))
INPUT_DIR = os.path.join(BASE_DIR, "inputs")
SEED = 20261219


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(1024 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def build_vocab(rng, count=2000):
    syllables = [
        "al", "an", "ar", "as", "at", "be", "ca", "co", "de", "el", "en", "er",
        "es", "ha", "in", "is", "it", "la", "le", "li", "ma", "me", "na", "ne",
        "no", "on", "or", "pa", "ra", "re", "ri", "ro", "se", "si", "so", "ta",
        "te", "ti", "to", "un", "ur", "ve", "wi", "zo", "br", "cl", "dr", "fl",
        "gr", "pl", "pr", "sc", "sh", "sp", "st", "th", "tr", "ch", "qu", "wh",
    ]
    seen = set()
    words = []
    while len(words) < count:
        k = rng.randint(2, 4)
        w = "".join(rng.choice(syllables) for _ in range(k))
        if w in seen:
            continue
        seen.add(w)
        # Apply deterministic mixed casing variants
        r = rng.random()
        if r < 0.15:
            w = w.capitalize()
        elif r < 0.22:
            w = w.upper()
        words.append(w)
    return words


def generate_word_count_100mb():
    target_size = 104_857_600  # Exact 100 MiB
    out_path = os.path.join(INPUT_DIR, "word_count_100mb.txt")
    t0 = time.perf_counter()
    rng = random.Random(SEED)
    vocab = build_vocab(rng, 2000)
    # Zipf-like weights so top 100 words have distinct, skewed frequencies
    weights = [1.0 / ((i + 1) ** 0.85) for i in range(len(vocab))]
    # Build a large deterministic pool of 200,000 tokens once, then cycle with seeded punctuation
    pool = rng.choices(vocab, weights=weights, k=200_000)
    seps = [" ", " ", " ", " ", ", ", ". ", "; ", "\n"]
    sep_pool = [rng.choice(seps) for _ in range(200_000)]

    # Pre-build ~4 MiB chunk blocks using the seeded pool
    written = 0
    idx = 0
    with open(out_path, "wb") as f:
        while written < target_size:
            parts = []
            chunk_len = 0
            while chunk_len < 1_048_576:
                w = pool[idx % len(pool)]
                s = sep_pool[(idx * 7 + (idx // len(pool))) % len(sep_pool)]
                # Occasional uppercase/lowercase flip for case-insensitivity verification
                if (idx & 31) == 0:
                    w = w.upper()
                elif (idx & 15) == 0:
                    w = w.capitalize()
                piece = w + s
                parts.append(piece)
                chunk_len += len(piece)
                idx += 1
            data = "".join(parts).encode("ascii")
            rem = target_size - written
            if len(data) > rem:
                data = data[:rem]
                # Ensure clean word boundary at EOF by replacing last byte with newline if needed
                if len(data) > 0:
                    data = data[:-1] + b"\n"
            f.write(data)
            written += len(data)
    dt = time.perf_counter() - t0
    print(f"word_count_100mb.txt: {os.path.getsize(out_path)} bytes, sha256={sha256_file(out_path)}, {dt:.2f}s")


def generate_json_50mb():
    target_size = 52_428_800  # ~50 MiB
    out_path = os.path.join(INPUT_DIR, "json_50mb.json")
    t0 = time.perf_counter()
    rng = random.Random(SEED)
    tags = build_vocab(rng, 256)
    expected_count = 0
    expected_sum = 0
    rec_id = 0
    size = 0
    with open(out_path, "wb") as f:
        f.write(b"[\n")
        size += 2
        buf = []
        buf_bytes = 0
        while size + buf_bytes < target_size - 4:
            tag = tags[rec_id % len(tags)].lower()
            amount = rng.randint(1, 10000)
            active = "true" if (rec_id & 1) == 0 else "false"
            if (rec_id % 7) == 0:
                line = (
                    f'{{"id":{rec_id},"active":{active},'
                    f'"meta":{{"tag":"{tag}\\"ok","flags":[1,2,3],"nested":{{"amount":{amount}}}}}}}'
                )
            else:
                line = (
                    f'{{"id":{rec_id},"meta":{{"tag":"{tag}","nested":{{"amount":{amount}}}}}}}'
                )
            prefix = "" if rec_id == 0 else ",\n"
            entry = (prefix + line).encode("ascii")
            if size + buf_bytes + len(entry) > target_size - 3:
                break
            buf.append(entry)
            buf_bytes += len(entry)
            expected_count += 1
            expected_sum += amount
            rec_id += 1
            if buf_bytes >= 1_048_576:
                f.write(b"".join(buf))
                size += buf_bytes
                buf.clear()
                buf_bytes = 0
        if buf:
            f.write(b"".join(buf))
            size += buf_bytes
        f.write(b"\n]\n")
        size += 3

    meta_path = os.path.join(INPUT_DIR, "json_50mb_expected.txt")
    with open(meta_path, "w", encoding="ascii", newline="\n") as mf:
        mf.write(f"count={expected_count}\nsum={expected_sum}\n")

    dt = time.perf_counter() - t0
    print(f"json_50mb.json: {os.path.getsize(out_path)} bytes, count={expected_count}, sum={expected_sum}, sha256={sha256_file(out_path)}, {dt:.2f}s")


def generate_traps_inputs():
    empty_path = os.path.join(INPUT_DIR, "empty.txt")
    with open(empty_path, "wb") as f:
        pass
    utf8_path = os.path.join(INPUT_DIR, "utf8_sample.txt")
    # "café🚀" -> c(1) a(1) f(1) é(2: C3 A9) 🚀(4: F0 9F 9A 80) = 9 bytes, 5 Unicode scalar values
    data = b"caf\xc3\xa9\xf0\x9f\x9a\x80"
    with open(utf8_path, "wb") as f:
        f.write(data)
    print(f"empty.txt: {os.path.getsize(empty_path)} bytes")
    print(f"utf8_sample.txt: {os.path.getsize(utf8_path)} bytes, text={data.decode('utf-8')!r}, codepoints={len(data.decode('utf-8'))}")


def main():
    os.makedirs(INPUT_DIR, exist_ok=True)
    generate_word_count_100mb()
    generate_json_50mb()
    generate_traps_inputs()


if __name__ == "__main__":
    main()
