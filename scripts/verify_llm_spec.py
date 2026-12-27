#!/usr/bin/env python3
"""Verify FEF9_LLM_SPEC.md token budget (2k-4k), snippets (check+lint), llms.txt, and dash hygiene."""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import tiktoken


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument(
        "--compiler",
        default=str(
            Path(__file__).resolve().parents[1]
            / "fef9c"
            / "target"
            / "release"
            / ("fef9c.exe" if os.name == "nt" else "fef9c")
        ),
    )
    args = ap.parse_args()

    root = Path(__file__).resolve().parents[1]
    spec_path = root / "FEF9_LLM_SPEC.md"
    llms_path = root / "llms.txt"
    compiler = Path(args.compiler)

    assert spec_path.exists(), f"Missing {spec_path}"
    assert llms_path.exists(), f"Missing {llms_path}"
    assert compiler.exists(), f"Missing compiler binary: {compiler}"

    spec_text = spec_path.read_text(encoding="utf-8")
    llms_text = llms_path.read_text(encoding="utf-8")

    # 1. Dash hygiene
    for label, txt in [("FEF9_LLM_SPEC.md", spec_text), ("llms.txt", llms_text)]:
        em = txt.count("\u2014")
        en = txt.count("\u2013")
        assert em == 0 and en == 0, f"{label} contains em={em}, en={en} dashes"

    # 2. Real BPE token budget check (2,000 <= tokens <= 4,000 on BOTH encodings)
    counts = {}
    for enc_name in ("cl100k_base", "o200k_base"):
        enc = tiktoken.get_encoding(enc_name)
        n = len(enc.encode(spec_text))
        counts[enc_name] = n
        print(f"[tokens] {enc_name}: {n}")
        assert 2000 <= n <= 4000, f"{enc_name} token count {n} outside [2000, 4000]"

    # 3. Extract and check+lint every ```fef9 block
    blocks = re.findall(r"```fef9\r?\n(.*?)```", spec_text, flags=re.DOTALL)
    assert len(blocks) >= 10, f"Expected 10+ canonical snippets, found {len(blocks)}"
    print(f"[snippets] Found {len(blocks)} ```fef9 blocks")

    failed = 0
    with tempfile.TemporaryDirectory(prefix="fef9_llmspec_") as td:
        tmp = Path(td)
        for idx, code in enumerate(blocks, 1):
            is_bare = "// MODE: bare" in code
            fp = tmp / f"pattern_{idx:02d}.fef9"
            fp.write_text(code, encoding="utf-8")
            mode_args = ["--mode=bare"] if is_bare else []

            chk = subprocess.run(
                [str(compiler), "check", str(fp)] + mode_args,
                capture_output=True,
                text=True,
            )
            if chk.returncode != 0:
                print(f"  [FAIL CHECK] pattern_{idx:02d}: {(chk.stdout + chk.stderr).strip()}")
                failed += 1
                continue

            lnt = subprocess.run(
                [str(compiler), "lint", str(fp)],
                capture_output=True,
                text=True,
            )
            lnt_out = lnt.stdout + lnt.stderr
            findings = None
            m = re.search(r"(\{.*\})", lnt_out, flags=re.DOTALL)
            if m:
                try:
                    data = json.loads(m.group(1))
                    findings = data.get("findings", [])
                except json.JSONDecodeError:
                    pass
            if lnt.returncode != 0 or findings is None or len(findings) != 0:
                print(f"  [FAIL LINT]  pattern_{idx:02d}: rc={lnt.returncode} out={lnt_out.strip()}")
                failed += 1
                continue

            tag = "bare" if is_bare else "managed"
            print(f"  [OK] pattern_{idx:02d} ({tag}): check=0, lint=0 findings")

    # 4. Verify every local relative path referenced in llms.txt exists
    rel_paths = re.findall(r"\[[^\]]+\]\(([^)]+)\)", llms_text)
    assert len(rel_paths) >= 5, f"Expected 5+ local links in llms.txt, found {len(rel_paths)}"
    for rp in rel_paths:
        if rp.startswith(("http://", "https://")):
            continue
        target = root / rp.split("#")[0]
        assert target.exists(), f"Broken link in llms.txt: {rp} -> {target}"
    print(f"[llms.txt] Verified {len(rel_paths)} links")

    if failed > 0:
        print(f"FAILED: {failed}/{len(blocks)} snippets failed check/lint")
        return 1

    print(f"PASS: cl100k={counts['cl100k_base']} o200k={counts['o200k_base']} snippets={len(blocks)}/{len(blocks)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
