# Unbiased Benchmark Plan: FEF9 vs C++, JavaScript (Node.js), Fortran, Rust, and Python

Status: **APPROVED (Options 1 and 3 approved; HTTP server skipped)**
Date: 2026-12-19
Project Root: `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\`
Benchmark Root: `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\benchmark_unbiased\`

Note on modifications: Neither `fef9c\` nor `kernel\` source files were modified. No packages or compilers were installed. No benchmark code has been written yet.

---

## 1. System Hardware, OS, and Toolchain Versions (Verified)

### Hardware and OS
- **CPU:** Intel(R) Core(TM) i5-9400F CPU @ 2.90GHz (6 cores, 6 logical processors)
- **RAM:** 31.89 GB (34,237,444,096 bytes)
- **OS:** Microsoft Windows 10 Home 10.0.19045 (Build 19045, 64-bit)

### Toolchain Versions
| Tool | Status | Version / Details | Path |
| :--- | :--- | :--- | :--- |
| `g++` | Installed | `g++.exe (tdm64-1) 10.3.0` | `C:\TDM-GCC-64\bin\g++.exe` |
| `clang++` (on `PATH`) | MISSING | Not on default `PATH` | N/A |
| `clang++` (LLVM bin) | Installed | `clang version 20.1.8`, Target: `x86_64-pc-windows-msvc` | `C:\Program Files\LLVM\bin\clang++.exe` |
| `node` | Installed | `v24.19.0` | `C:\Program Files\nodejs\node.exe` |
| `gfortran` | Installed | `GNU Fortran (GCC for Simply Fortran) 14.1.0` | `C:\Program Files (x86)\Simply Fortran 3\mingw-w64\bin\gfortran.exe` |
| `rustc` | Installed | `rustc 1.89.0 (29483883e 2025-08-04)` | `C:\Users\forre\.cargo\bin\rustc.exe` |
| `cargo` | Installed | `cargo 1.89.0 (c24e10642 2025-06-23)` | `C:\Users\forre\.cargo\bin\cargo.exe` |
| `python` | Installed | `Python 3.12.4` | `C:\Python312\python.exe` |
| `python3` | MISSING | Windows Store app execution alias stub only | `C:\Users\forre\AppData\Local\Microsoft\WindowsApps\python3.exe` |
| `fef9c` (release) | Built (Exit 0) | Package `0.1.0` (`Cargo.toml`), CLI banner reports `fef9c 0.3.0`, 1,545,216 bytes | `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\release\fef9c.exe` |
| `fef9c` (debug) | Present | 2,399,744 bytes (not used for timing) | `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\debug\fef9c.exe` |

### `fef9c` Release Build Result
- Command run: `cargo build --release` inside `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c`
- Result: **SUCCESS** (`Finished release profile [optimized] target(s) in 1m 33s`, exit code `0`)
- Artifact: `target\release\fef9c.exe` (1,545,216 bytes)
- Policy: All FEF9 checks, lints, builds, and compile-time measurements will invoke `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\release\fef9c.exe` directly (never `cargo run`).

### C++ Compiler Selection Question (Requires Confirmation)
Both `g++ 10.3.0` (TDM-GCC MinGW) and `clang++ 20.1.8` (`C:\Program Files\LLVM\bin\clang++.exe`, targeting `x86_64-pc-windows-msvc`) are installed on this machine. Default recommendation for Phase 1 is **`clang++ 20.1.8`** because FEF9 itself uses LLVM 20.1.8 (`clang.exe`) and the MSVC CRT on Windows, giving an apples-to-apples backend comparison. Please confirm whether to use `clang++ 20.1.8` or `g++ 10.3.0`.

---

## 2. FEF9 Proven Feature and Intrinsic Inventory

Every entry below was verified directly in `fef9c\src\`, `examples\`, `benchmarks\`, `apps\`, or `kernel\`. Documentation claims not backed by working compiler code are excluded from the available list.

### A. Memory Allocation and Arenas
| Feature / Intrinsic | Signature / Behavior | Verified Source Citation |
| :--- | :--- | :--- |
| `alloc_bytes` | `alloc_bytes(size: i64) -> ptr`, lowers to C `calloc(1, size)` (zero-initialized) | `fef9c/src/typeck.rs:154`, `fef9c/src/codegen.rs:1484-1491` |
| `free_bytes` | `free_bytes(p: ptr)`, lowers to C `free(p)` | `fef9c/src/typeck.rs:155`, `fef9c/src/codegen.rs:1492-1497` |
| `arena` block | `arena name(size: <expr>) { ... }`, allocates backing buffer via `calloc(1, cap)` and frees via `free` on block exit; supports `_kb`, `_mb`, `_gb` suffixes | `fef9c/src/frontend.rs:294-309,342`, `fef9c/src/typeck.rs:315-320`, `fef9c/src/codegen.rs:907-930`, `benchmarks/03_bump_alloc/bump_alloc.fef9:7` |
| `arena.alloc` | `name.alloc(size: <expr>, align: <const>) -> ptr`, inline aligned bump pointer | `fef9c/src/typeck.rs:463-465`, `fef9c/src/codegen.rs:1396-1425`, `benchmarks/03_bump_alloc/bump_alloc.fef9:10` |

### B. Raw Pointer Intrinsics (Require `unsafe { }` per `fef9c/src/ffi_audit.rs:11-12`)
| Intrinsic | Signature / Behavior | Verified Source Citation |
| :--- | :--- | :--- |
| `ptr_read_u8`, `ptr_write_u8` | `ptr_read_u8(p: ptr, idx: i64) -> u8`, `ptr_write_u8(p: ptr, idx: i64, val: u8)` | `fef9c/src/typeck.rs:143-144`, `fef9c/src/codegen.rs:1569-1611` |
| `ptr_read_u32`, `ptr_write_u32` | `ptr_read_u32(p: ptr, idx: i64) -> u32`, `ptr_write_u32(p: ptr, idx: i64, val: u32)` | `fef9c/src/typeck.rs:145-146`, `fef9c/src/codegen.rs:1569-1611` |
| `ptr_read_u64`, `ptr_write_u64` | `ptr_read_u64(p: ptr, idx: i64) -> u64`, `ptr_write_u64(p: ptr, idx: i64, val: u64)` | `fef9c/src/typeck.rs:147-148`, `fef9c/src/codegen.rs:1569-1611` |
| `ptr_read_f64`, `ptr_write_f64` | `ptr_read_f64(p: ptr, idx: i64) -> f64`, `ptr_write_f64(p: ptr, idx: i64, val: f64)` | `fef9c/src/typeck.rs:149-150`, `fef9c/src/codegen.rs:1569-1611` |
| `ptr_add` | `ptr_add(p: ptr, byte_offset: i64) -> ptr` (byte-stride GEP) | `fef9c/src/typeck.rs:151`, `fef9c/src/codegen.rs:1612-1620` |
| `ptr_to_u64`, `u64_to_ptr` | `ptrtoint` and `inttoptr` conversions | `fef9c/src/typeck.rs:152-153`, `fef9c/src/codegen.rs:1621-1633` |

### C. Console I/O (Managed Mode Only, Backed by C `printf` / `puts`)
| Intrinsic | Format / Behavior | Verified Source Citation |
| :--- | :--- | :--- |
| `print_i64` | `printf("%lld\n", v)` | `fef9c/src/typeck.rs:162`, `fef9c/src/codegen.rs:1668-1680` |
| `print_u64` | `printf("%llu\n", v)` | `fef9c/src/typeck.rs:163`, `fef9c/src/codegen.rs:1668-1680` |
| `print_hex` | `printf("0x%llx\n", v)` | `fef9c/src/typeck.rs:165`, `fef9c/src/codegen.rs:1668-1680` |
| `print_f64` | `printf("%g\n", v)` (hardcoded 6 significant digits, no precision flag) | `fef9c/src/typeck.rs:164`, `fef9c/src/codegen.rs:1681-1688` |
| `print_str` | `printf("%s", s)` | `fef9c/src/typeck.rs:166`, `fef9c/src/codegen.rs:1689-1695` |
| `println_str` | `puts(s)` | `fef9c/src/typeck.rs:167`, `fef9c/src/codegen.rs:1696-1701` |

### D. Floating-Point, Arithmetic, and SIMD
| Feature / Intrinsic | Behavior | Verified Source Citation |
| :--- | :--- | :--- |
| `f64` scalar | `+`, `-`, `*`, `/`, unary `-`, comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`), `as` casts to/from integers | `fef9c/src/lib.rs:32,94`, `fef9c/src/codegen.rs:783-794,1174-1188,1268-1276`, `benchmarks/02_lu_solve/lu_solve.fef9` |
| Integer ops | `+`, `-`, `*`, `/`, `%`, `&`, `|`, `^`, `<<`, `>>`, `~`, `!`, comparisons, `&&`, `||`, compound assignments | `fef9c/src/frontend.rs:210-246`, `fef9c/src/codegen.rs:1190-1228,1267-1284,1303-1334` |
| `matmul_f64` | Built-in intrinsic `matmul_f64(a, b, out, n)` lowering to 64x64x64 tiled 4x4 AVX2/FMA `<4 x double>` micro-kernel `@__fef9_matmul_f64_simd` | `fef9c/src/typeck.rs:156`, `fef9c/src/codegen.rs:92-303,1474-1483`, `benchmarks/01_matmul/matmul.fef9:8` |

### E. Types, Structs, Arrays, Control Flow, FFI, and Effects
| Feature | Behavior | Verified Source Citation |
| :--- | :--- | :--- |
| Scalar & pointer types | `i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32`, `u64`, `usize`, `f64`, `bool`, `ptr`, `*T`, `*mut T`, `&T`, `&mut T` | `fef9c/src/lib.rs:21-35,88-103` |
| Arrays | Fixed-size stack/static arrays `T[N]`, array literals, repeat init | `fef9c/src/lib.rs:36-40`, `fef9c/src/codegen.rs:846-892,932-980`, `examples/hello.fef9:56` |
| Structs, impls, enums | `struct` (`@packed`, `@repr(C)`, `@json` parsed; `@json` codegen NOT wired), `impl` methods, `enum` integer variants, `const`, `static [mut]` | `fef9c/src/lib.rs:169-219`, `fef9c/src/codegen.rs:503-530,809-838`, `apps/weather_66434/src/main.fef9`, `compiler/selfhost_front.fef9` |
| Strings & CLI args | String literals lower to null-terminated `[N+1 x i8]` `ptr`; `main(argc: i32, argv: *mut ptr) -> i32` supported | `fef9c/src/codegen.rs:1236-1239`, `compiler/selfhost_front.fef9:201` |
| Control flow | `if`/`else`, `while`, `loop`, `for i in a..b`, `match`, `break`, `continue`, `return`, `unsafe { }` | `fef9c/src/lib.rs:253-297`, `fef9c/src/codegen.rs:1009-1168` |
| Contracts, tests, includes | `pre { }`, `post(res) { }`, `@test`, `include "..."`, `extern "C" fn` | `fef9c/src/lib.rs:222-244`, `fef9c/src/frontend.rs:322-350`, `fef9c/src/codegen.rs:635-652,717-722` |
| Effect system | `no_alloc`, `alloc`, `io`, `net`, `fs`, `hw_io`, `mut_global`, `ffi`, `ui`, `spawn` enforced with `pure fn` checks, callee propagation, and `fef9.toml` ceilings | `fef9c/src/effects.rs:8,87-200` |
| FFI audit | `extern "C"` calls and raw hardware/pointer intrinsics require `unsafe { }`; `extern "C"` also requires `effects [ffi]` | `fef9c/src/ffi_audit.rs:7-79` |

### F. Bare-Metal and Hardware Intrinsics
- `mmio_read32`, `mmio_write32`, `mmio_read8`, `mmio_write8`, `mem_read64/32/16/8`, `mem_write64/32/16/8`, `dsb`, `wfe`, `nop`, `read_cntpct`, `read_cntfrq` (`fef9c/src/typeck.rs:131-142,157-161`, `fef9c/src/codegen.rs:1498-1667`, `kernel/hello_rpi4.fef9`).
- Note: On `x86_64-pc-windows-msvc`, `read_cntpct` and `read_cntfrq` return constant `0` (`fef9c/src/codegen.rs:1652-1667`).

### G. Features Proven NOT to Exist (Assumed Absent)
| Category | Missing Features | Evidence |
| :--- | :--- | :--- |
| Math & float widths | No `sqrt`, `sin`, `cos`, `pow`, `exp`, `log`, `fabs`, `floor`, `ceil`; no `f32` type | Absent from `fef9c/src/typeck.rs:130-171`, `fef9c/src/lib.rs:21-54`, and `fef9c/src/codegen.rs:1472-1703` |
| File I/O | No native file open/read/write/close/stat | Absent from `typeck.rs` builtins and `codegen.rs` `emit_call`; requires `extern "C"` `fopen`/`fread`/`fwrite`/`fclose` |
| Collections & strings | No `String`, `Vec`, `HashMap`, `sort`, UTF-8/Unicode decoding, string slicing helpers, or `size_of<T>()` | Absent from `typeck.rs` builtins and `codegen.rs`; `reflection.rs` (`@json`) is disconnected |
| Regex & JSON | No built-in regex engine or JSON parser | Absent from `fef9c/src/` |
| Time & concurrency | No clock/timer builtin on Windows, no threads, no mutexes/atomics/channels | `read_cntpct`/`read_cntfrq` return `0` on x86_64 (`codegen.rs:1652-1667`); no thread builtins |
| Networking & async | No native sockets, HTTP, or async runtime | `codegen.rs:1302` passes `Expr::Try`/`Expr::Await` through as no-ops; `typeck.rs:431,485` bypasses `std::` lookup via `has_std_import`; `apps/weather_66434/src/main.fef9` uses raw Win32 `wininet.dll` FFI |
| Formatted output | No `printf`-style format specifier builtin | `print_f64` hardcodes `%g\n` (`codegen.rs:1681-1688`) |

---

## 3. FFI and Standard-Library Rules

- **Tier A (Pure):** No `extern "C"` calls except where the task itself performs file I/O and no native FEF9 file I/O exists, in which case only C file I/O (`fopen`, `fread`, `fwrite`, `fclose`) is allowed and explicitly disclosed. All computation, data structures, hashing, sorting, and checksums must be written in pure FEF9.
- **Tier B (FFI-assisted):** Allowed only in Tier B tables, labeled separately from Tier A, with every `extern "C"` function listed per task. Calling C regex, C JSON, C math (`sqrt`), C `qsort`, or Winsock through FFI is never counted as a pure FEF9 win.
- **Competitor Rule:** Standard library only for C++, JavaScript (Node.js), Fortran, Rust, and Python. No third-party crates, npm packages, pip packages, BLAS/LAPACK, or external C libraries (no `serde_json`, no `regex` crate, no `numpy`, no `OpenBLAS`).
- **Algorithm Rule:** Same algorithm complexity across all languages for every Tier A task. Release flags:
  - C++: `-O3 -march=native` (compiler choice pending confirmation: `clang++ 20.1.8` recommended, or `g++ 10.3.0`)
  - Rust: `rustc -C opt-level=3 -C target-cpu=native` (or `cargo build --release` without extra crates; single-file `rustc` matches clean compile timing)
  - Fortran: `gfortran -O3 -march=native`
  - JavaScript: `node` plain (no extra flags)
  - Python: `python` (`CPython 3.12.4`) plain (no extra flags)
  - FEF9: `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\release\fef9c.exe build <file> --release -o <exe>` (invokes `clang -O3 -march=native -ffp-contract=fast`)

---

## 4. Pre-Registered Task Specifications

### Tier A: Core Language (Main Comparison)

#### Task 1: `nbody`
- **Spec:** Standard Benchmarks Game 5-body solar system simulation (Sun, Jupiter, Saturn, Uranus, Neptune, exact double-precision constants, offset momentum on Sun, `dt = 0.01`), **5,000,000 steps**.
- **Output format:** Two lines, initial system energy and final system energy, formatted to exactly 9 decimal places (`%.9f`).
- **Phase 0 FEF9 Pre-Registration:** **DNF-PURE (Tier A)**. Inventory proves FEF9 lacks `sqrt` (`f64` math intrinsics) and 9-decimal formatted float output (`print_f64` is hardcoded to `%g\n`). It will NOT be faked with FFI in Tier A.
- **Optional Tier B check (asks user):** Whether to also run a clearly labeled Tier B FFI `nbody` calling C `sqrt` and `printf("%.9f\n", ...)`.

#### Task 2: `mandelbrot`
- **Spec:** `2000 x 2000` grid, `max_iter = 50`, bailout `|z|^2 > 4.0` (`limit = 2.0`), standard Benchmarks Game mapping `Cr = 2.0*x/W - 1.5`, `Ci = 2.0*y/H - 1.0`. Pack 8 pixels per byte (MSB first, 1 if bounded else 0). Write binary PBM header `P4\n2000 2000\n` followed by `500,000` pixel bytes (`500,013` bytes total) to the output path passed as `argv[1]` (or default `out.pbm`).
- **Output format:** Single line printed to stdout containing the 64-bit FNV-1a hex checksum over the entire PBM file bytes (`0x<16 lowercase or uppercase hex digits>`, standardized to lowercase `0x%016llx` or decimal `u64` matching `print_u64`). Use **decimal unsigned 64-bit FNV-1a checksum** over all `500,013` PBM bytes so FEF9 can print it cleanly with `print_u64` with zero format-width mismatch. The Python harness additionally verifies the exact SHA-256 hash of the written PBM file on disk against the reference.
- **FEF9 FFI disclosure (Tier A file I/O exception):** `extern "C" fn fopen`, `fwrite`, `fclose` only for writing the PBM file. All Mandelbrot math, bit packing, and FNV-1a checksum are 100% pure FEF9.

#### Task 3: `binary_trees`
- **Spec:** Standard Benchmarks Game `binary-trees` with `max_depth = 18` (`min_depth = 4`).
  1. Allocate, check, and deallocate stretch tree of depth `19`.
  2. Allocate long-lived tree of depth `18`.
  3. For `depth = 4, 6, 8, ..., 18`: `iterations = 1 << (18 - depth + 4)`. Allocate, check, and deallocate `iterations` trees of depth `depth`, summing check values.
  4. Check long-lived tree and deallocate it.
- **Output format:** One line per result with exact integer counts:
  - `stretch=<check>`
  - `d=<depth> iter=<iterations> check=<sum>` (for `depth = 4, 6, ..., 18`)
  - `long_lived=<check>`
  - `total=<sum_of_all_checks>`
  (Simple label=int format so FEF9 `print_str` + `print_i64` matches competitors byte-for-byte without `printf`.)
- **FEF9 disclosure:** Uses `struct Node { left: *mut Node, right: *mut Node }` allocated via `alloc_bytes(16)` and released via `free_bytes`. Manual `16`-byte size is disclosed because FEF9 has no `size_of<T>()`. Zero `extern "C"` calls.

#### Task 4: `matrix_multiply` (Chosen over `spectral_norm`)
- **Selection rationale:** `spectral_norm` requires `sqrt`, which FEF9 lacks. `matrix_multiply` uses only `f64` addition, multiplication, and indexing, which FEF9 supports natively.
- **Spec:** Dense `1024 x 1024` row-major `f64` matrices `A`, `B`, `C`:
  - `A[i, j] = ((i * 131 + j * 17) % 100) as f64 * 0.01`
  - `B[i, j] = ((i * 19 + j * 97) % 100) as f64 * 0.01`
  - `C = A * B` using the **exact same explicit cache-friendly `i-k-j` triple loop** in user code across all 6 languages (no BLAS, no NumPy, no compiler-intrinsic `matmul_f64` in the Tier A equal-algorithm row).
- **Output format:**
  - `diag_sum_scaled=<i64>` where `diag_sum_scaled = floor(sum_{i=0..1023} C[i, i] * 1000.0)`
  - `c00_scaled=<i64>` where `c00_scaled = floor(C[0, 0] * 1000.0)`
  - `clast_scaled=<i64>` where `clast_scaled = floor(C[1023, 1023] * 1000.0)`
  (Exact integer scaling avoids `print_f64` `%g` truncation differences while preserving deterministic parity verification.)
  Note: FEF9 lacks `floor()`, so for strictly non-negative sums (`A[i,j] >= 0`, `B[i,j] >= 0`, so `C[i,j] >= 0`), truncating cast `as i64` equals `floor()`. All languages will use truncating conversion toward zero.
- **Optional appendix question (asks user):** Whether to also include a separate, explicitly labeled appendix row running FEF9's built-in `matmul_f64(a, b, out, n)` AVX2/FMA intrinsic (outside the equal-algorithm Tier A comparison).

#### Task 5: `file_word_count`
- **Input:** Deterministic `100 MB` (`104,857,600` bytes) `input.txt` generated once by a seeded Python script (`seed = 20261219`), containing mixed-case ASCII words, spaces, punctuation, and newlines. Same exact file for all languages.
- **Spec:** Tokenize contiguous ASCII letter runs (`[A-Za-z]+`), fold to ASCII lowercase (`A-Z` to `a-z`), count frequencies, sort by `count` descending then `word` lexicographically ascending.
- **Output format:** Exactly top 100 lines, each `<word> <count>\n` (or all unique words if fewer than 100).
- **FEF9 FFI disclosure (Tier A file I/O exception):** `extern "C" fn fopen`, `fread`, `fclose` only for reading `input.txt`. Hash table (open addressing with FNV-1a), ASCII lowercasing, and sorting are 100% pure FEF9 (no `qsort`, no C string/hash libraries).
- **Competitors:** Standard library only (C++ `std::unordered_map` + `std::sort`, Rust `std::collections::HashMap` + `sort_unstable`, Node.js `Map` + `Array.sort`, Python `collections.Counter` / `dict` + `sorted`, Fortran handwritten open-addressed hash table + sort since Fortran stdlib has no hash map).

---

### Tier B: Standard Library Reality Check (Separate Tables)

#### Task 6: `json_parse`
- **Input:** Deterministic `50 MB` (`~52,428,800` bytes) `input.json` generated once by a seeded Python script (`seed = 20261219`): a JSON array of objects shaped `{"id": <int>, "meta": {"tag": "<ascii>", "nested": {"amount": <int>}}}`.
- **Spec:** Parse the JSON structurally (no naive substring scan cheating) and compute the exact `i64` sum of all `meta.nested.amount` values.
- **Output format:** Single integer line `<sum>` plus `<record_count>` (`count=<N>\nsum=<S>`).
- **Expected stdlib reality:**
  - `Python`: stdlib `json.loads`
  - `Node.js`: stdlib `JSON.parse`
  - `C++`, `Rust`, `Fortran`: NO JSON parser in standard library, so each uses a handwritten recursive-descent JSON parser (clearly disclosed alongside stdlib parsers).
  - `FEF9 Pure`: Handwritten recursive-descent JSON parser in FEF9 using only `fopen`/`fread`/`fclose` for reading `input.json` (disclosed).

#### Task 7: `regex_dna`
- **Input:** Deterministic `1,000,000`-base FASTA sequence generated using the standard Benchmarks Game LCG (`IM = 139968`, `IA = 3877`, `IC = 29573`, `seed = 42`, `ALU` + `IUB` + `HOMO_SAPIENS` frequencies, 60-char lines).
- **Spec:** Count matches for the 9 standard Benchmarks Game `regex-dna` patterns:
  1. `agggtaaa|tttaccct`
  2. `[cgt]gggtaaa|tttaccc[acg]`
  3. `a[act]ggtaaa|tttacc[agt]t`
  4. `ag[act]gtaaa|tttac[agt]ct`
  5. `agg[act]taaa|ttta[agt]cct`
  6. `aggg[acg]aaa|ttt[cgt]ccct`
  7. `agggt[cgt]aa|tt[acg]accct`
  8. `agggta[cgt]a|t[acg]taccct`
  9. `agggtaa[cgt]|[acg]ttaccct`
  (Case-insensitive matching, non-overlapping counts.)
- **Output format:** 9 lines `<pattern> <count>\n` plus `length=<raw_len>\n`.
- **Expected stdlib reality (asks user confirmation):**
  - `C++` (`<regex>`), `Node.js` (`RegExp`), `Python` (`re`) have standard-library regex engines.
  - `Rust` stdlib, `Fortran` stdlib, and `FEF9` have NO built-in regex engine. Under the strict stdlib-only rule, please confirm whether Rust, Fortran, and FEF9 should be marked **`DNF-NO-STDLIB-REGEX`** (recommended for an honest stdlib reality check) or also include a separately labeled handwritten matcher.

#### Task 8: `correctness_traps`
Fixed inputs probing edge-case correctness and static/runtime diagnostics:
1. **`i64` signed overflow:** `9223372036854775807 + 1` (document trap/panic, wraparound, BigInt/promotion, UB, or silent wrong answer).
2. **Empty file handling:** `0`-byte `empty.txt` (verify graceful read of 0 bytes without crash, hang, or OOB read).
3. **Byte vs Unicode length and indexing:** UTF-8 string `"caf\u00e9\u{1F680}"` (10 UTF-8 bytes, 5 Unicode scalar values; report both reported length and element at index 3).
4. **Mixed-case string sorting:** `["Banana", "apple", "Cherry", "apricot", "APPLE"]` (document ASCII/code-point sort order vs locale sort order, or DNF if no built-in string/sort exists).
- For FEF9 specifically: also run `fef9c.exe check`, `fef9c.exe lint`, and `fef9c.exe test <file> --check-ub` and record exact exit codes and verbatim warnings/diagnostics in `RESULTS.md`.

### Optional Task: HTTP Server (NOT Scheduled in Tier A)
- Inventory proves FEF9 has **NO native socket, TCP, or HTTP runtime**. The only networking in the repo is raw Win32 `wininet.dll` FFI in `apps/weather_66434/src/main.fef9`, and `benchmarks/04_async_http_json/http_json.fef9` only passes `check` due to the `has_std_import` bypass in `fef9c/src/typeck.rs:431,485`.
- **Recommendation:** Skip HTTP server entirely. Please confirm if you want it skipped or added as a **Tier B Optional (Winsock FFI only)** benchmark.

---

## 5. Metrics and Harness Methodology

`benchmark_unbiased\run_all.py` (to be written in Phase 3) will enforce:
- **Clean build timing:** Delete prior build artifacts before building; time compilation separately from execution. For Python and Node.js, measure minimal startup time (`python -c ""` / `node -e ""`) instead of compile time.
- **Executable size:** Record exact byte size of each compiled binary (N/A for Python and Node.js).
- **Correctness gate:** Run each language once against a reference output before timing; compare exact output hash (SHA-256). Any mismatch is recorded as `FAIL` and is not timed.
- **Interleaved rounds:** Execute round-robin across all passing languages per round, **3 warmup rounds** (discarded) followed by **15 timed rounds**, **60-second timeout** per run.
- **Statistics:** Report **median**, **min**, and **standard deviation** across all 15 timed runs. Never report min only. Never silently exclude outliers.
- **Lines of code (LOC):** Count non-blank, non-comment lines for every source file.
- **Diagnostics:** Capture FEF9 `check`, `lint`, and `test --check-ub` outputs and exit codes; capture competitor compiler warnings (e.g., `-Wall -Wextra` for C++/Fortran, default warnings for Rust).
- **Outputs:** `benchmark_unbiased\results_raw.csv` (every timed sample) and `benchmark_unbiased\RESULTS.md` (one table per task, Tier A and Tier B never mixed, no single overall winner score, full FFI disclosure list, threats to validity, exact clean-folder reproduction commands).

---

## 6. Phase 4 Raspberry Pi 4 Bare-Metal Check (Separate from Runtime Tables)

- Build the existing `kernel\hello_rpi4.fef9` using:
  `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\release\fef9c.exe build ..\kernel\hello_rpi4.fef9 --mode=bare --release --linker-script=..\kernel\rpi4_linker.ld --raw-bin=..\kernel\kernel8.img -o ..\kernel\hello_rpi4.elf`
- Record: success or exact error, `.elf` size, `kernel8.img` size, ELF header/machine inspection, and whether the same `.fef9` source compiles for Windows or is Pi-specific.
- Kept strictly separate from x86_64 Windows runtime tables. No hardware boot claim will be made without physical Raspberry Pi 4 confirmation from the user.

---

### Decisions Recorded (User Reply: "1 and 3 approved")
1. **C++ compiler:** `C:\Program Files\LLVM\bin\clang++.exe` (LLVM 20.1.8, `-std=c++20 -O3 -march=native -Wall -Wextra`).
2. **HTTP server:** Skipped (not requested; FEF9 has no native sockets).
3. **Optional Tier B / appendix extras (all approved):**
   - Separate labeled appendix row for FEF9's built-in `matmul_f64` AVX2/FMA intrinsic in `matrix_multiply` (outside the equal-algorithm Tier A table).
   - Separate labeled Tier B FFI `nbody` (`nbody_ffi.fef9` calling `extern "C" fn sqrt` and `printf`).
   - In `regex_dna`, mark Rust, Fortran, and FEF9 as `DNF-NO-STDLIB-REGEX`.
