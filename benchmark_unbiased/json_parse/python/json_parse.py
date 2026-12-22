import json
import sys


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else "json_50mb.json"
    with open(path, "r", encoding="utf-8") as f:
        data = json.load(f)
    total = 0
    for item in data:
        total += item["meta"]["nested"]["amount"]
    print(f"count={len(data)}")
    print(f"sum={total}")


if __name__ == "__main__":
    main()
