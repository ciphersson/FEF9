# FEF9 Benchmarks & Verification Reports

This directory holds Suite 1 (FEF9 vs C++ vs Rust) alongside the adversarial safety report and index to all published benchmark results in this repository.

## Reports Index

| Report | Scope | Location |
| --- | --- | --- |
| **Borrow Checker Adversarial Test Suite (`v1.2.1`)** | 42 `.fef9` tests across all 20 PDF adversarial categories (`0` `COMPILES-UNSOUND` in safe code) | [`BORROW_ADVERSARIAL_RESULTS.md`](BORROW_ADVERSARIAL_RESULTS.md) |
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
