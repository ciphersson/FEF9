#!/usr/bin/env python3
"""FEF9 v1.0.0 Conformance Suite Runner (Stage-0 and optional Stage-2)."""

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def parse_headers(path: Path) -> dict:
    meta = {"SPEC": "?", "EXPECT": "PASS", "MODE": "managed", "STAGE2": "no"}
    with path.open("r", encoding="utf-8") as f:
        for _ in range(8):
            line = f.readline()
            if not line.startswith("//"):
                break
            body = line[2:].strip()
            if ":" in body:
                k, v = body.split(":", 1)
                meta[k.strip().upper()] = v.strip()
    return meta


def run_case(compiler: Path, file_path: Path, meta: dict, is_stage2: bool, tmp: Path):
    expect = meta["EXPECT"]
    mode = meta["MODE"].lower()
    if expect == "HELPER":
        return True, "helper"

    mode_args = ["--mode=bare"] if mode == "bare" else []

    if expect == "CHECK_PASS":
        cmd = [str(compiler), "check", str(file_path)] + mode_args
        res = subprocess.run(cmd, capture_output=True, text=True)
        ok = res.returncode == 0
        return ok, "" if ok else (res.stdout + res.stderr).strip()

    if expect == "PASS":
        exe = tmp / (file_path.stem + ("_s2.exe" if is_stage2 else "_s0.exe"))
        bcmd = [str(compiler), "build", str(file_path), "-o", str(exe)] + mode_args
        bres = subprocess.run(bcmd, capture_output=True, text=True)
        if bres.returncode != 0:
            return False, f"build failed: {bres.stdout}{bres.stderr}".strip()
        rres = subprocess.run([str(exe)], capture_output=True, text=True)
        ok = rres.returncode == 0
        return ok, "" if ok else f"exit={rres.returncode} out={rres.stdout}{rres.stderr}".strip()

    if expect.startswith("FAIL "):
        code = expect.split(" ", 1)[1].strip()
        cmd = [str(compiler), "check", str(file_path)] + mode_args
        res = subprocess.run(cmd, capture_output=True, text=True)
        out = res.stdout + res.stderr
        ok = (res.returncode != 0) and (code in out)
        return ok, "" if ok else f"expected FAIL {code}, rc={res.returncode}, out={out.strip()}"

    if expect.startswith("LINT "):
        if is_stage2:
            return True, "skip-lint-stage2"
        code = expect.split(" ", 1)[1].strip()
        cmd = [str(compiler), "lint", str(file_path)]
        res = subprocess.run(cmd, capture_output=True, text=True)
        out = res.stdout + res.stderr
        ok = code in out
        return ok, "" if ok else f"expected LINT {code}, out={out.strip()}"

    if expect.startswith("RUN_TRAP "):
        code = expect.split(" ", 1)[1].strip()
        exe = tmp / (file_path.stem + ("_trap_s2.exe" if is_stage2 else "_trap_s0.exe"))
        bcmd = [str(compiler), "build", str(file_path), "--check-ub", "-o", str(exe)] + mode_args
        bres = subprocess.run(bcmd, capture_output=True, text=True)
        if bres.returncode != 0:
            return False, f"build failed: {bres.stdout}{bres.stderr}".strip()
        rres = subprocess.run([str(exe)], capture_output=True, text=True)
        out = rres.stdout + rres.stderr
        ok = (rres.returncode != 0) and (code in out)
        return ok, "" if ok else f"expected TRAP {code}, rc={rres.returncode}, out={out.strip()}"

    return False, f"unknown EXPECT directive: {expect}"


def run_suite(label: str, compiler: Path, root: Path, stage2_only: bool) -> int:
    passed = 0
    failed = 0
    skipped = 0
    by_sec = {}
    with tempfile.TemporaryDirectory(prefix="fef9_conf_") as td:
        tmp = Path(td)
        for sec_dir in sorted(p for p in root.iterdir() if p.is_dir() and p.name.startswith("sec")):
            sec_pass = 0
            sec_fail = 0
            for f in sorted(sec_dir.glob("*.fef9")):
                meta = parse_headers(f)
                if meta["EXPECT"] == "HELPER":
                    continue
                if stage2_only and meta["STAGE2"].lower() != "yes":
                    skipped += 1
                    continue
                ok, detail = run_case(compiler, f, meta, stage2_only, tmp)
                if ok:
                    passed += 1
                    sec_pass += 1
                else:
                    failed += 1
                    sec_fail += 1
                    print(f"  [FAIL] {label} {sec_dir.name}/{f.name} (spec {meta['SPEC']}): {detail}")
            by_sec[sec_dir.name] = (sec_pass, sec_fail)

    print(f"=== Conformance Report: {label} ===")
    for sec, (sp, sf) in by_sec.items():
        print(f"  {sec:24s} pass={sp:2d}  fail={sf:2d}")
    print(f"TOTAL {label}: passed={passed}, failed={failed}, skipped={skipped}")
    return failed


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--stage0", default=str(Path(__file__).resolve().parents[2] / "fef9c" / "target" / "release" / "fef9c.exe"))
    ap.add_argument("--stage2", default="")
    args = ap.parse_args()

    root = Path(__file__).resolve().parent
    failures = 0
    failures += run_suite("Stage-0", Path(args.stage0), root, stage2_only=False)
    if args.stage2:
        failures += run_suite("Stage-2", Path(args.stage2), root, stage2_only=True)
    return 1 if failures > 0 else 0


if __name__ == "__main__":
    sys.exit(main())
