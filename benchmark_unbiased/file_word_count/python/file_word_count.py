import re
import sys
from collections import Counter


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else "word_count_100mb.txt"
    with open(path, "rb") as f:
        data = f.read().lower()
    counts = Counter(re.findall(rb"[a-z]+", data))
    items = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))
    for word, cnt in items[:100]:
        print(f"{word.decode('ascii')} {cnt}")


if __name__ == "__main__":
    main()
