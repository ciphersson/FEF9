#!/usr/bin/env python3
import json, platform, statistics, subprocess, time
from pathlib import Path

WARMUP_RUNS, TIMED_RUNS = 2, 10
TARGETS = {
    "01_matmul": {"fef9": "./01_matmul/bench_fef9", "cpp": "./01_matmul/bench_cpp", "rust": "./01_matmul/bench_rust"},
    "02_lu_solve": {"fef9": "./02_lu_solve/bench_fef9", "cpp": "./02_lu_solve/bench_cpp", "rust": "./02_lu_solve/bench_rust"},
    "03_bump_alloc": {"fef9": "./03_bump_alloc/bench_fef9", "cpp": "./03_bump_alloc/bench_cpp", "rust": "./03_bump_alloc/bench_rust"},
}

def resolve_bin(path_str: str):
    p = Path(path_str)
    if p.exists():
        return p
    if platform.system() == "Windows":
        p_exe = p.with_suffix(".exe")
        if p_exe.exists():
            return p_exe
    return None

def run_binary(cmd: Path) -> dict:
    for _ in range(WARMUP_RUNS):
        subprocess.run([str(cmd)], check=True, stdout=subprocess.DEVNULL)
    samples = []
    for _ in range(TIMED_RUNS):
        t0 = time.perf_counter()
        subprocess.run([str(cmd)], check=True, stdout=subprocess.DEVNULL)
        samples.append((time.perf_counter() - t0) * 1000.0)
    samples.sort()
    return {
        "median_ms": round(statistics.median(samples), 3),
        "p95_ms": round(samples[min(len(samples) - 1, int(len(samples) * 0.95))], 3),
        "min_ms": round(samples[0], 3),
    }

def main():
    results = {}
    for suite, langs in TARGETS.items():
        results[suite] = {}
        for lang, b in langs.items():
            resolved = resolve_bin(b)
            results[suite][lang] = run_binary(resolved) if resolved else {"status": "missing_binary"}
    Path("results").mkdir(exist_ok=True)
    Path("results/latest.json").write_text(json.dumps(results, indent=2))
    print(json.dumps(results, indent=2))

if __name__ == "__main__":
    main()
