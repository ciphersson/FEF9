# FEF9 Benchmarks & Verification Reports

This directory holds Suite 1 (FEF9 vs C++ vs Rust) alongside the adversarial safety report and index to all published benchmark results in this repository.

## Reports Index

| Report | Scope | Location |
| --- | --- | --- |
| **Performance Audit & AI-Native Toolchain (`3.23`-`3.25`)** | 13 performance fixes, post-fix Suite 1 & Suite 2 SHA-256 verified results, and 60-task eval scorecard | [`PERF_AUDIT_RESULTS.md`](PERF_AUDIT_RESULTS.md) |
| **Borrow Checker Adversarial Test Suite (`v1.2.1`)** | 42 `.fef9` tests across all 20 PDF adversarial categories (`0` `COMPILES-UNSOUND` in safe code) | [`BORROW_ADVERSARIAL_RESULTS.md`](BORROW_ADVERSARIAL_RESULTS.md) |
| **60-Task AI Eval Suite (`3.25`)** | Offline reproducible LLM benchmark (`pass@1`, 1-turn repair rate, BPE token counts, fast-test latency) | [`../evals/results/SCORECARD.md`](../evals/results/SCORECARD.md) |
| **Suite 1: Core Microbenchmarks** | FEF9 vs C++ vs Rust (`01_matmul`, `02_lu_solve`, `03_bump_alloc`, `04_async_http_json`) | [`results/latest.json`](results/latest.json) |
| **Suite 2: Unbiased 6-Language Benchmark** | FEF9 vs C++, Rust, Fortran, Node.js, Python (Tier A & Tier B, SHA-256 verified) | [`../benchmark_unbiased/RESULTS.md`](../benchmark_unbiased/RESULTS.md) |
| **Methodology & Hardware Notes** | Full compiler flags, CPU/RAM specs, and reproduction commands | [`../docs/BENCHMARKS.md`](../docs/BENCHMARKS.md) |

## Reproducing

```bash
# Suite 1 (FEF9 vs C++ vs Rust)
python benchmarks/run_bench.py

# Borrow Checker Adversarial Test Suite
python tests/borrow_adversarial/run_adversarial.py
```
