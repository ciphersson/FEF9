#!/usr/bin/env python3
"""Run FEF9 Borrow Checker Adversarial Test Suite against fef9c v1.2.0 and capture verbatim output."""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUITE_DIR = Path(__file__).resolve().parent
COMPILER = ROOT / "fef9c" / "target" / "release" / "fef9c.exe"
TMP_DIR = ROOT / ".tmp_adv"


def sanitize_text(txt: str) -> str:
    root_win = str(ROOT)
    root_fwd = root_win.replace("\\", "/")
    return (
        txt.replace(root_win + "\\", "")
        .replace(root_win + "/", "")
        .replace(root_win, "<repo>")
        .replace(root_fwd + "/", "")
        .replace(root_fwd, "<repo>")
        .replace(str(TMP_DIR) + "\\", "<tmp>/")
        .replace(str(TMP_DIR) + "/", "<tmp>/")
        .replace(str(TMP_DIR), "<tmp>")
    )


def run_cmd(args, timeout=15, env=None):
    try:
        proc = subprocess.run(
            args,
            capture_output=True,
            text=True,
            timeout=timeout,
            env=env,
            cwd=str(ROOT),
        )
        return {
            "rc": proc.returncode,
            "stdout": sanitize_text(proc.stdout),
            "stderr": sanitize_text(proc.stderr),
            "timed_out": False,
        }
    except subprocess.TimeoutExpired as e:
        so = (e.stdout or "") if isinstance(e.stdout, str) else ""
        se = (e.stderr or "") if isinstance(e.stderr, str) else ""
        return {
            "rc": -1,
            "stdout": sanitize_text(so),
            "stderr": sanitize_text(se),
            "timed_out": True,
        }


def main():
    if not COMPILER.exists():
        print(f"ERROR: compiler not found: {COMPILER}", file=sys.stderr)
        return 1

    TMP_DIR.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env["TMP"] = str(TMP_DIR)
    env["TEMP"] = str(TMP_DIR)

    results = []
    files = sorted(SUITE_DIR.glob("*.fef9"))
    try:
        for fp in files:
            name = fp.stem
            print(f"[RUN] {name} ...", flush=True)
            entry = {
                "file": fp.name,
                "name": name,
                "check": run_cmd([str(COMPILER), "check", str(fp)], timeout=20, env=env),
                "builds": {},
            }
            if entry["check"]["rc"] == 0:
                for mode_name, extra in [
                    ("debug", []),
                    ("release", ["--release"]),
                    ("check_ub", ["--check-ub"]),
                ]:
                    out_exe = TMP_DIR / f"{name}_{mode_name}.exe"
                    b = run_cmd(
                        [str(COMPILER), "build", str(fp)] + extra + ["-o", str(out_exe)],
                        timeout=30,
                        env=env,
                    )
                    r = None
                    if b["rc"] == 0 and out_exe.exists():
                        r = run_cmd([str(out_exe)], timeout=10, env=env)
                    entry["builds"][mode_name] = {"build": b, "run": r}
            results.append(entry)
            status = "CHECK-OK" if entry["check"]["rc"] == 0 else f"CHECK-FAIL({entry['check']['rc']})"
            print(f"      -> {status}", flush=True)
    finally:
        if TMP_DIR.exists():
            shutil.rmtree(TMP_DIR, ignore_errors=True)

    out_path = SUITE_DIR / "raw_results.json"
    out_path.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(f"Wrote {len(results)} results to {out_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
