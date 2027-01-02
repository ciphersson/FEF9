#!/usr/bin/env python3
"""Offline, reproducible 60-task eval harness for FEF9 (Work Package 3.25)."""

import argparse
import hashlib
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path

try:
    import tiktoken
except ImportError:
    tiktoken = None


def sha256_str(s: str) -> str:
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def apply_json_fix(source: str, fix: dict) -> str | None:
    if not fix:
        return None
    sb = fix.get("start_byte")
    eb = fix.get("end_byte")
    old_text = fix.get("old_text")
    replacement = fix.get("replacement")
    if sb is None or eb is None or old_text is None or replacement is None:
        return None
    raw = source.encode("utf-8")
    if sb < 0 or eb < sb or eb > len(raw):
        return None
    if raw[sb:eb].decode("utf-8") != old_text:
        return None
    return (raw[:sb] + replacement.encode("utf-8") + raw[eb:]).decode("utf-8")


def run_cmd(cmd: list[str], cwd: Path | None = None, env: dict | None = None, timeout: int = 30) -> tuple[subprocess.CompletedProcess, float]:
    t0 = time.perf_counter()
    cp = subprocess.run(
        cmd,
        cwd=str(cwd) if cwd else None,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
    )
    return cp, (time.perf_counter() - t0) * 1000.0


def parse_json_output(text: str) -> dict | None:
    text = text.lstrip("\ufeff").strip()
    if not text:
        return None
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        idx = text.find("{")
        if idx >= 0:
            try:
                return json.loads(text[idx:])
            except json.JSONDecodeError:
                return None
    return None


def token_counts(text: str) -> dict:
    if tiktoken is None:
        return {"cl100k_base": 0, "o200k_base": 0}
    out = {}
    for name in ("cl100k_base", "o200k_base"):
        out[name] = len(tiktoken.get_encoding(name).encode(text))
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--mode", choices=["reference", "candidates"], default="reference")
    ap.add_argument("--candidates", type=str, default="")
    ap.add_argument("--model", type=str, default="reference")
    ap.add_argument("--compiler", type=str, default="")
    ap.add_argument("--tasks", type=str, default="")
    ap.add_argument("--out-dir", type=str, default="")
    ap.add_argument("--limit", type=int, default=0)
    args = ap.parse_args()

    eval_root = Path(__file__).resolve().parent
    repo_root = eval_root.parent
    compiler = Path(args.compiler) if args.compiler else (
        repo_root / "fef9c" / "target" / "release" / ("fef9c.exe" if os.name == "nt" else "fef9c")
    )
    tasks_path = Path(args.tasks) if args.tasks else (eval_root / "tasks.json")
    out_dir = Path(args.out_dir) if args.out_dir else (eval_root / "results")
    out_dir.mkdir(parents=True, exist_ok=True)

    assert compiler.exists(), f"Missing compiler binary: {compiler}"
    tasks_doc = json.loads(tasks_path.read_text(encoding="utf-8"))
    tasks = tasks_doc["tasks"]
    if args.limit > 0:
        tasks = tasks[: args.limit]

    cand_dir = Path(args.candidates) if args.mode == "candidates" else (eval_root / "reference")

    results = []
    cat_totals = defaultdict(int)
    cat_passed = defaultdict(int)
    check_latencies = []
    fast_test_latencies = []
    repair_total = 0
    repair_passed = 0
    total_cl100k = 0
    total_o200k = 0

    with tempfile.TemporaryDirectory(prefix="fef9_eval_") as td:
        tmp = Path(td)
        env = os.environ.copy()
        env["TMP"] = str(tmp)
        env["TEMP"] = str(tmp)

        for task in tasks:
            tid = task["id"]
            cat = task["category"]
            kind = task["kind"]
            bare = bool(task.get("bare", False))
            strict_audit = bool(task.get("require_strict_audit", True))
            cat_totals[cat] += 1

            src_file = cand_dir / f"{tid}.fef9"
            if not src_file.exists():
                results.append({"id": tid, "category": cat, "kind": kind, "passed": False, "error": f"Missing {src_file.name}"})
                continue

            src_text = src_file.read_bytes().decode("utf-8")
            tok = token_counts(src_text)
            total_cl100k += tok["cl100k_base"]
            total_o200k += tok["o200k_base"]

            passed = True
            detail = "ok"
            chk_ms = 0.0
            test_ms = 0.0

            if kind == "single_turn_repair":
                repair_total += 1
                starter_file = eval_root / task["starter_file"]
                starter_src = starter_file.read_bytes().decode("utf-8")
                expected_code = task["expected_error_code"]
                cp1, chk_ms = run_cmd([str(compiler), "check", str(starter_file), "--format=json"], cwd=repo_root, env=env)
                check_latencies.append(chk_ms)
                d1 = parse_json_output(cp1.stdout)
                if cp1.returncode == 0 or not d1 or not d1.get("errors"):
                    passed = False
                    detail = f"Starter did not fail with {expected_code}"
                else:
                    matched = [e for e in d1["errors"] if e.get("code") == expected_code]
                    if not matched:
                        actual_codes = [e.get("code") for e in d1["errors"]]
                        passed = False
                        detail = f"Expected {expected_code}, got {actual_codes}"
                    else:
                        err0 = matched[0]
                        patched = apply_json_fix(starter_src, err0.get("fix"))
                        if patched is None:
                            passed = False
                            detail = f"Patch could not be mechanically applied for {expected_code}"
                        else:
                            pf = tmp / f"{tid}_patched.fef9"
                            pf.write_bytes(patched.encode("utf-8"))
                            cp2, _ = run_cmd([str(compiler), "check", str(pf), "--format=json"], cwd=repo_root, env=env)
                            if cp2.returncode != 0:
                                passed = False
                                detail = f"Patched file failed check: {cp2.stdout.strip()}"
                            else:
                                repair_passed += 1
                                detail = f"repaired {expected_code} in 1 turn"
            else:
                chk_cmd = [str(compiler), "check", str(src_file), "--with-lint", "--strict", "--format=json"]
                if bare:
                    chk_cmd.append("--mode=bare")
                cp_chk, chk_ms = run_cmd(chk_cmd, cwd=repo_root, env=env)
                check_latencies.append(chk_ms)
                chk_json = parse_json_output(cp_chk.stdout)
                if cp_chk.returncode != 0 or not chk_json or not chk_json.get("ok"):
                    passed = False
                    detail = f"check/lint failed: {(cp_chk.stdout + cp_chk.stderr).strip()[:240]}"

                if passed and strict_audit:
                    aud_cmd = [str(compiler), "audit", str(src_file), "--strict", "--format=json"]
                    if bare:
                        aud_cmd.append("--mode=bare")
                    cp_aud, _ = run_cmd(aud_cmd, cwd=repo_root, env=env)
                    aud_json = parse_json_output(cp_aud.stdout)
                    if cp_aud.returncode != 0 or not aud_json or not aud_json.get("ok"):
                        passed = False
                        detail = f"strict audit failed: {(cp_aud.stdout + cp_aud.stderr).strip()[:240]}"

                if passed and kind == "fast_test":
                    cp_t, test_ms = run_cmd([str(compiler), "test", str(src_file), "--fast", "--check-ub"], cwd=repo_root, env=env)
                    fast_test_latencies.append(test_ms)
                    tj = parse_json_output(cp_t.stdout)
                    if cp_t.returncode != 0 or not tj or not tj.get("ok") or tj.get("linker_invoked") is not False:
                        passed = False
                        detail = f"fast_test failed: {(cp_t.stdout + cp_t.stderr).strip()[:240]}"
                elif passed and kind == "native_run":
                    exe_path = tmp / (f"{tid}.exe" if os.name == "nt" else tid)
                    cp_b, _ = run_cmd([str(compiler), "build", str(src_file), "--check-ub", "-o", str(exe_path)], cwd=repo_root, env=env, timeout=60)
                    if cp_b.returncode != 0 or not exe_path.exists():
                        passed = False
                        detail = f"native build failed: {(cp_b.stdout + cp_b.stderr).strip()[:240]}"
                    else:
                        cp_r, test_ms = run_cmd([str(exe_path)], cwd=repo_root, env=env, timeout=30)
                        expected_out = task.get("expected_stdout")
                        expected_hash = task.get("expected_stdout_sha256")
                        actual_out = cp_r.stdout.replace("\r\n", "\n")
                        if cp_r.returncode != 0:
                            passed = False
                            detail = f"native run rc={cp_r.returncode}: {cp_r.stderr.strip()[:200]}"
                        elif expected_out is not None and actual_out != expected_out:
                            passed = False
                            detail = f"stdout mismatch: expected {expected_out!r}, got {actual_out!r}"
                        elif expected_hash and sha256_str(actual_out) != expected_hash:
                            passed = False
                            detail = f"stdout sha256 mismatch: expected {expected_hash[:12]}, got {sha256_str(actual_out)[:12]}"
                elif passed and kind == "bare_audit":
                    ll_path = tmp / f"{tid}.ll"
                    cp_ir, test_ms = run_cmd([str(compiler), "emit-ir", str(src_file), "--mode=bare", "-o", str(ll_path)], cwd=repo_root, env=env)
                    if cp_ir.returncode != 0 or not ll_path.exists():
                        passed = False
                        detail = f"bare emit-ir failed: {(cp_ir.stdout + cp_ir.stderr).strip()[:240]}"

            if passed:
                cat_passed[cat] += 1
            results.append({
                "id": tid,
                "category": cat,
                "kind": kind,
                "passed": passed,
                "detail": detail,
                "check_ms": round(chk_ms, 2),
                "exec_ms": round(test_ms, 2),
                "cl100k_tokens": tok["cl100k_base"],
                "o200k_tokens": tok["o200k_base"],
            })

    total = len(results)
    passed_total = sum(1 for r in results if r["passed"])
    scorecard = {
        "schema_version": "1.0",
        "model": args.model,
        "mode": args.mode,
        "total_tasks": total,
        "passed_tasks": passed_total,
        "pass_at_1": round(passed_total / total, 4) if total else 0.0,
        "single_turn_repair_total": repair_total,
        "single_turn_repair_passed": repair_passed,
        "single_turn_repair_rate": round(repair_passed / repair_total, 4) if repair_total else 0.0,
        "total_cl100k_tokens": total_cl100k,
        "total_o200k_tokens": total_o200k,
        "median_check_ms": round(statistics.median(check_latencies), 2) if check_latencies else 0.0,
        "median_fast_test_ms": round(statistics.median(fast_test_latencies), 2) if fast_test_latencies else 0.0,
        "categories": {
            c: {
                "passed": cat_passed[c],
                "total": cat_totals[c],
                "rate": round(cat_passed[c] / cat_totals[c], 4) if cat_totals[c] else 0.0,
            }
            for c in sorted(cat_totals.keys())
        },
        "tasks": results,
    }

    (out_dir / "latest_scorecard.json").write_text(json.dumps(scorecard, indent=2), encoding="utf-8")

    md_lines = [
        f"# FEF9 Eval Suite Scorecard ({args.model})",
        "",
        f"- **Tasks passed:** `{passed_total}/{total}` (`pass@1 = {scorecard['pass_at_1']*100:.1f}%`)",
        f"- **Single-turn repair rate:** `{repair_passed}/{repair_total}` (`{scorecard['single_turn_repair_rate']*100:.1f}%`)",
        f"- **Total solution tokens:** `{total_cl100k}` (`cl100k_base`) / `{total_o200k}` (`o200k_base`)",
        f"- **Median `check --with-lint --strict` latency:** `{scorecard['median_check_ms']} ms`",
        f"- **Median `test --fast --check-ub` latency (zero linker):** `{scorecard['median_fast_test_ms']} ms`",
        "",
        "| Category | Passed | Total | Rate |",
        "| --- | --- | --- | --- |",
    ]
    for c in sorted(cat_totals.keys()):
        st = scorecard["categories"][c]
        md_lines.append(f"| `{c}` | {st['passed']} | {st['total']} | {st['rate']*100:.1f}% |")
    fails = [r for r in results if not r["passed"]]
    if fails:
        md_lines.extend(["", "## Failures", ""])
        for f in fails:
            md_lines.append(f"- `{f['id']}` (`{f['category']}`): {f['detail']}")
    (out_dir / "SCORECARD.md").write_text("\n".join(md_lines) + "\n", encoding="utf-8")

    print(f"[eval] {passed_total}/{total} passed (repair {repair_passed}/{repair_total}), "
          f"cl100k={total_cl100k}, o200k={total_o200k}, "
          f"median_check={scorecard['median_check_ms']}ms, median_fast_test={scorecard['median_fast_test_ms']}ms")
    for f in fails:
        print(f"  [FAIL] {f['id']} ({f['category']}): {f['detail']}")
    return 0 if passed_total == total else 1


if __name__ == "__main__":
    raise SystemExit(main())
