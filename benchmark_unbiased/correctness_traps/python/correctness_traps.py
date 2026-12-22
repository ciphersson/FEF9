import os
import sys


def main():
    d = sys.argv[1] if len(sys.argv) > 1 else "inputs"

    # Trap 1: i64 overflow (Python promotes to arbitrary-precision int)
    a = 9223372036854775807
    b = 1
    print(f"overflow={a + b} (arbitrary_precision_int)")

    # Trap 2: empty file
    with open(os.path.join(d, "empty.txt"), "rb") as f:
        empty_data = f.read()
    print(f"empty_bytes={len(empty_data)}")

    # Trap 3: byte vs Unicode scalar length/indexing on UTF-8 "café🚀"
    with open(os.path.join(d, "utf8_sample.txt"), "rb") as f:
        raw = f.read()
    text = raw.decode("utf-8")
    print(f"utf8_bytes={len(raw)} str_len_codepoints={len(text)} idx3_char={text[3]!r}")

    # Trap 4: sorting mixed-case strings (Unicode code-point order)
    words = ["Banana", "apple", "Cherry", "apricot", "APPLE"]
    print(f"sorted={','.join(sorted(words))}")


if __name__ == "__main__":
    main()
