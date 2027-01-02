<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/fef9-logo.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/fef9-logo-light.png">
  <img alt="FEF9 (Frank Edward Forrester 9000) Logo" src="assets/fef9-logo-light.png" width="380">
</picture>

# FEF9 `v1.2.1`

**Experimental programming language derived from a joke prompt to create a language that mixes Fortran & JavaScript with Rust to make a totally new programming language that is...  Fast, safe, effect-checked, self-hosted systems programming language built for humans, bare metal, and AI agents.**

*Fortran-class numerical throughput. Rust-class safety with zero manual lifetime annotations. Modern ergonomics. AI-native clarity.*

[![Version](https://img.shields.io/badge/version-1.2.1-FFC107?style=for-the-badge)](CHANGELOG.md)
[![License: MIT](https://img.shields.io/badge/license-MIT-0D6EFD?style=for-the-badge)](LICENSE)
[![LLVM 20](https://img.shields.io/badge/backend-LLVM%2020-262B31?style=for-the-badge)](docs/COMPILER_ARCHITECTURE.md)
[![Self-Hosted](https://img.shields.io/badge/self--hosted-Stage--2%20fixed%20point-FF6B00?style=for-the-badge)](docs/COMPILER_ARCHITECTURE.md)
[![Conformance](https://img.shields.io/badge/conformance-54%2F54%20S0%20%7C%2037%2F37%20S2-198754?style=for-the-badge)](tests/conformance/)
[![Bare-Metal](https://img.shields.io/badge/bare--metal-Raspberry%20Pi%204-C51A4A?style=for-the-badge)](docs/BARE_METAL_RPI4.md)

[![Download Frank's FEF9 DOOM 442KB](https://img.shields.io/badge/%E2%AC%87%20Frank%27s%20FEF9%20DOOM!-442%20KB%20EXE-E63946?style=for-the-badge)](https://github.com/ciphersson/FEF9/raw/refs/heads/main/examples/FEF9_DOOM9000/releases/FEF9_DOOM9000_442KB.exe)
[![Download Frank's FEF9 DOOM All-in-One OST](https://img.shields.io/badge/%E2%AC%87%20Frank%27s%20FEF9%20DOOM!%20OST-9.47%20MB%20All--in--One%20EXE-FF6B00?style=for-the-badge)](https://github.com/ciphersson/FEF9/raw/refs/heads/main/examples/FEF9_DOOM9000/releases/FEF9_DOOM9000_ALL_IN_ONE.exe)
[![DOOM Showcase](https://img.shields.io/badge/Screenshots%20%26%20Video-FEF9__DOOM9000-00B4D8?style=for-the-badge)](examples/FEF9_DOOM9000/)
[![Download WinTask 9000](https://img.shields.io/badge/%E2%AC%87%20WinTask%209000-302.5%20KB%20EXE-2B9348?style=for-the-badge)](https://github.com/ciphersson/FEF9/raw/refs/heads/main/examples/FEF9_WinTask_9000/releases/FEF9_WinTask_9000.exe)

[Quick Start](#quick-start) | [What's New in v1.2.1](#whats-new-in-v121-borrow-checker-adversarial-hardening) | [Showcase Downloads](#showcase-apps-ready-to-run-windows-exes) | [Benchmarks](#verified-benchmarks) | [Language Tour](#language-tour) | [Architecture](#architecture--self-hosting) | [Spec](spec/FEF9_SPEC_1.0.md) | [Docs](docs/)

</div>

---

## Showcase Apps (Ready-to-Run Windows EXEs)

<div align="center">

<a href="examples/FEF9_DOOM9000/"><img src="examples/FEF9_DOOM9000/media/hero_banner.png" alt="Frank's FEF9 DOOM!" width="560"></a>

| App | Size | One-Click Download | Details |
| --- | ---: | :---: | --- |
| **Frank's FEF9 DOOM! (Zero-Asset)** | **442 KB** | [![Download 442KB](https://img.shields.io/badge/Download-442%20KB%20EXE-E63946?style=for-the-badge)](https://github.com/ciphersson/FEF9/raw/refs/heads/main/examples/FEF9_DOOM9000/releases/FEF9_DOOM9000_442KB.exe) | Full OpenGL 3.3 PBR + ray-traced FPS with procedural synth in one tiny `.exe` ([Showcase](examples/FEF9_DOOM9000/)) |
| **Frank's FEF9 DOOM! (All-in-One OST)** | **9.47 MB** | [![Download All-in-One](https://img.shields.io/badge/Download-9.47%20MB%20OST%20EXE-FF6B00?style=for-the-badge)](https://github.com/ciphersson/FEF9/raw/refs/heads/main/examples/FEF9_DOOM9000/releases/FEF9_DOOM9000_ALL_IN_ONE.exe) | Single standalone `.exe` with custom icon, 6-stage reactive Doom face bar & both MP3 tracks ([Showcase](examples/FEF9_DOOM9000/)) |
| **FEF9 WinTask 9000 v2.1 PRO** | **302.5 KB** | [![Download WinTask](https://img.shields.io/badge/Download-302.5%20KB%20EXE-2B9348?style=for-the-badge)](https://github.com/ciphersson/FEF9/raw/refs/heads/main/examples/FEF9_WinTask_9000/releases/FEF9_WinTask_9000.exe) | Native Win32 Task Manager with live GPU/VRAM & up to 128 cores ([Showcase](examples/FEF9_WinTask_9000/)) |

</div>

---

## What's New in `v1.2.1` (Borrow-Checker Hardening, AI-Native Toolchain `3.23`-`3.25` & Performance Audit)

`v1.2.1` closes every soundness gap surfaced by the 42-file Borrow Checker Adversarial Test Suite ([`benchmarks/BORROW_ADVERSARIAL_RESULTS.md`](benchmarks/BORROW_ADVERSARIAL_RESULTS.md)), completes the full AI-native developer toolchain (`3.23`-`3.25`, **`25/25`** roadmap packages), and ships 13 compiler/stdlib performance upgrades ([`benchmarks/PERF_AUDIT_RESULTS.md`](benchmarks/PERF_AUDIT_RESULTS.md)):

- **Zero-Linker Fast Toolchain (`3.23`):** New sandboxed `FastAstInterpreter` (`fef9c test --fast --check-ub`, `fef9c check --with-lint --strict`) runs pure `@test` suites with zero linker invocation (`median_check=9.46 ms`, `median_fast_test=9.20 ms` in release).
- **Explicit Boundary Contracts (`3.24`):** New `fef9c audit <file.fef9|.f9> [--strict] [--mode=bare] [--format=json]` with `E0904`/`E0905` enforcement for `// SAFETY:` and `// FFI:` comments, `.f9` submodule resolution, and [`spec/BOUNDARY_CONTRACTS.md`](spec/BOUNDARY_CONTRACTS.md).
- **Idiomatic Corpus & 60-Task Eval Suite (`3.25`):** Added [`corpus/`](corpus/) (7 strict-lint, strict-audit reference modules) and [`evals/`](evals/) (`60/60` reference pass, `6/6` single-turn JSON repair, `cl100k_base=6,102` / `o200k_base=6,113` tokens).
- **13 Performance Audit Fixes:** Whole-program `define internal` + `inlinehint` on `--release`, single-pointer `self` `noalias`, opt-in `--fp-contract=fast` (keeping default `--release` strictly IEEE-754 bit-exact), `realloc_bytes` in `Vec`/`String::reserve`, `O(1)` POD `clear()`/`drop()`, bulk ASCII run `memcpy_bytes` in `std/json_derive.fef9`, single-reserve `String::push_i64`, zero-copy `HashMap::contains_key`, `O(N log N)` `quicksort_cstrs`, lazy `Arena::new()` ID allocation, `OnceLock` cached `std/` ASTs + `HashSet` dedup in `monomorph.rs`, first-byte reject in Stage-2 `pool_add_slice`, and single-pass `audit_boundaries`.
- **Fresh Verified Benchmarks (`--release --target-cpu=native`, exact SHA-256):** Suite 1: `01_matmul` **`140.57 ms`** (`2.23x` vs C++), `02_lu_solve` **`15.44 ms`** (`-18.0%`), `03_bump_alloc` **`5.22 ms`** (`5.14x` vs C++, `1.35x` vs Rust). Suite 2: `mandelbrot` **`145.28 ms`** (**1st**, `2.11x` vs C++), `matrix_multiply` **`238.47 ms`** (**1st**), `binary_trees` **`287.89 ms`** (`13.1x` vs C++), `json_parse` **`94.50 ms`** (**1st**), `regex_dna` **`109.42 ms`** (**1st**), `file_word_count` **`399.02 ms`** (**1st**), `nbody` **`169.34 ms`** strict IEEE-754 (**`152.98 ms`** with opt-in `--fp-contract=fast`).
- **Inter-Procedural Escape & Variance Checking (`E0404`, `E0405`, `E0408`):** Multi-origin provenance tracks borrows through function calls, `Option<&T>`, and reborrowed `&str` slices, blocking inner-scope escapes and variance traps (`&mut slot` + shorter-lived borrow).
- **Zero Hidden Borrows (`E0409`, `E0410`, `E0411`):** Rejects borrowed reference/slice fields in user structs (`E0409`; raw `ptr` stays allowed and index-based parsers work cleanly), borrowed references across `.await` in `async fn` (`E0410`), and mutating captured outer bindings inside closures (`E0411`).
- **Range-Accurate Mutable Slices (`E0402`):** Unwraps `&mut arr[a..b]` and tracks constant `PlaceRange::Slice` ranges so disjoint splits (`arr[0..2]` vs `arr[2..4]`) compile while overlapping splits (`arr[0..3]` vs `arr[2..4]`) fail with `E0402` naming the active conflicting holder.
- **Packed 8-Byte Cross-Arena `ArenaRef` Protection (`[ARENA E0707]`):** Packs a non-zero 16-bit arena ID into the upper 16 bits of `gen` in `std/arena.fef9`, keeping `ArenaRef<T>` and `ArenaBytes` at **8 bytes** (`binary_trees_safe_arena`: `439.61 ms` median) while deterministically trapping cross-arena reuse (`rc=102`).
- **Thread, FFI, Codegen & Frontend Fixes:** Rejects capturing closures passed to `fn(...)` pointers (`E0305`), requires `unsafe { ... }` for `ptr_to_u64(&...)` (`E0901`), lowers unit-only enums cleanly as `i64`, strips optional UTF-8 BOMs in the lexer, and makes `diag.rs` patch slicing char-boundary safe.

---

## What's New in `v1.2.0` (Pure-FEF9 Core Upgrade)

`v1.2.0` moves major pieces of the FEF9 toolchain, standard library, test suite, and self-hosted compiler out of Rust/Python and into **100% pure, zero-`unsafe` FEF9** while preserving full speed and security guarantees:

- **Pure-FEF9 Developer Toolchain (`tools/`):** Added 4 standalone, zero-`unsafe`, zero-`extern "C"` binaries (`135-209 KB` release executables, strict-lint clean, compact `--format=json` / JSON-RPC 2.0):
  - `fef9_conformance`: Runs the full spec conformance suite **`1.20x` faster than Python** (`3.84 s` JSON vs `4.61 s`).
  - `fef9_fmt_lint`: Byte-for-byte idempotent canonical formatter (`fmt --check`/`--write`) and strict linter (`L0101`-`L0108`).
  - `fef9_pkg`: FIPS 180-4 SHA-256 package lockfile (`init`/`lock`/`verify`, `E1003`) and manifest/effect auditor (`E1004`, `E0501`, `E0502`).
  - `fef9_lsp`: Binary-safe `Content-Length` framed JSON-RPC 2.0 Language Server (`initialize`, diagnostics, `hover`, `definition`, `completion`).
- **Stage-2 Pure-FEF9 Compiler Upgrade (`compiler/`):** Expanded Stage-2 conformance from **`24/24` -> `37/37`** with `pre`/`post` runtime contracts (`E0601`/`E0602`), `mod` + visibility (`E0316`/`E1005`), lexer/typeck/borrowck parity, and `v1.0.1` security parity. Switched Stage-2 to portable `-march=x86-64` default with opt-in `--target-cpu=<CPU>` and cross-platform LLVM tool discovery. Consolidated low-level memory/symbol helpers into `compiler/ast.fef9` so **all 8 higher-level compiler passes have `0` `unsafe { }` blocks**.
- **Top-Level Pure-FEF9 Standard Library (`std/`) & Native Tests (`tests/native/`):** Promoted all **`21` `.fef9` stdlib modules** out of `fef9c/std/` to top-level `std/` (20 top-level + `std/net/http.fef9`), including `std/json_derive.fef9` extracted out of Rust (`fef9c/src/reflection.rs` reduced from `831` -> `237` lines). Added 3 zero-`unsafe`, zero-`extern "C"` native `@test` suites covering core language, collections/arena/`Drop`, and security/JSON/crypto/CPU dispatch.
- **Triple-Bootstrap CI & Automated Release Bundles:** `.github/workflows/ci.yml` now verifies the top-level `std/` layout, cross-platform LLM spec budget, **Stage-2 == Stage-3 SHA-256 fixed point**, all 4 pure-FEF9 tools, and native `@test` suites. `.github/workflows/release.yml` packages `fef9c`, `fef9c_stage2` (Windows), top-level `std/`, and all 4 pure-FEF9 tools into every GitHub Release.
- **Zero Speed or Security Regression:** Verified live across all benchmarks (`6/9` faster than `v0.6.0` under `--target-cpu=native`, `matmul_intrinsic` `138.9 ms` portable, `8/8` exact SHA-256 output matches), **`75/75` integration tests**, and **`5,000/5,000` fuzz inputs** with `0` warnings.

---

## Why FEF9?

**FEF9** (*Frank Edward Forrester 9000*) is an LLVM-backed systems, numerical, and application programming language designed around **four equal pillars**:

1. **Fortran-Class Performance:** Contiguous stack/static arrays, built-in `@` matrix multiplication lowered to AVX2/FMA kernels, `noalias` semantics, and zero garbage collection.
2. **Rust-Class Safety Without `<'a>` Lifetimes:** Single ownership, deterministic reverse-order `Drop` (RAII), CFG borrow checking (`E0402`-`E0407`), permanent ban on manual lifetime annotations (`E0401`), explicit `effects [...]`, and a runtime `--check-ub` shadow verifier (`E0701`-`E0706`) with zero overhead in `--release`.
3. **Modern Ergonomics:** Newline-terminated syntax (no trailing semicolons), generics + const generics + traits, algebraic enums with exhaustive `match`, `Option<T>` / `Result<T, E>` + `?`, owned `String` / `Vec<T>` / `HashMap<K, V>`, closures, `@json` reflection, and stackless `async fn` / `.await`.
4. **Built for AI Agents & LLMs:** Explicit local effect contracts, one canonical syntax, structured JSON diagnostics, strict `unsafe`/`ffi` boundaries (`E0901`-`E0902`), and reproducible SHA-256 lockfiles (`E0903`, `E1003`).

> **Self-hosted & verified:** FEF9 `v1.2.1` ships with **both** the Rust Stage-0 compiler (`fef9c/`) and a modular **100% pure-FEF9 Stage-2 compiler** (`compiler/`, 11 modules, 168 functions, `0` `unsafe { }` blocks across all 8 passes) proven through a triple-stage bootstrap (`Stage-0 -> Stage-1 -> Stage-2 -> Stage-3`) with bit-for-bit identical LLVM 20 IR (`SHA-256`).

---

## Verified Benchmarks

From [`benchmark_unbiased/RESULTS.md`](benchmark_unbiased/RESULTS.md) (Intel Core i5-9400F, 31.89 GB RAM, Windows 10, LLVM `20.1.8`, `rustc 1.89.0`, `gfortran 14.1.0`, `node v24.19.0`, `python 3.12.4`; 3 interleaved warmups + 15 interleaved timed rounds; SHA-256 output verified before timing; no outliers excluded).

### Tier A: Equal-Algorithm Core Language (Median Runtime, ms)

| Task | FEF9 | C++ | Rust | Fortran | Node.js | Python | FEF9 Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **`nbody`** (5M steps) | 177.186 | **166.008** | 183.002 | 324.260 | 610.447 | 32,635.018 | 2nd |
| **`mandelbrot`** (2000x2000) | **153.014** | 311.149 | 325.126 | 314.464 | 408.877 | 12,065.501 | **1st** |
| **`binary_trees`** (depth 18) | **309.846** | 3,805.838 | 4,142.669 | 3,760.716 | 961.103 | 9,829.045 | **1st** |
| **`matrix_multiply`** (1024x1024) | **226.275** | 310.176 | 293.487 | 251.044 | 2,074.611 | TIMEOUT | **1st** |
| **`file_word_count`** (100 MB) | **391.866** | 493.849 | 812.987 | 558.461 | 4,693.006 | 4,386.673 | **1st** |

*Separate intrinsic note:* FEF9's built-in 64x64x64 tiled 4x4 AVX2/FMA `matmul_f64` micro-kernel completes 1024x1024 matmul in **143.124 ms** median (reported separately from the equal-algorithm `i-k-j` loop above).

### Tier B: Stdlib Reality Check (Median Runtime, ms)

| Task | FEF9 | C++ | Rust | Fortran | Node.js | Python | FEF9 Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **`json_parse`** (50 MB) | **97.164** | 133.937 | 102.615 | 118.399 | 691.798 | 1,364.025 | **1st** |
| **`regex_dna`** (1M bases) | **109.656** | 3,979.138 | DNF* | DNF* | 135.100 | 676.663 | **1st** |

*\*Rust and Fortran have no regex engine in their standard libraries; FEF9 uses pure-FEF9 `std::regex`.*  
Full methodology, raw numbers, and `correctness_traps` results: [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

---

## Quick Start

**Prerequisites:** Rust (stable 1.80+), LLVM/Clang 20+, Python 3.10+.

```bash
# 1. Build Stage-0 compiler (only depends on std, serde, serde_json)
cd fef9c
cargo build --release

# 2. Check version
./target/release/fef9c --version

# 3. Check, lint, build, and run an example
./target/release/fef9c check ../examples/hello.fef9
./target/release/fef9c lint ../examples/hello.fef9
./target/release/fef9c build ../examples/hello.fef9 --release -o hello
./hello

# 4. Run full verification suites
cargo test --test fuzz_smoke
cargo test --test integration_tests
./target/release/fef9c test --check-ub
cd ..
python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c
```

See [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) for Windows/Linux/macOS setup, CodeView PDB / DWARF v5 debugging, and VS Code integration.

---

## Language Tour

### 1. Explicit Effects & Pure Functions
```fef9
module app::hello

pub pure fn square(x: i64) -> i64
    effects [no_alloc]
    pre { x >= 0 }
    post(res) { res >= x }
{
    return x * x
}

pub fn main() -> i32
    effects [io]
{
    println_str("Hello from FEF9 v1.2.1!")
    print_i64(square(7))
    return 0
}
```

### 2. Generics, Traits, `Result<T, E>`, and `?`
```fef9
pub fn pick_max<T: Ord>(a: T, b: T) -> T
    effects [no_alloc]
{
    if a > b { return a }
    return b
}

pub fn safe_div(a: i64, b: i64) -> Result<i64, i32>
    effects [no_alloc]
{
    if b == 0 { return Err(1) }
    return Ok(a / b)
}

pub fn compute() -> Result<i64, i32>
    effects [no_alloc]
{
    let q = safe_div(84, 2)?
    return Ok(pick_max::<i64>(q, 10))
}
```

### 3. Owned Collections & Deterministic `Drop`
```fef9
pub fn demo() -> i64
    effects [alloc]
{
    let mut v: Vec<i64> = Vec::<i64>::new()
    v.push(10)
    v.push(32)
    let mut s = String::from("FEF9")
    s.push_str(" v1.2.1")
    return v.len() + s.len()
}
```

### 4. Matrix Multiplication (`@`)
```fef9
pub fn mat_mul(a: f64[2, 3], b: f64[3, 2]) -> f64[2, 2]
    effects [no_alloc]
{
    return a @ b
}
```

### 5. Stackless `async fn` / `.await` (Even on Bare Metal)
```fef9
pub async fn fetch_value(x: i64) -> i64
    effects [no_alloc]
{
    let _y = YieldOnce::new().await
    return x * 2
}

pub fn main() -> i32
    effects [no_alloc]
{
    if block_on(fetch_value(21)) == 42 { return 0 }
    return 1
}
```

### 6. Bare-Metal Raspberry Pi 4 MMIO (`--mode=bare`)
```fef9
const UART0_DR: u64 = 0xFE201000
const UART0_FR: u64 = 0xFE201018

pub fn uart_putc(ch: u8)
    effects [hw_io]
{
    unsafe {
        while (mmio_read32(UART0_FR) & (1 << 5)) != 0 {
            nop()
        }
        mmio_write32(UART0_DR, ch as u32)
    }
}
```

---

## Architecture & Self-Hosting

```mermaid
flowchart LR
    SRC[".fef9 Source"] --> FE["Lexer & Parser<br/>(frontend.rs)"]
    FE --> MOD["Module Graph<br/>(modules.rs)"]
    MOD --> ASYNC["Async Lowering<br/>(async_lower.rs)"]
    ASYNC --> MONO["Monomorphizer<br/>(monomorph.rs)"]
    MONO --> CHK["Type / Borrow / Effect / FFI<br/>(E0301-E1005)"]
    CHK --> CG["LLVM 20 IR Codegen<br/>(+ optional --check-ub)"]
    CG --> BIN["Native EXE / ELF / Mach-O<br/>or RPi4 kernel8.img"]
```

```mermaid
flowchart LR
    S0["Stage-0<br/>(Rust fef9c)"] -->|compiles compiler/| S1["Stage-1<br/>fef9c_stage1"]
    S1 -->|compiles compiler/| S2["Stage-2<br/>fef9c_stage2 + stage2.ll"]
    S2 -->|compiles compiler/| S3["Stage-3<br/>fef9c_stage3 + stage3.ll"]
    S2 -.->|"SHA-256 bit-for-bit match<br/>1,045,073 bytes"| S3
```

Fixed-point hash verified on `compiler/main.fef9` (11 modules, 168 functions):
```text
stage2.ll: 1,045,073 bytes  SHA256=AD09A3626A7BCD4A5FD9CDE23AFE30B2F56C6B55B1C592A559468E2D39D94469
stage3.ll: 1,045,073 bytes  SHA256=AD09A3626A7BCD4A5FD9CDE23AFE30B2F56C6B55B1C592A559468E2D39D94469
```

---

## Feature & Verification Status (`v1.2.1`)

| Area | Status |
| --- | --- |
| Formal Language Spec | [`spec/FEF9_SPEC_1.0.md`](spec/FEF9_SPEC_1.0.md) (Sections 1-7 + complete Diagnostic Code Registry) |
| Conformance Suite | Stage-0 **`54/54`**, Stage-2 **`37/37`**, pure-FEF9 runner (`tools/fef9_conformance.fef9`, `1.20x` faster than Python) |
| Borrow Adversarial Suite | **`42` `.fef9` tests**, **`0` `COMPILES-UNSOUND`** in safe code ([`benchmarks/BORROW_ADVERSARIAL_RESULTS.md`](benchmarks/BORROW_ADVERSARIAL_RESULTS.md)) |
| Integration, Native & Fuzz Tests | **`76/76`** integration tests, **`3`** zero-`unsafe` native `.fef9` `@test` suites (`tests/native/`), **`5,000/5,000`** fuzz inputs (0 panics) |
| Pure-FEF9 Core Toolchain (`tools/`) | 4 standalone zero-`unsafe`, zero-`extern "C"` binaries: `fef9_conformance`, `fef9_fmt_lint`, `fef9_pkg`, `fef9_lsp` (`135-209 KB`) |
| Top-Level Pure-FEF9 Stdlib (`std/`) | **`21` `.fef9` modules** promoted out of `fef9c/std/`, including `std/json_derive.fef9` (`-594` lines of Rust) |
| Stage-2 Compiler Safety | Portable `-march=x86-64` default + `--target-cpu=<CPU>`, `pre`/`post` contracts, `mod` visibility, **`0` `unsafe { }` blocks** across all 8 passes |
| Security Hardening | Phases 1-7 + `v1.0.1` audit complete: UAF, 65k-slot poisoned `--check-ub`, `String`/`Vec`/`HashMap` ownership, RFC 8259 JSON hardening, `unsafe`-proof effects, unconditional slice bounds checks |
| Safe Arena API | Pure-FEF9 zero-`unsafe` generational `std::arena` (`Arena<T>`, `ArenaRef<T>`, `ByteArena`, `ArenaBytes`) with `[ARENA E0707]`/`[ARENA E0708]` traps |
| Portable SIMD Dispatch | Portable `x86-64` baseline + runtime `CPUID`/`XGETBV` dispatch (`_sse2`, `_avx`, `_avx2_fma`), opt-in `--target-cpu=<CPU>` |
| Compiler Scaling & Profiling | BFS dead private function DCE (`7,913x` smaller IR on 25k unused fns), `--profile-phases`, immutable scalar SSA params |
| AI-First Tooling | [`FEF9_LLM_SPEC.md`](FEF9_LLM_SPEC.md) (`3,850` cl100k / `3,891` o200k tokens, `13/13` snippets), [`llms.txt`](llms.txt), `check --format=json`, idempotent `fmt`, `lint --strict` |
| `--check-ub` Shadow Verifier | `E0701`-`E0706` (heap UAF/double-free, OOB, uninit, aliasing, MMIO align, `i64` overflow) |
| Pure-FEF9 Crypto | FIPS 180-4 SHA-256, RFC 4231 HMAC-SHA256, RFC 8439 Poly1305 & ChaCha20-Poly1305 AEAD |
| Concurrency & Async | `std::thread`, `std::sync` (`seq_cst` atomics, mutex, channel), stackless `async fn`/`.await` |
| Tooling | `fef9c lsp` + VS Code extension (`ide/vscode-fef9/`), CodeView PDB & DWARF v5 (`-g`) |
| Package Manager | `fef9.toml` workspaces, SemVer solver (`E1004`), `fef9.lock.json` (`E1003`), effect sandboxing (`E1002`) |
| Platforms | Windows (`x86_64`), Linux (`x86_64` WSL2 verified + `aarch64` `.o`), macOS (`aarch64` Mach-O `.o`), RPi4 bare-metal ELF + `kernel8.img` |

---

## Documentation Index

- [`spec/FEF9_SPEC_1.0.md`](spec/FEF9_SPEC_1.0.md) - Formal normative language specification
- [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) - Installation, CLI reference, debugging, testing
- [`docs/LANGUAGE_GUIDE.md`](docs/LANGUAGE_GUIDE.md) - Practical tour of FEF9 features and idioms
- [`docs/COMPILER_ARCHITECTURE.md`](docs/COMPILER_ARCHITECTURE.md) - Stage-0 pipeline, Stage-2 self-hosting, target matrix
- [`docs/STDLIB_REFERENCE.md`](docs/STDLIB_REFERENCE.md) - Standard library modules and compiler builtins
- [`docs/DIAGNOSTICS.md`](docs/DIAGNOSTICS.md) - Complete `E0001`-`E1005` & `L0101`-`L0104` reference
- [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) - Benchmark methodology, full tables, reproduction
- [`docs/AI_AGENT_GUIDE.md`](docs/AI_AGENT_GUIDE.md) - AI/LLM coding patterns and verification loop
- [`docs/BARE_METAL_RPI4.md`](docs/BARE_METAL_RPI4.md) - Freestanding AArch64 kernel guide
- [`docs/GITHUB_UPLOAD_GUIDE.md`](docs/GITHUB_UPLOAD_GUIDE.md) - Step-by-step first push & release tagging guide

---

## Roadmap

- **Shipped (`v0.6.0` - `v1.2.1`):** Full core language, generics, algebraic enums, `Drop`, borrow checker (incl. `E0408`-`E0411` adversarial hardening & packed 8-byte cross-arena `ArenaRef`), runtime `--check-ub`, concurrency/async, OS/networking/crypto stdlib, Linux/macOS targets, LSP + VS Code extension, DWARF v5 / CodeView PDB debug info, package manager, Stage-2 self-hosted triple bootstrap, formal spec, conformance suite, Security Fix Plan Phases 1-7 + `v1.0.1` audit hardening, `std::arena`, runtime `CPUID`/`XGETBV` SIMD dispatch, dead-function DCE / `--profile-phases`, AI-first tooling (`3.20`-`3.22`), and the **Pure-FEF9 Core Upgrade (`4.1`-`4.7`)**.
- **Next:** Security Phases 8 (Linux portability & CI) and 9 (benchmark fairness & equal-algorithm controls), remaining 17 Stage-2 conformance items (`37/54 -> 54/54`), and remaining AI-native milestones (`3.23`-`3.25`: fast link-free `check`/`test --fast`, formal `unsafe`/FFI boundary audit JSON, and public idiomatic corpus + eval suite).
- **Future (Paused):** ForgeOS experimental operating system written 100% in FEF9 is intentionally paused while the FEF9 ecosystem and showcase applications mature.

---

## Repository Layout

```text
.
├── fef9c/               # Stage-0 Rust compiler and integration/fuzz tests
├── std/                 # Top-level pure-FEF9 standard library (21 modules incl. arena & json_derive)
├── compiler/            # Stage-2 pure-FEF9 self-hosted compiler (11 modules + selfhost_front.fef9)
├── tools/               # Standalone pure-FEF9 CLI tools (conformance, fmt/lint, pkg, lsp)
├── spec/                # Formal normative specification (FEF9_SPEC_1.0.md)
├── tests/conformance/   # Section-by-section conformance suite & Python runner
├── tests/native/        # Zero-unsafe pure-FEF9 @test suites (core, collections/arena, security)
├── tests/borrow_adversarial/ # 42-file borrow-checker adversarial suite & runner
├── kernel/              # Bare-metal Raspberry Pi 4 kernel example, linker script, boot checklist
├── ide/vscode-fef9/     # VS Code extension & TextMate grammar
├── examples/            # Runnable examples incl. FEF9_DOOM9000 and FEF9_WinTask_9000
├── apps/weather_66434/  # Real desktop GUI weather app written in FEF9
├── benchmarks/          # Suite 1 (FEF9 vs C++ vs Rust), BORROW_ADVERSARIAL_RESULTS.md & report index
├── benchmark_unbiased/  # Suite 2: Unbiased 6-language benchmark suite & RESULTS.md
├── docs/                # In-depth user, compiler, stdlib, and AI guides
├── assets/              # Dual-theme logo assets
└── .github/             # Triple-bootstrap CI, automated release workflow, templates
```

---

## Contributing & License

Contributions are welcome! Please read [`CONTRIBUTING.md`](CONTRIBUTING.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md), and [`SECURITY.md`](SECURITY.md).

FEF9 is released under the **[MIT License](LICENSE)**. Copyright (c) 2026 Frank Edward Forrester & FEF9 Contributors.
