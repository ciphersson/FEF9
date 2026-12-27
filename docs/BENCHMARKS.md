# FEF9 Benchmarks & Methodology

FEF9 reports honest, reproducible benchmarks across **two independent suites**, separating equal-algorithm comparisons from built-in intrinsics and FFI-assisted tasks.

---

## 1. Test Hardware & Toolchains
- **CPU:** Intel(R) Core(TM) i5-9400F @ 2.90 GHz (6 cores)
- **RAM:** 31.89 GB
- **OS:** Windows 10 Home 10.0.19045 (64-bit)
- **Compilers:**
  - `fef9c` (`--release`, LLVM `20.1.8`, `-O3 -march=native -ffp-contract=fast -fno-math-errno`)
  - `clang++ 20.1.8` (`-std=c++20 -O3 -march=native -Wall -Wextra`)
  - `rustc 1.89.0` (`-C opt-level=3 -C target-cpu=native`)
  - `gfortran 14.1.0` (`-O3 -march=native -Wall -Wextra`)
  - `node v24.19.0`, `python 3.12.4`
- **Methodology (`benchmark_unbiased/run_all.py`):** 3 interleaved warmup rounds (discarded), 15 interleaved timed rounds, 60s timeout, SHA-256 output verification before timing, no outliers excluded.

---

## 2. Tier A Results (Equal-Algorithm Core Language)

*(Exact measurements from `benchmark_unbiased/RESULTS.md`.)*

| Task | FEF9 (ms) | C++ (ms) | Rust (ms) | Fortran (ms) | Node.js (ms) | Python (ms) | FEF9 Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **`nbody`** (5M steps) | 177.186 | **166.008** | 183.002 | 324.260 | 610.447 | 32,635.018 | 2nd |
| **`mandelbrot`** (2000x2000) | **153.014** | 311.149 | 325.126 | 314.464 | 408.877 | 12,065.501 | **1st** |
| **`binary_trees`** (depth 18) | **309.846** | 3,805.838 | 4,142.669 | 3,760.716 | 961.103 | 9,829.045 | **1st** |
| **`matrix_multiply`** (1024x1024) | **226.275** | 310.176 | 293.487 | 251.044 | 2,074.611 | TIMEOUT (>60s) | **1st** |
| **`file_word_count`** (100 MB) | **391.866** | 493.849 | 812.987 | 558.461 | 4,693.006 | 4,386.673 | **1st** |

### Separate Appendix: Built-in `matmul_f64` Intrinsic (Not Equal-Algorithm)
FEF9's built-in 64x64x64 tiled 4x4 AVX2/FMA micro-kernel runs 1024x1024 matrix multiply in **143.124 ms** median (vs 226.275 ms for the explicit `i-k-j` loop).

---

## 3. Tier B Results (Stdlib Reality Check)

| Task | FEF9 (ms) | C++ (ms) | Rust (ms) | Fortran (ms) | Node.js (ms) | Python (ms) | FEF9 Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **`json_parse`** (50 MB) | **97.164** | 133.937 | 102.615 | 118.399 | 691.798 | 1,364.025 | **1st** |
| **`regex_dna`** (1M bases) | **109.656** | 3,979.138 | DNF* | DNF* | 135.100 | 676.663 | **1st** |

*\*Rust and Fortran have no regex engine in their standard libraries; FEF9 uses pure-FEF9 `std::regex`.*

### `correctness_traps` Summary
FEF9 passed with exit code `0`, `0` warnings, `check:exit=0`, `lint:exit=0`, `test --check-ub:exit=0`:
- `i64` overflow: wraps in release, traps `E0706` under `--check-ub`, and supports `checked_add_i64`.
- UTF-8 (`"caf\u00e9\U0001f680"`): `std::utf8` accurately reports `9` bytes, `5` codepoints, index 3 = `0xE9`.
- Mixed-case string sorting: pure-FEF9 `std::sort` yields `APPLE,Banana,Cherry,apple,apricot`.

---

## 4. Borrow Checker Adversarial Suite (`v1.2.1`)

See [`benchmarks/BORROW_ADVERSARIAL_RESULTS.md`](../benchmarks/BORROW_ADVERSARIAL_RESULTS.md) and [`benchmarks/README.md`](../benchmarks/README.md) for the complete 42-file borrow-checker adversarial suite (`0` `COMPILES-UNSOUND` in safe code).

---

## 5. Reproducing Benchmarks

```bash
# Suite 1 (FEF9 vs C++ vs Rust)
python benchmarks/run_bench.py

# Suite 2 (unbiased 6-language suite; generates 100 MB & 50 MB deterministic inputs)
python benchmark_unbiased/run_all.py
```

Raw results and full notes live in [`benchmark_unbiased/RESULTS.md`](../benchmark_unbiased/RESULTS.md) and [`benchmarks/results/latest.json`](../benchmarks/results/latest.json).
