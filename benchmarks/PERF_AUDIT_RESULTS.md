# FEF9 Performance Audit, AI-Native Toolchain (`3.23`-`3.25`), and Benchmark Results

Host: Intel Core i5-9400F CPU @ 2.90 GHz (6 cores), 31.89 GB RAM, Windows 10 (64-bit).
Toolchains: `fef9c 1.2.1` (release build), `clang++ 20.1.8` (`-std=c++20 -O3 -march=native`), `rustc 1.89.0` (`-C opt-level=3 -C target-cpu=native`), `gfortran 14.1.0` (`-O3 -march=native`), `node v24.19.0`, `python 3.12.4`.

## 1. Performance Fixes Applied (13 Items)

### Tier 1: Codegen & LLVM Driver
1. **Opt-in `--target-cpu=native` benchmark parity:** Kept portable `-march=x86-64` as the safe default for `--release` while benchmarking with `--target-cpu=native` for apples-to-apples comparison against C++/Rust/Fortran `-march=native`.
2. **Strict IEEE-754 default + opt-in `--fp-contract=fast`:** Made LLVM IR `fadd`/`fsub`/`fmul contract` opt-in behind `--fp-contract=fast` (`fef9c/src/codegen.rs`, `fef9c/src/main.rs`) because unconditional FMA contraction alters escape-boundary rounding on `mandelbrot` (`-ffp-contract=fast` on Clang has no effect on `.ll` inputs).
3. **Whole-program `define internal` + `inlinehint`:** In whole-program `--release` executable builds (`program_has_main && only_module.is_none()`), non-entry `pub fn`s are emitted with `define internal` linkage and small managed functions (`<= 16` stmts) receive `inlinehint`.
4. **In-place `realloc_bytes` growth:** Updated `Vec<T>::reserve` (`std/collections.fef9`) and `String::reserve` (`std/string.fef9`) to use `realloc_bytes` inside `unsafe { ... }` when `self.cap > 0` instead of `alloc_bytes + memcpy_bytes + free_bytes`.
5. **Single-pointer `self` `noalias` + `binary_trees` `ptr` migration:** Emitted `noalias` on single-pointer `self` method parameters in `codegen.rs` and migrated legacy `binary_trees.fef9` from `*mut Node` (shared AST `TypeExpr::Ptr` with `&mut Node`) to `ptr` to pass `v1.2.1` `E0409` cleanly without weakening borrow checking.

### Tier 2: Standard Library (`std/`)
6. **`O(1)` POD `clear()` / `drop()`:** Guarded drop loops with `needs_drop::<T>()` in `Vec<T>::clear` and `needs_drop::<K>() || needs_drop::<V>()` in `HashMap<K, V>::clear` and `HashMap<K, V>::drop`.
7. **Bulk ASCII run copy & single-reserve `push_i64`:** Updated `__fef9_json_push_escaped` and `__fef9_json_read_string` (`std/json_derive.fef9`) to bulk-copy safe contiguous runs via `memcpy_bytes`, and updated `String::push_i64` (`std/string.fef9`) to reserve once and write digits directly.
8. **Zero-copy `HashMap<K, V>::contains_key`:** Probes `states` and `keys` directly without copying the value `V`.
9. **`O(N log N)` `std::sort::sort_cstrs`:** Replaced insertion sort with `quicksort_cstrs` (`std/sort.fef9`).
10. **Lazy `Arena<T>::new()` ID allocation:** Avoids atomic `lock xadd` (`atomic_add_i64`) on empty unallocated arenas until the first `reserve()` (`std/arena.fef9`).

### Tier 3: Compiler & Tooling Latency
11. **Cached `std/*.fef9` & `json_derive` ASTs + `HashSet` dedup:** Added `OnceLock` caches and `HashSet<String>` deduplication in `fef9c/src/monomorph.rs`, eliminating repeated disk reads and `O(N^2)` scans.
12. **Fast string-pool collision reject:** Added first-byte check before `cstr_len` in `compiler/ast.fef9` `pool_add_slice`.
13. **Single-pass `audit_boundaries` & single-read `check --with-lint`:** Eliminated duplicate function-body scan in `fef9c/src/ffi_audit.rs` and duplicate source file read on error in `fef9c/src/main.rs`.

## 2. Suite 1: Core Microbenchmarks (`benchmarks/results/latest.json`)

Rebuilt with `fef9c --release --target-cpu=native` (median ms, 2 warmups + 10 timed runs):

| Benchmark | FEF9 (ms) | C++ (ms) | Rust (ms) | Notes |
| --- | ---: | ---: | ---: | --- |
| `01_matmul` | **140.567** | 313.235 | 299.007 | **2.23x vs C++**, **2.13x vs Rust** |
| `02_lu_solve` | **15.435** | 15.384 | 15.610 | Down from `18.809 ms` (`-18.0%`) |
| `03_bump_alloc` | **5.221** | 26.833 | 7.052 | **5.14x vs C++**, **1.35x vs Rust** (`-18.1%`) |

## 3. Suite 2: FEF9 15-Run Post-Fix Verification (Exact SHA-256 Match)

All 8 FEF9 benchmarks built with `fef9c --release --target-cpu=native` (3 warmups + 15 timed runs, strict IEEE-754 default; competitor baselines from full 15-round interleaved run):

| Task | SHA-256 Prefix | Pre-Fix FEF9 (ms) | Post-Fix FEF9 (ms) | Min (ms) | Stdev (ms) | Exe Size (B) | Notes |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| `nbody` (strict IEEE-754) | `55456af5840c8192` | 187.757 | **169.340** | 168.793 | 0.379 | 143,872 | **`-9.8%`** vs pre-fix; beats Rust (`177.5`), Fortran (`317.5`) |
| `nbody` (`--fp-contract=fast`, opt-in) | `55456af5840c8192` | N/A | **152.979** | 152.555 | 0.339 | 143,872 | **`-18.5%`**; beats C++ (`160.0`) & Rust (`177.5`) |
| `mandelbrot` (strict IEEE-754) | `3d9e74e8810c0972` | 159.421 | **145.284** | 144.255 | 0.449 | 154,112 | **`-8.9%`**; **2.11x vs C++** (`306.2`), **2.19x vs Rust** (`318.9`) |
| `binary_trees` (`ptr`) | `9f316ed1c81cb3ce` | `E0409` | **287.885** | 284.950 | 3.907 | 144,384 | Unblocked; **13.1x vs C++** (`3,784.9`), **3.30x vs JS** (`948.9`) |
| `matrix_multiply` (`i-k-j`) | `66acd19c7bb71ebc` | 273.905 | **238.473** | 226.080 | 6.594 | 141,824 | **`-12.9%`**; **1st** ahead of Fortran (`267.5`), Rust (`296.2`), C++ (`302.4`) |
| `file_word_count` | `3ffa4b3d7fee42e2` | 385.208 | **399.016** | 387.792 | 7.734 | 126,976 | **1st** (C++ `489.4`, Fortran `572.6`, Rust `809.9`) |
| `json_parse` | `3e9b7974e41ad514` | 95.129 | **94.495** | 91.088 | 2.469 | 158,208 | **1st** (Rust `101.3`, Fortran `120.0`, C++ `129.4`) |
| `regex_dna` | `285a9e37454a1258` | 102.717 | **109.417** | 107.277 | 2.557 | 152,064 | **1st** (JS `135.1`, Python `676.5`, C++ `3,950.0`) |

## 4. AI-Native 60-Task Eval Suite (`evals/results/SCORECARD.md`)

- **Tasks passed:** `60/60` (`pass@1 = 100.0%`)
- **Single-turn repair rate:** `6/6` (`100.0%`)
- **Total solution tokens:** `6,102` (`cl100k_base`) / `6,113` (`o200k_base`)
- **Release `median_check` (`check --with-lint --strict`):** `11.65 ms -> 9.46 ms` (**`-18.8%`**)
- **Release `median_fast_test` (`test --fast --check-ub`, zero linker):** `11.62 ms -> 9.20 ms` (**`-20.8%`**)
- **`FEF9_LLM_SPEC.md` budget:** `3,901` (`cl100k_base`) / `3,943` (`o200k_base`), `13/13` snippets, `30` verified links in `llms.txt`.
