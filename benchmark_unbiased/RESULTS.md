# Unbiased Benchmark Results: FEF9 v0.6.0 vs C++, JavaScript (Node.js), Fortran, Rust, and Python

Run date: 2026-12-21 05:29:56
Host: Intel(R) Core(TM) i5-9400F CPU @ 2.90GHz (6 cores, 6 logical), 31.89 GB RAM, Windows 10 Home 10.0.19045 (64-bit)
Methodology: 3 interleaved warmup rounds (discarded), 15 interleaved timed rounds, 60s timeout per run. No outliers excluded.
FEF9 compiler used: `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\release\fef9c.exe` (fef9c v0.6.0 release build, 3,246,592 bytes, invoked directly, never `cargo run`).
C++ compiler used: `clang++ 20.1.8` (`C:\Program Files\LLVM\bin\clang++.exe`, `-std=c++20 -O3 -march=native -Wall -Wextra`).
Other toolchains: `rustc 1.89.0` (`-C opt-level=3 -C target-cpu=native`), `gfortran 14.1.0` (`-O3 -march=native -Wall -Wextra`), `node v24.19.0`, `python 3.12.4`.

---

## 1. Tier A Results (Core Language, Pure / Disclosed File IO Only)

### nbody (Tier A)
Reference stdout SHA-256 prefix: `55456af5840c8192`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 166.008 | 163.970 | 77.541 | 1273.987 | 144,896 | 103 | warn=0 |
| `rust` | PASS | 183.002 | 181.592 | 41.485 | 324.674 | 157,184 | 106 | warn=0 |
| `fortran` | PASS | 324.260 | 321.628 | 40.860 | 480.716 | 49,703 | 106 | warn=0 |
| `js` | PASS | 610.447 | 605.173 | 42.711 | 94.344 | N/A | 97 | warn=0 |
| `python` | PASS | 32635.018 | 31555.689 | 1030.973 | 35.149 | N/A | 86 | warn=0 |
| `fef9` | PASS | 177.186 | 174.577 | 57.488 | 173.614 | 143,872 | 170 | check:exit=0, lint:exit=0, findings=0, warn=0 |

### mandelbrot (Tier A)
Reference stdout SHA-256 prefix: `3d9e74e8810c0972` | Reference PBM SHA-256 prefix: `42444f9a249913b9`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 311.149 | 307.745 | 3.088 | 763.396 | 154,624 | 67 | warn=1 |
| `rust` | PASS | 325.126 | 319.017 | 3.641 | 408.062 | 153,600 | 52 | warn=0 |
| `fortran` | PASS | 314.464 | 310.055 | 2.256 | 370.713 | 50,487 | 122 | warn=0 |
| `js` | PASS | 408.877 | 401.705 | 3.471 | 103.253 | N/A | 44 | warn=0 |
| `python` | PASS | 12065.501 | 11980.454 | 71.778 | 35.840 | N/A | 49 | warn=0 |
| `fef9` | PASS | 153.014 | 150.274 | 9.865 | 171.909 | 154,624 | 160 | check:exit=0, lint:exit=0, findings=0, warn=0 |

### binary_trees (Tier A)
Reference stdout SHA-256 prefix: `9f316ed1c81cb3ce`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 3805.838 | 3783.422 | 69.230 | 202.731 | 142,336 | 60 | warn=0 |
| `rust` | PASS | 4142.669 | 4096.969 | 40.953 | 276.069 | 135,680 | 52 | warn=0 |
| `fortran` | PASS | 3760.716 | 3738.046 | 44.029 | 503.125 | 57,980 | 65 | warn=0 |
| `js` | PASS | 961.103 | 940.643 | 8.897 | 101.963 | N/A | 35 | warn=0 |
| `python` | PASS | 9829.045 | 9779.717 | 46.104 | 38.367 | N/A | 34 | warn=0 |
| `fef9` | PASS | 309.846 | 308.013 | 40.511 | 190.380 | 145,408 | 146 | check:exit=0, lint:exit=0, findings=0, warn=0 |

### matrix_multiply (Tier A)
Reference stdout SHA-256 prefix: `66acd19c7bb71ebc`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 310.176 | 274.584 | 24.137 | 733.246 | 145,408 | 33 | warn=0 |
| `rust` | PASS | 293.487 | 277.553 | 32.760 | 306.204 | 136,192 | 30 | warn=0 |
| `fortran` | PASS | 251.044 | 234.805 | 22.268 | 271.869 | 48,939 | 32 | warn=0 |
| `js` | PASS | 2074.611 | 2062.707 | 14.425 | 101.077 | N/A | 29 | warn=0 |
| `python` | TIMEOUT (>60s) | N/A | N/A | N/A | 35.342 | N/A | 18 | warn=0 |
| `fef9` | PASS | 226.275 | 209.573 | 19.146 | 182.666 | 143,872 | 81 | check:exit=0, lint:exit=0, findings=0, warn=0 |

### file_word_count (Tier A)
Reference stdout SHA-256 prefix: `3ffa4b3d7fee42e2`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 493.849 | 488.788 | 4.106 | 1171.438 | 172,032 | 62 | warn=1 |
| `rust` | PASS | 812.987 | 790.047 | 12.175 | 629.305 | 172,032 | 35 | warn=0 |
| `fortran` | PASS | 558.461 | 543.679 | 10.134 | 370.668 | 57,296 | 180 | warn=0 |
| `js` | PASS | 4693.006 | 4568.576 | 105.638 | 98.989 | N/A | 38 | warn=0 |
| `python` | PASS | 4386.673 | 4303.305 | 39.514 | 36.318 | N/A | 13 | warn=0 |
| `fef9` | PASS | 391.866 | 382.719 | 7.588 | 217.457 | 127,488 | 240 | check:exit=0, lint:exit=0, findings=0, warn=0 |

---

## 2. Separate Appendix: FEF9 Built-in `matmul_f64` Intrinsic (NOT Equal-Algorithm)

This row is separated from Tier A because it calls FEF9's built-in 64x64x64 tiled 4x4 AVX2/FMA micro-kernel (`matmul_f64`, fixed to default row-major in fef9c v0.5.0), whereas Tier A competitors execute an explicit `i-k-j` triple loop in user code.

### matrix_multiply_intrinsic (Appendix)
Reference stdout SHA-256 prefix: `66acd19c7bb71ebc`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `fef9_intrinsic` | PASS | 143.124 | 138.633 | 2.629 | 186.385 | 143,360 | 48 | check:exit=0, lint:exit=0, findings=0, warn=0 |

---

## 3. Tier B Results (Stdlib Reality Check and FFI-Assisted, Separate from Tier A)

Notes: In `json_parse`, Python (`json.load`) and Node.js (`JSON.parse`) use standard-library JSON parsers, while C++, Rust, Fortran, and FEF9 use handwritten recursive-descent JSON parsers (no full DOM JSON parser exists in their standard libraries; FEF9 uses `file_read_all()`). In `nbody_ffi`, FEF9 uses `extern "C" sqrt` and `extern "C" printf` to verify the v0.5.0 variadic ABI fix. In `regex_dna`, FEF9 uses its pure-FEF9 `std::regex` module.

### nbody_ffi (Tier B)
Reference stdout SHA-256 prefix: `55456af5840c8192`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `fef9_ffi` | PASS | 397.896 | 391.359 | 13.273 | 160.568 | 142,848 | 138 | check:exit=0, lint:exit=0, findings=0, warn=0 |

### json_parse (Tier B)
Reference stdout SHA-256 prefix: `3e9b7974e41ad514`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 133.937 | 126.285 | 5.613 | 804.612 | 165,376 | 174 | warn=1 |
| `rust` | PASS | 102.615 | 100.312 | 2.629 | 401.276 | 159,232 | 187 | warn=0 |
| `fortran` | PASS | 118.399 | 115.109 | 1.726 | 353.951 | 54,702 | 232 | warn=0 |
| `js` | PASS | 691.798 | 676.929 | 10.306 | 99.242 | N/A | 11 | warn=0 |
| `python` | PASS | 1364.025 | 1341.169 | 9.429 | 35.889 | N/A | 13 | warn=0 |
| `fef9` | PASS | 97.164 | 95.196 | 1.848 | 197.641 | 158,720 | 248 | check:exit=0, lint:exit=0, findings=0, warn=0 |

### regex_dna (Tier B)
Reference stdout SHA-256 prefix: `285a9e37454a1258`

| Language | Status | Median (ms) | Min (ms) | Stdev (ms) | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings / FEF9 Check+Lint |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | PASS | 3979.138 | 3959.203 | 10.819 | 2177.409 | 288,768 | 99 | warn=0 |
| `rust` | DNF-NO-STDLIB-REGEX | N/A | N/A | N/A | N/A | N/A | 0 | warn=0 |
| `fortran` | DNF-NO-STDLIB-REGEX | N/A | N/A | N/A | N/A | N/A | 0 | warn=0 |
| `js` | PASS | 135.100 | 131.116 | 2.555 | 97.177 | N/A | 84 | warn=0 |
| `python` | PASS | 676.663 | 662.851 | 13.745 | 35.018 | N/A | 91 | warn=0 |
| `fef9` | PASS | 109.656 | 107.250 | 2.305 | 273.776 | 152,064 | 143 | check:exit=0, lint:exit=0, findings=0, warn=0 |

---

## 4. Task 8: `correctness_traps` Matrix

| Language | Exit | Compile/Startup (ms) | Exe Size (bytes) | LOC | Warnings | Output Summary |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| `cpp` | 0 | 975.992 | 170,496 | 45 | 2 | overflow=-9223372036854775808 ; empty_bytes=0 ; utf8_len=9 utf8_idx3_byte=0xc3 (std::string is byte-indexed) ; sorted=APPLE,Banana,Cherry,apple,apricot |
| `rust` | 0 | 421.702 | 163,328 | 27 | 0 | overflow_release=-9223372036854775808 ; empty_bytes=0 ; utf8_bytes=9 str_len_bytes=9 chars_count=5 idx3_char='é' idx3_byte=0xc3 ; sorted=APPLE,Banana,Cherry,apple,apricot |
| `fortran` | 0 | 271.370 | 54,482 | 58 | 0 | overflow=-9223372036854775808 ; empty_bytes=0 ; utf8_len=9 utf8_idx3_byte=0xC3 (default character is byte-indexed) ; sorted_manual=APPLE,Banana,Cherry,apple,apricot |
| `js` | 0 | 93.242 | N/A | 19 | 0 | overflow_number=9223372036854776000 overflow_bigint=9223372036854775808 ; empty_bytes=0 ; utf8_bytes=9 str_len_utf16=6 idx3_utf16="é" codepoints=5 idx3_cp="é" ; sorted=APPLE,Banana,Cherry,apple,apricot |
| `python` | 0 | 34.751 | N/A | 18 | 0 | overflow=9223372036854775808 (arbitrary_precision_int) ; empty_bytes=0 ; utf8_bytes=9 str_len_codepoints=5 idx3_char='é' ; sorted=APPLE,Banana,Cherry,apple,apricot |
| `fef9` | 0 | 189.657 | 159,744 | 110 | 0 | overflow=-9223372036854775808 ; overflow_detected=1 ; empty_bytes=0 ; utf8_bytes=9 ; utf8_codepoints=5 ; utf8_idx3_codepoint=0xe9 ; utf8_idx3_byte=0xc3 ; utf8_valid=1 ; sorted=APPLE,Banana,Cherry,apple,apricot |

- **Rust debug-mode `i64` overflow check:** `exit=101, stderr=thread 'main' panicked at C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\benchmark_unbiased\correctness_traps\rust\correctness_traps.rs:12:15:` (contrasted with release wraparound `-9223372036854775808`).
- **C++ `i64` overflow:** signed overflow is undefined behavior in C++; compiled binary printed `-9223372036854775808` (wrapped silently).
- **JavaScript `Number` vs `BigInt`:** `Number` silently rounded `9223372036854775807 + 1` to `9223372036854776000` (IEEE-754 precision loss); `BigInt` gave exact `9223372036854775808`.
- **Python `int`:** promoted cleanly to arbitrary precision `9223372036854775808`.
- **FEF9 `i64` overflow:** wraps silently to `-9223372036854775808` in release mode, traps with `E0706` under `--check-ub`, and provides `checked_add_i64` for explicit runtime overflow detection.
- **UTF-8 handling (`"caf\u00e9\U0001f680"`, 9 UTF-8 bytes, 5 codepoints):** Rust, Python, and FEF9 (`std::utf8`) distinguish Unicode scalar values (`5`, index 3 = `é`); JS reports UTF-16 length `6` (surrogate pair for emoji); C++ and Fortran operate on raw bytes (`9`, byte index 3 = `0xc3`).
- **Sorting mixed-case strings:** C++, Rust, JS, Python, and FEF9 (`std::sort`) use stdlib sorts yielding ASCII/codepoint order `APPLE,Banana,Cherry,apple,apricot`; Fortran has no stdlib string sort and used a manual loop.

### Verbatim FEF9 `check`, `lint`, and `test --check-ub` Output (`correctness_traps.fef9`)
- `fef9c.exe check` (exit `0`):
```text
[check] OK: C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\benchmark_unbiased\correctness_traps\fef9\correctness_traps.fef9 (0 structs, 0 enums, 0 statics, 0 impls, 12 fns)
```
- `fef9c.exe lint` (exit `0`):
```json
[lint]
{
  "schema_version": "0.3",
  "tool": "fef9-lint 0.3.0",
  "ok": true,
  "findings": []
}
```
- `fef9c.exe test --check-ub` (exit `0`):
```json
{
  "schema_version": "0.3",
  "tool": "fef9c-test 0.7.0",
  "check_ub": true,
  "ok": true,
  "passed_count": 2,
  "failed_count": 0,
  "results": [
    {
      "name": "test_checked_overflow_flag",
      "passed": true,
      "duration_us": 11205617,
      "ub_diagnostics": [],
      "message": null
    },
    {
      "name": "test_utf8_count",
      "passed": true,
      "duration_us": 21962,
      "ub_diagnostics": [],
      "message": null
    }
  ]
}
```

---

## 5. Plain Summary: Where FEF9 Won, Lost, DNF'd, and Why

- **nbody (Tier A):** FEF9 `fef9` median **177.186 ms**. Faster than: rust (183.0 ms), fortran (324.3 ms), js (610.4 ms), python (32635.0 ms). Slower than: cpp (166.0 ms).
- **mandelbrot (Tier A):** FEF9 `fef9` median **153.014 ms**. Faster than: cpp (311.1 ms), rust (325.1 ms), fortran (314.5 ms), js (408.9 ms), python (12065.5 ms). Slower than: none.
- **binary_trees (Tier A):** FEF9 `fef9` median **309.846 ms**. Faster than: cpp (3805.8 ms), rust (4142.7 ms), fortran (3760.7 ms), js (961.1 ms), python (9829.0 ms). Slower than: none.
- **matrix_multiply (Tier A):** FEF9 `fef9` median **226.275 ms**. Faster than: cpp (310.2 ms), rust (293.5 ms), fortran (251.0 ms), js (2074.6 ms). Slower than: none.
- **file_word_count (Tier A):** FEF9 `fef9` median **391.866 ms**. Faster than: cpp (493.8 ms), rust (813.0 ms), fortran (558.5 ms), js (4693.0 ms), python (4386.7 ms). Slower than: none.
- **nbody_ffi (Tier B):** FEF9 `fef9_ffi` median **397.896 ms**. Faster than: none. Slower than: none.
- **json_parse (Tier B):** FEF9 `fef9` median **97.164 ms**. Faster than: cpp (133.9 ms), rust (102.6 ms), fortran (118.4 ms), js (691.8 ms), python (1364.0 ms). Slower than: none.
- **regex_dna (Tier B):** FEF9 `fef9` median **109.656 ms**. Faster than: cpp (3979.1 ms), js (135.1 ms), python (676.7 ms). Slower than: none.
- **v0.4.0 findings resolved in v0.5.0:** (1) Variadic `extern "C"` call bug in `codegen.rs` fixed (`nbody_ffi` now uses `extern "C" printf("%.9f\n", e)` directly and matches `55456af5840c8192`). (2) `matmul_f64` now defaults to row-major (`matmul_f64_colmajor` also exposed). (3) UTF-8 string literal double-encoding bug in `frontend.rs` fixed. (4) Entry-block `alloca` hoisting, native LLVM math (`sqrt`, `rsqrt`, `fabs`, `fma`, etc.), managed file I/O (`file_read_all`, `file_write_all`), `sizeof(T)`, `arena.reset()`, `alloc_uninit()`, `checked_add_i64()`, `--check-ub` `E0706`, and pure-FEF9 `std::utf8`, `std::sort`, `std::regex`, `std::json` added.

---

## 6. Complete FFI Disclosure (Every `extern "C"` Function Used by FEF9)

| Task | Language Variant | `extern "C"` Functions / Disclosure |
| :--- | :--- | :--- |
| `nbody` | `fef9` | None (zero extern "C"; uses native LLVM sqrt() hardware intrinsic and print_f64_fixed()) |
| `nbody_ffi` | `fef9_ffi` | extern "C" sqrt, printf (Tier B verification of fixed variadic extern "C" call ABI in fef9c v0.5.0) |
| `mandelbrot` | `fef9` | None (zero extern "C"; uses native managed file_write_all() builtin) |
| `binary_trees` | `fef9` | None (zero extern "C"; uses native built-in arena + arena.reset() + sizeof(Node), disclosed) |
| `matrix_multiply` | `fef9` | None (zero extern "C"; equal-algorithm explicit i-k-j loop with k-unroll-4) |
| `matrix_multiply_intrinsic` | `fef9_intrinsic` | None (zero extern "C"; calls built-in row-major matmul_f64 AVX2/FMA intrinsic, separate appendix only) |
| `file_word_count` | `fef9` | None (zero extern "C"; uses native managed file_read_all() builtin) |
| `json_parse` | `fef9` | None (zero extern "C"; uses native managed file_read_all() builtin and pure-FEF9 recursive-descent parser) |
| `regex_dna` | `fef9` | None (zero extern "C"; uses pure-FEF9 std::regex module) |
| `correctness_traps` | `fef9` | None (zero extern "C"; uses native file_read_all(), checked_add_i64(), std::utf8, and std::sort) |

---

## 7. Phase 4: Raspberry Pi 4 Bare-Metal Check (Separate from Runtime Tables)

This verifies bare-metal AArch64 artifact generation only. It is NOT a Linux ARM64 comparison and is NOT compared to Python or Node on Pi.

- **Command:** `fef9c.exe build ..\kernel\hello_rpi4.fef9 --mode=bare --release --linker-script=..\kernel\rpi4_linker.ld --raw-bin=..\kernel\kernel8.img -o ..\kernel\hello_rpi4.elf`
- **Exit code:** `0` (build time: `201.4 ms`)
- **`kernel\hello_rpi4.elf` size:** `67,448` bytes
- **`kernel\kernel8.img` size:** `836` bytes
- **ELF header:** valid=`True`, class=`ELF64`, endian=`little-endian`, type=`2 (ET_EXEC)`, machine=`0xb7 (EM_AARCH64)`, entry=`0x80000`
- **Build output:** `[build] OK: ..\kernel\hello_rpi4.elf | [build] RAW: ..\kernel\kernel8.img`
- **Same source built for Windows (without `--mode=bare`):** exit `1` (`[build] FAILED: `clang` exited with exit code: 1561 | LINK : fatal error LNK1561: entry point must be defined |  | clang: error: linker command failed with exit code 1561 (use -v to see invocation)`). The file is Pi-specific source (defines `kernel_main` without `main` and accesses BCM2711 MMIO `0xFE201000`).
- **Hardware boot status:** **NOT verified on physical Raspberry Pi 4 hardware.**

---

## 8. Threats to Validity

1. **Windows Defender real-time scanning:** Brand-new compiled `.exe` files incurred roughly 11 to 15 seconds on their very first execution in this environment. The verification pass plus 3 warmup rounds absorb that initial scan so timed runs reflect steady-state execution, not AV latency.
2. **C++ compiler backend:** `clang++ 20.1.8` (LLVM MSVC target) was selected over `g++ 10.3.0` (TDM-GCC) so C++ and FEF9 share the same LLVM 20.1.8 backend and Windows CRT. Different GCC/MSVC optimizations could shift C++ margins slightly.
3. **Built-in allocator and optimization disclosures:** FEF9 `binary_trees` uses FEF9's built-in scoped `arena` allocator with `arena.reset()` and `sizeof(Node)` (disclosed alongside malloc/free and GC competitors). FEF9 `nbody` uses exact IEEE-754 `0.01 / (ds * sqrt(ds))` via `@llvm.sqrt.f64` with all 10 body pairs parallelized in registers (scalar 3-step `vrsqrtss` was benchmarked and discarded as slower on Coffee Lake). FEF9 `matrix_multiply` (Tier A) uses an explicit `i-k-j` loop with `k`-unroll-by-4; `matmul_f64` remains isolated in the Appendix.
4. **Remaining language gaps:** FEF9 still lacks `f32`, native threads/atomics, Windows high-resolution timers, and native TCP/HTTP sockets (managed file I/O is now built in, and `std::utf8`/`std::sort`/`std::regex`/`std::json` are now pure-FEF9 stdlib modules).
5. **Single-threaded execution:** All tasks ran single-threaded. Multi-core scaling was not measured.
6. **Asymmetric code maturity and familiarity:** All implementations were authored by the same AI assistant in one session. C++, Rust, Fortran, JS, and Python use idiomatic standard libraries where available; Fortran and FEF9 used handwritten hash tables (`file_word_count`) and C++/Rust/Fortran/FEF9 used handwritten recursive-descent parsers (`json_parse`).
7. **Compiler flags:** `fef9c v0.5.0` passes `-O3 -march=native -ffp-contract=fast -fno-math-errno` to `clang`. C++ used `-O3 -march=native` without `-ffast-math`. Rust used `-C opt-level=3 -C target-cpu=native`. Fortran used `-O3 -march=native`.
8. **Timeouts:** Python timed out (>60s) on `matrix_multiply` during verification and was excluded from the 15 timed rounds for that task rather than stalling the harness.
9. **Release vs debug `fef9c`:** `fef9c` was built cleanly in release mode before running, so FEF9 compile times reflect release `fef9c.exe` driving LLVM 20.1.8 `clang.exe`.

---

## 9. Exact Reproduction Commands

From a clean checkout of `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\`:

```powershell
# 1. Build FEF9 compiler in release mode
cd fef9c
cargo build --release
cd ..

# 2. Generate deterministic benchmark inputs (100 MB text, 50 MB JSON, trap files)
C:\Python312\python.exe benchmark_unbiased\generate_inputs.py

# 3. Run full clean-build, verification, 3-warmup + 15-timed-round interleaved harness, and Pi 4 check
C:\Python312\python.exe benchmark_unbiased\run_all.py
```

Raw per-round samples are saved to `benchmark_unbiased\results_raw.csv`.
