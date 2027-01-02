# FEF9 Phase 3.0 Master Roadmap (plan3_v0.7.md): v0.6.0 to v1.0.0

> **IMMUTABLE CORE MANDATE (Always-On Engineering Law):** Every FEF9 design, compiler pass, stdlib API, and security fix must simultaneously uphold:
> 1. **Performance & Lightweight Leadership:** Faster and more lightweight than Fortran, Rust, JavaScript, C++, and Python.
> 2. **#1 LLM Token Efficiency:** The best programming language for LLMs and coding agents, minimizing total end-to-end tokens (minimal boilerplate, zero `unsafe` for common fast patterns, zero manual lifetimes, canonical syntax, clear machine-readable errors).

*(Preserved copy of `plan3.md` updated for `v0.7.0` kickoff. `plan3.md` remains untouched as the `v0.6.0` milestone record.)*

This roadmap defines the complete engineering plan to take **FEF9** (*Frank Edward Forrester 9000*) from `fef9c v0.5.0` (a fast, effect-checked systems compiler) to `v1.0.0` (a complete, self-hosted, real-world systems programming language) before resuming the **ForgeOS** build on top of FEF9.

We execute **Tier 1 + Tier 2 first** as **`fef9c v0.6.0`**, because generics, algebraic enums, `Option<T>`/`Result<T, E>` + `?`, `String`/`Vec<T>`/slices, deterministic `Drop`, `f32`, real modules, and a finished borrow checker represent the single biggest leap from "fast experimental compiler" to "real-world systems language." Tier 3 (`v0.7.0`), Tier 4 (`v0.8.0`), and Stage-2 self-hosting plus the formal specification (`v1.0.0`) follow in strict dependency order.

---

## 1. Executive Summary & Current Baseline (`fef9c v0.5.0`)

### What Already Works Today
- **Compiler binary:** `fef9c/target/release/fef9c.exe` (0 warnings, 0 errors, 31/31 integration tests passing).
- **Verified benchmark performance (`benchmark_unbiased/RESULTS.md`):** 1st place in 6 of 7 timed tasks (`mandelbrot`, `binary_trees`, `matrix_multiply`, `file_word_count`, `json_parse`, `regex_dna`), 2nd place in `nbody` (176.5 ms vs C++ 163.9 ms), and 4/4 clean on `correctness_traps`.
- **Core safety foundations:** Compile-time effect checking (`effects.rs`: `E0501`-`E0504`), lexical borrow/move checking (`borrowck.rs`: `E0401`-`E0403`), FFI boundary auditing + SHA-256 lockfile (`ffi_audit.rs`: `E0901`-`E0903`), runtime contracts (`E0601`/`E0602`), and basic `--check-ub` traps (`E0701` null, `E0702` stack array OOB, `E0705` unaligned MMIO, `E0706` signed `i64` overflow).
- **Bare-metal target:** Compiles `kernel/hello_rpi4.fef9` into `EM_AARCH64` ELF and `kernel8.img` (QEMU `raspi4b` verified).
- **Pure-FEF9 stdlib starter:** `fef9c/std/{utf8,sort,regex,json}.fef9` with zero `extern "C"`.

### Why `v0.5.0` Is Not Yet a Complete Real-World Language
Today, non-trivial FEF9 programs feel like "faster, effect-checked C": developers manage raw `ptr`, `alloc_bytes`/`free_bytes`, and `unsafe {}` manually (2x-4x more LOC than Rust or C++). Several prototype modules exist in `fef9c/src/` (`monomorph.rs`, `layout.rs`, `reflection.rs`, `ub_verifier.rs`, `debuginfo.rs`) without being wired end-to-end into `frontend.rs`, `typeck.rs`, and `codegen.rs`. There is also no native concurrency/async runtime, no cross-platform OS/network stdlib, no Linux/macOS managed targets, no LSP/full debugger support, no package manager, no Stage-2 self-hosted compiler, and no formal language specification.

### MANDATE: Proclamation of Greatness - The Most LLM-Friendly Programming Language on Earth

Nothing short of making **FEF9 the most LLM-friendly programming language on Earth** is acceptable. Alongside beating C++, Fortran, Rust, JavaScript, and Python in runtime speed, safety, and systems control, **end-user token efficiency** is an equal, non-negotiable north star: when a human prompts an AI or coding agent to build, edit, debug, or verify software in FEF9, the user must spend **fewer total end-to-end tokens** (`spec context + repo context + generated code + repair turns + verification output`) than in any competing language.

**The 6 Architectural Laws of Maximum LLM Token Efficiency** (governing `3.20`-`3.25` and every future FEF9 release):
1. **Sub-4K Complete Mental Model (`3.20`):** The entire grammar, type system, effect lattice, ownership rules, stdlib map, and 14 canonical patterns fit inside `2,000-4,000` real BPE tokens (`cl100k_base` and `o200k_base`), verified automatically by CI.
2. **Single-Turn Mechanical Self-Repair (`3.21`):** `fef9c check --format=json` emits stable error codes, exact spans, and **one concrete mechanical patch** per diagnostic so agents self-repair in 1 turn instead of 4-6.
3. **Zero Style Entropy (`3.22`):** One canonical syntax enforced by `fef9c fmt` and `fef9c lint --strict` maximizes token predictability and eliminates boilerplate noise and ambiguity bugs.
4. **Sub-Second Link-Free Verification (`3.23`):** `fef9c check --with-lint` and `fef9c test --fast` verify pure code in milliseconds with compact JSON output and zero linker log spam.
5. **Local Reasoning Without Whole-Repo Context (`3.24`):** Explicit `effects [...]`, zero manual `<'a>` lifetimes (`E0401`), and `fef9c audit --json` unsafe/FFI contracts let agents safely edit any function locally without loading transitive call graphs.
6. **Objective Frontier-Model Eval Proof (`3.25`):** Track real BPE token counts, pass@1, and single-turn repair rate across a 50-100 task eval suite after every milestone.

### Core Foundational Goal: Preferred Programming Language for AI, Agents, and LLMs

Alongside beating C++, Fortran, Rust, and JavaScript in speed, safety, and systems control, an **equal top-level foundational goal** of FEF9 is to be the **preferred programming language for all AIs, coding agents, and LLMs**. Ease of use for AI coding is foundational to FEF9's purpose, not an afterthought:

1. **Zero-Ambiguity Canonical Grammar:** Newline-terminated statements, single canonical formatting (`fef9c fmt`), zero hidden macros or implicit control flow, and zero manual lifetime annotations (`<'a>` permanently forbidden via `E0401`).
2. **Machine-First Structured Diagnostics:** Exact `file:line:col` source spans (`diag.rs`), `--json` output, stable non-overlapping error codes (`E0301`-`E1005`, `L0101`-`L0105`), and deterministic fix hints so LLM agents can self-correct in a single round-trip.
3. **Explicit Local Reasoning via `effects [...]`:** Every function declares its side-effect contract (`no_alloc`, `alloc`, `io`, `concurrent`, `net`, `env`, `proc`, `rand`, `ffi`), allowing AI agents to reason safely about any function without loading transitive call graphs.
4. **Low-Token, Single-Way-to-Do-It Ergonomics:** Built-in `Option<T>`/`Result<T, E>` + `?`, `String`, `Vec<T>`, `HashMap<K, V>`, `@json` compile-time reflection, `std::sync`, `std::thread`, `std::fs`, `std::net`, and `std::http` cut boilerplate 2x+ compared to manual pointer code.
5. **Automated Machine-Verified Guardrails:** `--check-ub` shadow provenance runtime (`E0701`-`E0706`), `@test` integration runner, bare-metal effect ceilings (`E0501`), and `--locked` SHA-256 lockfiles (`E0903`) let agents prove correctness mechanically before deployment.
6. **AI-Ergonomics Gate on Every Work Package (`3.10`-`3.19`):** Keep `FEF9_LLM_MANIFEST.md` and `FEF9exsample.md` synchronized with compile-verified canonical snippets, maintain zero ambiguous overloads, and test new features against strict JSON diagnostics.

### Both Benchmark Testing Suites (Baseline Recorded at `fef9c v0.6.0`)

#### Suite 1: Phase-2 Systems & Micro-Kernel Suite (`benchmarks/run_bench.py`, `benchmarks/results/latest.json`)
Run command: `C:\Python312\python.exe benchmarks\run_bench.py`

| Benchmark | `fef9` v0.7.0 Median (ms) | `cpp` Median (ms) | `rust` Median (ms) | Notes |
| :--- | ---: | ---: | ---: | :--- |
| `01_matmul` | **140.031** (`p95=141.585`) | 294.941 (`p95=375.049`) | 289.784 (`p95=341.347`) | **2.07x-2.11x faster** than Rust/C++ (`-2.0%` vs `v0.6.0`) |
| `02_lu_solve` | **19.531** (`p95=20.925`) | 16.747 (`p95=17.539`) | 17.806 (`p95=19.381`) | `-5.0%` faster than `v0.6.0` |
| `03_bump_alloc` | **10.096** (`p95=11.502`) | 28.348 (`p95=56.996`) | 8.548 (`p95=9.590`) | **2.81x faster** than C++ (`-3.4%` vs `v0.6.0`) |
| `04_async_http_json` | Check gate OK | N/A | N/A | Type/effect/monomorph check (`async_await` & `net_loopback` tested live separately) |

#### Suite 2: Unbiased 6-Language Suite (`benchmark_unbiased/run_all.py`, `RESULTS.md`, `results_raw.csv`)
Run command: `C:\Python312\python.exe benchmark_unbiased\run_all.py` (3 warmups + 15 interleaved timed rounds, Intel Core i5-9400F, 31.89 GB RAM, Windows 10, `fef9c v0.7.0`)

| Benchmark | Tier | `fef9` v0.7.0 (ms) | `cpp` (ms) | `rust` (ms) | `fortran` (ms) | `js` (ms) | `python` (ms) | Rank |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `nbody` | Tier A | **177.186** | 166.008 | 183.002 | 324.260 | 610.447 | 32,635.018 | **2nd** (`+0.3%` vs `v0.6.0`) |
| `mandelbrot` | Tier A | **153.014** | 311.149 | 325.126 | 314.464 | 408.877 | 12,065.501 | **1st** (2.03x vs C++) |
| `binary_trees` | Tier A | **309.846** | 3,805.838 | 4,142.669 | 3,760.716 | 961.103 | 9,829.045 | **1st** (3.10x vs JS, arena disclosed) |
| `matrix_multiply` | Tier A | **226.275** | 310.176 | 293.487 | 251.044 | 2,074.611 | TIMEOUT | **1st** (1.11x vs Fortran, `-1.4%` vs `v0.6.0`) |
| `file_word_count` | Tier A | **391.866** | 493.849 | 812.987 | 558.461 | 4,693.006 | 4,386.673 | **1st** (1.26x vs C++, `-1.6%` vs `v0.6.0`) |
| `matrix_multiply_intrinsic` | Appendix | **143.124** | N/A | N/A | N/A | N/A | N/A | Built-in tiled AVX2/FMA kernel |
| `json_parse` | Tier B | **97.164** | 133.937 | 102.615 | 118.399 | 691.798 | 1,364.025 | **1st** (`+0.1%` vs `v0.6.0`) |
| `regex_dna` | Tier B | **109.656** | 3,979.138 | DNF | DNF | 135.100 | 676.663 | **1st** (1.23x vs V8 JS) |
| `nbody_ffi` | Tier B | **397.896** | N/A | N/A | N/A | N/A | N/A | Variadic `extern "C"` ABI check |

- `correctness_traps`: 4/4 clean (checked overflow + `E0706`, empty file, UTF-8 codepoints, `std::sort`).
- `v06_ergonomics`: `binary_trees_v06.fef9` (`146 -> 72` LOC, 2.03x shorter, zero `unsafe`, SHA-256 `9f316ed1c81cb3ce`, median `612.427 ms`); `correctness_traps_v06.fef9` (`110 -> 58` LOC, 1.90x shorter, median `12.921 ms`).
- Phase 4 Raspberry Pi 4 bare-metal: `kernel/hello_rpi4.fef9` compiles in `201.4 ms` to `hello_rpi4.elf` (`67,448` B, `EM_AARCH64`) and `kernel8.img` (`836` B); same source rejected on Windows (`exit=1`). Physical Pi 4B/Pi 400/CM4 silicon boot remains pending hardware (`kernel/PI4_HARDWARE_TEST.md`).
- Cross-platform `v0.7.0`: `x86_64-unknown-linux-gnu` live-executed on WSL2 Ubuntu (9/9 subsystem checks OK); `aarch64-unknown-linux-gnu` (`EM_AARCH64`) and `aarch64-apple-darwin` (`MH_MAGIC_64`) verified via IR ABI assertions + cross-compiled `.o` binary headers (execution pending native ARM64 Linux/macOS hardware).

### Non-Negotiable Engineering Gates
1. **Zero performance regressions:** Re-running `benchmark_unbiased/run_all.py` must match or beat `v0.5.0` medians on all Tier A and Tier B benchmarks.
2. **Bare-metal isolation stays green:** `fef9c build ..\kernel\hello_rpi4.fef9 --mode=bare --release --linker-script=..\kernel\rpi4_linker.ld --raw-bin=..\kernel\kernel8.img -o ..\kernel\hello_rpi4.elf` must continue to pass with zero OS or `std::` leaks (`E0501`).
3. **Zero manual lifetimes:** Explicit lifetime parameters (`<'a>`) stay permanently forbidden (`E0401`). Ergonomic safety must come from lexical/CFG inference, ownership, slices, and arenas.
4. **Test-backed completion:** Every work package ships with positive and negative integration tests in `fef9c/tests/integration_tests.rs`, builds cleanly with `cargo build --release` (0 warnings), and introduces zero panics on malformed input.
5. **Protected baselines:** Never modify the `FEF9_Complete_Backup` archive or frozen Phase 1 competitor implementations in `benchmark_unbiased\`.

---

## 2. Master Progress Checklist (25/25 Work Packages Done - `v0.6.0`, `v0.7.0`, `v0.8.0`, `v1.0.0`, `v1.1.0` Security & AI-Native Ecosystem Complete, `v1.2.1`)

*(Current compiler version: **`fef9c v1.2.1`** - adds AI-Native work packages `3.23`-`3.25` (zero-linker `fast_eval` + `check --with-lint`, explicit `// SAFETY:`/`// FFI:` boundary auditor `fef9c audit --strict`, 7-module `corpus/`, and 60-task `evals/` suite) on top of `v1.2.0` Pure-FEF9 Core Upgrade (`4.1`-`4.7`), `v1.2.1` borrow-checker adversarial soundness fixes (`0` `COMPILES-UNSOUND`), `v1.1.0` Security Fix Plan Phases 1-7, and `v1.0.1` audit hardening.)*

### Release `v0.6.0` - Tier 1 (Core Language) & Tier 2 (Safety + Compiler Hardening)
*(Priority 1: build these first.)*
- [x] **3.1** Missing Primitive Types (`f32`, `i128`, `u128`, native `&str` / slice fat pointers, `@` matrix operator dispatch, `layout.rs` bit-width integers & packed structs wired into codegen)
- [x] **3.2** Real Generics, Const Generics, Traits & End-to-End Monomorphization (wire `monomorph.rs` into `lib.rs`, `frontend.rs`, `typeck.rs`, `codegen.rs`)
- [x] **3.3** Tagged Unions (Algebraic Enums), Exhaustive `match`, `Option<T>`, `Result<T, E>`, and Real `?` Error Propagation
- [x] **3.4** Deterministic `Drop` (RAII), Closures, and Owned Core Collections (`String`, `Vec<T>`, `HashMap<K, V>`, `&[T]`/`&mut [T]` slices)
- [x] **3.5** True Module System, Namespaces, Visibility Enforcement, and Separate/Incremental Compilation (`.fef9i` interfaces + `.o` object cache)
- [x] **3.6** Complete Borrow Checker (`borrowck.rs`: dangling return `E0404`, static escape `E0405`, dynamic index aliasing `E0406`, partial field borrows, CFG-aware move/drop analysis)
- [x] **3.7** Real Runtime Heap & Uninitialized-Memory UB Verification (`--check-ub` shadow allocator/provenance runtime for heap UAF `E0701`, double-free, raw `alloc_bytes` OOB `E0702`, uninit reads `E0703`, aliasing `E0704`, zero cost in `--release`)
- [x] **3.8** Close Type-Checker, Reflection & Parser Gaps (`diag.rs` human renderer, parser multi-error recovery, zero panics in `codegen.rs`, `E0706` parsing in `test_runner.rs`, 5,000-input `fuzz_smoke.rs`, `has_std_import` bypass removed from `typeck.rs`, `@json` reflection wired into `codegen.rs`)
- [x] **3.9** `v0.6.0` Ergonomics & Benchmark Re-Verification Gate (rewrite benchmark idioms cleanly using `Vec<T>`/`String`/generics/slices, cut LOC 2x-3x while matching or beating `v0.5.0` timings)

### Release `v0.7.0` - Tier 3 (Concurrency, Async, OS Essentials, Networking & Cross-Platform)
- [x] **3.10** Concurrency & Async Runtime (`std::thread`, `std::sync` atomics/mutex/rwlock/channels, `Send`/`Sync` + `effects [concurrent]`, real stackless `async fn`/`.await` state-machine lowering)
- [x] **3.11** OS Essentials Standard Library (`std::time`, `std::fs::File` streaming I/O + dirs, `std::io` stdin/stdout/stderr, `std::env` args/vars, `std::process`, `std::rand` OS CSPRNG)
- [x] **3.12** Native Networking, TLS & Cryptography (`std::net` TCP/UDP/DNS, `std::crypto` SHA-256/HMAC/AEAD/Ed25519, `std::http` client/server; port `apps/weather_66434` off raw `wininet.dll` FFI)
- [x] **3.13** Linux & macOS Managed Targets + Physical Raspberry Pi 4 Validation (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin` in `driver.rs` + HAL shims, CI matrix, physical Pi 4B/Pi 400/CM4 boot checklist)

### Release `v0.8.0` - Tier 4 (IDE, Debugging & Package Manager)
- [x] **3.14** IDE Support: Language Server (`fef9c lsp` / `fef9-lsp`) & VS Code Extension (`ide/vscode-fef9/` with TextMate grammar, diagnostics, hover, autocomplete, go-to-definition, find references, format-on-save)
- [x] **3.15** Full DWARF v5 & Windows CodeView PDB Debug Info (upgrade `debuginfo.rs` + `codegen.rs` for per-statement `!DILocation`, `!DICompositeType`, `#dbg_declare`, verified in WinDbg/LLDB/GDB)
- [x] **3.16** Package Manager & Build System (`fef9c init|add|remove|update|build|test`, `fef9.toml` deps/workspaces, semver solver, local/git/registry packages, SHA-256 `fef9.lock.json`, per-dependency effect ceilings)

### Release `v1.0.0` - Stage-2 Self-Hosting & Formal Specification
- [x] **3.17** Stage-2 Self-Hosted Compiler (`compiler/` written 100% in FEF9, triple-stage bootstrap `Stage-0 -> Stage-1 -> Stage-2 -> Stage-3` with bit-identical LLVM IR verification)
- [x] **3.18** Formal Language Specification (`spec/FEF9_SPEC_1.0.md`) & Conformance Test Suite (`tests/conformance/`)
- [x] **3.19** `v1.0.0` Release Sign-Off & GitHub Launch Package (`Prime TIme/`; ForgeOS intentionally paused until later)

### Release `v1.1.0` - Post-`v1.0.0` AI-Native Ecosystem & Frontier Eval (After Established Goals `3.1`-`3.19`)
- [x] **3.20** Compressed, Prompt-Ready LLM Spec (`FEF9_LLM_SPEC.md` / `llms.txt`, roughly 2k-4k tokens, pairing EBNF grammar with 10-15 canonical patterns for ownership/borrowing, error handling, array math, module imports, and FFI)
- [x] **3.21** Machine-Readable Compiler Diagnostics with Fix Hints (`fef9c check --format=json` returning stable error codes, line/column spans, and one concrete suggested patch per error for single-turn agent self-repair)
- [x] **3.22** One Canonical Way to Do Things (enforce a single idiomatic style through `fef9c fmt` and `fef9c lint` to maximize token predictability and reduce subtle bugs)
- [x] **3.23** One-Command, Sandbox-Friendly Toolchain (self-contained `fef9c check --with-lint --strict` / `fef9c test --fast --check-ub` via zero-linker `FastAstInterpreter` in `fef9c/src/fast_eval.rs`)
- [x] **3.24** Explicit Boundary Contracts (`fef9c audit --strict --format=json`, `E0904`/`E0905`, `.f9` module resolution, `spec/BOUNDARY_CONTRACTS.md`, audited security and bare-metal modules)
- [x] **3.25** Public Idiomatic Corpus + Mini Eval Suite on GitHub (`corpus/` 7 reference modules + `evals/` 60-task offline reproducible eval harness with `pass@1`, 1-turn repair rate, and `tiktoken` BPE counts)

### Release `v2.0.0` - Pure-FEF9 Core Upgrade (De-Rust & Native FEF9 Ecosystem)
*(Non-Negotiable Core Upgrade Law: (1) Faster & more lightweight than `v1.1.0` and the Python/Rust tools replaced; (2) Faster & better for AI/LLMs with compact `--format=json`, minimal boilerplate, and canonical style; (3) Zero security regression across all `E04xx`/`E05xx`/`E07xx`/`E09xx`/`E10xx`, `--check-ub`, portable `x86-64` + runtime CPUID dispatch, and Phase 1-7 + `v1.0.1` audit invariants.)*
- [x] **4.1** Extract embedded FEF9-in-Rust runtime code (`fef9c/src/reflection.rs` `@json` helpers) into real pure-FEF9 stdlib (`fef9c/std/json_derive.fef9`): shrank `reflection.rs` `831 -> 237` lines (`-594` lines), `fef9c check` + `lint --strict` `0` findings, `json_derive`/`phase1`/`phase4` green
- [x] **4.2** Upgrade Stage-2 pure-FEF9 compiler (`compiler/ast.fef9`, `compiler/main.fef9`, `compiler/driver.fef9`) to `v1.1.0-selfhost` with portable `-march=x86-64` default, `--target-cpu=<CPU>`, and cross-platform LLVM tool discovery (triple-bootstrap SHA-256 fixed point + `54/54` Stage-0 / `24/24` Stage-2 green)
- [x] **4.3** Standalone Pure-FEF9 Tool #1: `tools/fef9_conformance.fef9` (native conformance runner replacing Python `run_conformance.py`, zero `unsafe`, zero `extern "C"`, `lint --strict` `0` findings, `--format=json`, `209,408` B exe, `54/54` passed in `3,844 ms` JSON / `4,319.2 ms` human vs `4,606.1 ms` Python)
- [x] **4.4** Standalone Pure-FEF9 Tools #2-#4: built zero-`unsafe`, zero-`extern "C"`, strict-lint clean `tools/fef9_fmt_lint.fef9` (`170,496` B, `L0101`-`L0108` + idempotent `fmt`), `tools/fef9_pkg.fef9` (`170,496` B, FIPS 180-4 SHA-256 `init`/`lock`/`verify`/`audit` + `E1003`/`E1004`/`E0501`/`E0502`), and `tools/fef9_lsp.fef9` (`135,680` B, framed JSON-RPC 2.0 `initialize`/`didOpen`/`didChange`/`publishDiagnostics`/`hover`/`definition`/`completion`/`shutdown`/`exit`)
- [ ] **4.5** Native `.fef9` Test Suites & Stage-2 Full Parity (IN PROGRESS: Stage-2 conformance expanded **`24/24` -> `37/37`** with `E0101`-`E0103`, `E0305`/`E0307`/`E0316`, `E0404`-`E0407`, `E0601`/`E0602` runtime contracts, `E1005` `mod`, plus `v1.0.1` effect/unsafe parity; added 3 zero-`unsafe` native suites under `tests/native/`; remaining 17 deep-feature items: 4 lint rules + 13 generics/traits/enums/`?`/async/Drop/shadow-heap)
- [x] **4.6** Modernize `compiler/` to Safe Encapsulated `v1.1.0` FEF9 (consolidated all low-level memory & symbol-table access inside `compiler/ast.fef9`; **`0` `unsafe { }` blocks** across all 8 compiler passes `borrowck`, `effects`, `ffi_audit`, `typeck`, `lexer`, `modules`, `parser`, `codegen`; fixed duplicate `mod` loop in `modules.fef9`; Stage-2 == Stage-3 SHA-256 fixed point + `54/54` Stage-0 / `37/37` Stage-2 green)
- [ ] **4.7** Pure-FEF9 Primary Repo Layout, CI Triple-Bootstrap Gate & Self-Hosted `v2.0.0` Release (DONE: promoted `fef9c/std/` -> top-level `std/` with 21 `.fef9` modules, updated `frontend.rs`/`reflection.rs`/`llms.txt`, created `.github/workflows/ci.yml` with triple-bootstrap SHA-256 gate + `.github/workflows/release.yml` bundling `fef9c_stage2` and all 4 pure-FEF9 tools; PENDING: archiving Rust `fef9c/` to `bootstrap-stage0/` once final 17 Stage-2 deep-feature tests reach `54/54`)

---

## 3. Dependency & Build Order

```text
v0.6.0 (Tier 1 + Tier 2)
  3.8 (Spans + Parser Recovery)  <-- foundation for all diagnostics below
    |
    v
  3.1 (f32, i128/u128, slices, @, layout.rs)
    |
    v
  3.2 (Generics, Const Generics, Traits, Monomorphizer)
    |
    v
  3.3 (Tagged Unions, Match Exhaustiveness, Option, Result, ?)
    |
    v
  3.4 (Drop/RAII, Closures, String, Vec<T>, HashMap<K, V>)
    |
    +--> 3.5 (True Modules, Visibility, Incremental .o Cache)
    +--> 3.6 (Complete Borrow Checker + CFG Move/Drop Analysis)
    +--> 3.7 (Runtime Heap & Uninit UB Verifier for --check-ub)
    |
    v
  3.9 (v0.6.0 Ergonomics & Benchmark Re-Verification Gate)
    |
    +--------------------------------------+
    v                                      v
v0.7.0 (Tier 3)                        v0.8.0 (Tier 4)
  3.10 (Concurrency & Async)             3.14 (LSP + VS Code Extension)
  3.11 (OS Essentials stdlib)            3.15 (Full DWARF/CodeView Debug Info)
  3.12 (Net, TLS, Crypto, HTTP)          3.16 (Package Manager & Workspaces)
  3.13 (Linux/macOS + Physical Pi 4)       |
    |                                      |
    +------------------+-------------------+
                       v
v1.0.0 (Self-Hosting & Spec)
  3.17 (Stage-2 Self-Hosted Compiler Bootstrap)
  3.18 (Formal Spec + Conformance Suite)
  3.19 (v1.0.0 Sign-Off -> Start ForgeOS in FEF9)
    |
    v
v1.1.0 (Post-v1.0.0 AI-Native Ecosystem & Frontier Eval)
  3.20 (Compressed 2k-4k Token LLM Spec / llms.txt)
  3.21 (fef9c check --format=json + Single Fix Patch)
  3.22 (One Canonical Style via fmt + lint)
  3.23 (Fast Sandbox Toolchain without Full LLVM Link)
  3.24 (Explicit unsafe / Raw Ptr / FFI Boundary Contracts)
  3.25 (Public Corpus + 50-100 Task Frontier Model Eval)
    |
    v
v2.0.0 (Pure-FEF9 Core Upgrade: Faster, AI-Native, Zero Security Regression)
  4.1 (Extract std/json_derive.fef9 from reflection.rs)
  4.2 (Stage-2 v1.1.0 Portable Baseline & --target-cpu)
  4.3 (Native Pure-FEF9 Conformance Runner tools/fef9_conformance.fef9)
  4.4 (Pure-FEF9 fmt/lint, pkg, lsp Tools)
  4.5 (Native .fef9 Tests & Stage-2 54/54 Parity)
  4.6 (Modernize compiler/ to Safe v1.1.0 Idioms)
  4.7 (Top-Level std/, CI Triple-Bootstrap & Archive Stage-0)
```

Why this order matters:
- `Vec<T>`, `HashMap<K, V>`, `Option<T>`, and `Result<T, E>` cannot exist cleanly without real generics (`3.2`), tagged unions (`3.3`), and deterministic `Drop` (`3.4`).
- Source spans (`3.8`) should land early so every new error in `3.1`-`3.7` reports exact `file:line:col` locations immediately, which `lsp` (`3.14`) and `debuginfo` (`3.15`) both consume.
- `std::fs`, `std::net`, `std::thread`, LSP, package management, and Stage-2 self-hosting all depend on `v0.6.0` being rock solid first.

---

## 4. Detailed Work Package Specifications

### Release `v0.6.0` - Tier 1 (Core Language) & Tier 2 (Safety + Compiler Hardening)

#### 3.1 Missing Primitive Types, Slices, `@` Matrix Dispatch & `layout.rs` Wiring
- **Problem Today (`v0.5.0`):**
  - `fef9c/src/lib.rs` (`TypeExpr`) has `i8..i64`, `u8..u64`, `usize`, `isize`, `f64`, `bool`, `void`, `ptr`, `Array`, `Matrix`, `Generic`, and `Named`, but lacks `f32`, `i128`, `u128`, and fat-pointer slices (`&[T]`, `&mut [T]`, `&str`).
  - `fef9c/src/codegen.rs` lines `581`, `1366`, and `1399` lower the matrix operator `"*" | "@"` identically to scalar `wrapping_mul`, `fmul`, or `mul`.
  - `fef9c/src/layout.rs` implements `u1..u127`/`i1..i127` packed layout computation and getters, but is not wired into `codegen.rs`.
- **Design & Implementation Plan:**
  - `lib.rs`: Add `TypeExpr::F32`, `TypeExpr::I128`, `TypeExpr::U128`, `TypeExpr::BitInt { bits: u16, signed: bool }`, `TypeExpr::Str` (`{ ptr, i64 }` fat pointer), and `TypeExpr::Slice { elem: Box<TypeExpr>, is_mut: bool }` (`{ ptr, i64 }`). Update `is_float`, `is_int`, `int_bits`, `to_llvm` (`float`, `i128`, `{ ptr, i64 }`), and `to_fef9`.
  - `frontend.rs`: Parse `f32`, `i128`, `u128`, `u1..u127`/`i1..i127` in `@packed` structs, `&[T]`/`&mut [T]`/`&str`, float literals with `f32` suffix (`1.0f32`), slice literals/slicing syntax (`arr[lo..hi]`), and `.len` / `.ptr` field projections on slices.
  - `typeck.rs`: Add explicit `f32`/`f64` conversion rules (no silent precision loss), `i128`/`u128` arithmetic checking, slice bounds/element-type rules, and type-check `A @ B` dimension compatibility (`[M, K] @ [K, N] -> [M, N]`, emitting `E0310` on shape mismatch).
  - `codegen.rs`:
    - Emit LLVM `float` instructions (`fadd`/`fmul`/`fdiv`/`fcmp`) plus `f32` math intrinsics (`sqrt_f32`, `fma_f32`, etc.).
    - Emit LLVM `i128` arithmetic and casts (link `__multi3`/`__divti3` or inline LLVM intrinsics where needed on Win64).
    - Lower `@` on `TypeExpr::Matrix` via `tensor_pass.rs` / `@__fef9_matmul_f64_simd` (respecting `col_major` flag) instead of scalar multiply; add `f32` tiled SIMD matmul kernel.
    - Lower slice indexing with automatic `--check-ub` bounds checks (`E0702`) against the runtime `len` field.
    - Wire `layout.rs` into `codegen.rs` for `@packed` and `@repr(C)` structs so bit-packed fields compile to shift/mask loads and stores matching `layout::compute_struct_layout`.
- **Pass/Fail Verification:**
  - Integration tests verify `f32` arithmetic/math precision, `i128`/`u128` arithmetic beyond `u64::MAX`, `&[T]`/`&str` slicing with OOB trap under `--check-ub`, `A @ B` matrix multiply returning exact expected cells (and rejecting mismatched dimensions with `E0310`), and `@packed` struct byte size + bitfield round-trip (e.g., 16-bit hardware register with `u3` + `u5` + `u8` = 2 bytes).
  - Bare-metal Pi 4 build stays green using `@packed` MMIO register structs.

#### 3.2 Real Generics, Const Generics, Traits & End-to-End Monomorphization
- **Problem Today (`v0.5.0`):**
  - `fef9c/src/monomorph.rs` is only a 33-line standalone string-replacement stub (`GenericTemplate` / `Monomorphizer`). It is never called from `frontend.rs`, `typeck.rs`, or `codegen.rs`.
  - Users cannot define `struct Vec<T>`, `struct Pair<A, B>`, `struct Matrix<T, const R: usize, const C: usize>`, `trait Display`, or `fn swap<T>(...)`.
- **Design & Implementation Plan:**
  - `lib.rs`: Add `GenericParam` (`Type { name, bounds: Vec<String> }` or `Const { name, ty: TypeExpr }`), `TraitDecl`, `TraitImplDecl` (`impl Trait for Type`), `TypeExpr::TypeParam(String)`, and add `generics: Vec<GenericParam>` + `where_clauses` to `StructDecl`, `EnumDecl`, `FnDecl`, and `ImplDecl`.
  - `frontend.rs`: Parse `<T, U: Trait, const N: usize>` on `struct`, `enum`, `fn`, `impl`, and turbofish/type args at call sites (`foo::<i64>(...)`, `Vec::<f64>::new()`). Handle nested `>>` cleanly without lexer ambiguity.
  - `typeck.rs`: Add constraint/trait-bound checking, Hindley-Milner-style local type-arg inference at generic call sites, and builtin core traits (`Copy`, `Clone`, `Drop`, `Eq`, `Ord`, `Hash`, `Debug`, `Display`, `Send`, `Sync`). Emit `E0311` (missing trait impl / unsatisfied bound) and `E0312` (wrong generic arity / inference failure).
  - `monomorph.rs`: Replace the text-template stub with a real **AST-level monomorphizer** that:
    - Takes a typed `Program`, collects all reachable instantiations starting from `main` / `pub` exports / `@test` / `#[export_c]` roots (dead-code eliminates unused generic instances).
    - Substitutes type and const params structurally across `StructDecl`, `EnumDecl`, `FnDecl`, `ImplDecl`, and `Expr`.
    - Produces deterministic mangled names (e.g., `Vec__f64`, `swap__i64`) and caches instantiated items to prevent duplicate emission and detect infinite recursive type instantiation (`E0313`, depth limit).
  - `codegen.rs`: Consume only the monomorphized concrete AST so codegen remains clean, fast, and zero-cost (zero boxing/vtables for static dispatch). Add optional `dyn Trait` fat-pointer vtables later only where explicitly requested.
- **Pass/Fail Verification:**
  - Compile and run generic `fn swap<T>`, `struct Pair<A, B>`, `struct FixedBuf<T, const N: usize>`, bounded `fn max<T: Ord>(a: T, b: T) -> T`, and nested `Pair<Vec<i64>, Option<f64>>`.
  - Negative tests fail cleanly with `E0311` (unsatisfied trait bound), `E0312` (arity mismatch), and `E0313` (infinite recursive generic instantiation).
  - Verify LLVM IR contains specialized zero-overhead functions with no runtime dispatch.

#### 3.3 Tagged Unions (Algebraic Enums), Exhaustive `match`, `Option<T>`, `Result<T, E>`, and Real `?`
- **Problem Today (`v0.5.0`):**
  - `EnumVariantDecl` in `lib.rs:209-219` holds only `name: String` and `value: Option<i64>` (C-style integer constants).
  - `Expr::Try` (`?`) is parsed in `frontend.rs:1499`, passed through in `typeck.rs:440`, and lowered as a no-op `self.emit_expr(inner)` in `codegen.rs:1508`.
- **Design & Implementation Plan:**
  - `lib.rs`: Extend `EnumVariantDecl` with `payload: VariantPayload` (`Unit`, `Tuple(Vec<TypeExpr>)`, `Struct(Vec<StructFieldDecl>)`). Add `Pattern` AST (`Wildcard`, `Binding { name, is_mut }`, `Literal`, `Variant { enum_name, variant, subpatterns }`, `Or`, `Range`, `Struct`). Upgrade `MatchArm` to use `Pattern` + optional `guard: Option<Expr>`.
  - `frontend.rs`: Parse payload enum variants (`Some(T)`, `Err(E)`, `Move { x: i64, y: i64 }`), nested `match` patterns, `if let` / `while let` sugar, and `match` as an expression returning a value.
  - `typeck.rs`:
    - Check `match` exhaustiveness (Maranget usefulness algorithm or structured coverage matrix); emit `E0314` for non-exhaustive `match` and `L0104` warning for unreachable arms.
    - Check `Expr::Try` (`?`): require operand to be `Option<T>` or `Result<T, E>`, require enclosing function to return compatible `Option<_>` or `Result<_, E2>` (with `E: Into<E2>` or exact match), and type `?` as `T`; emit `E0315` otherwise.
  - `codegen.rs`:
    - Lower tagged unions as `{ i8/i32 tag, [max_payload_bytes x i8] }` (with automatic **niche optimization** for `Option<&T>` / `Option<Box<T>>` later as an optimization pass, ensuring `size_of::<Option<&T>>() == 8`).
    - Lower `match` to LLVM `switch` on the tag plus typed payload projection with zero heap allocation.
    - Lower `expr?` to branch on the tag: early-return `Err(e)` / `None` (running active scope `Drop` hooks first!) or unwrap `Ok(v)` / `Some(v)`.
  - `fef9c/std/core.fef9` (prelude): Define `enum Option<T> { Some(T), None }` and `enum Result<T, E> { Ok(T), Err(E) }` with `.is_some()`, `.is_ok()`, `.unwrap()`, `.unwrap_or()`, `.expect()`, `.map()`, `.and_then()`. Available in `--mode=bare` too (zero heap/OS dependencies).
- **Pass/Fail Verification:**
  - Compile and run recursive AST/JSON enum tests (boxed or arena-backed), `Option<i64>`/`Result<i64, MyErr>` chains using `?`, `if let`, and value-returning `match`.
  - Negative tests fail with `E0314` on missing match arm and `E0315` on using `?` inside a function returning `i32`.
  - Confirm `Option<T>` and `Result<T, E>` compile cleanly under `--mode=bare`.

#### 3.4 Deterministic `Drop` (RAII), Closures, and Owned Core Collections
- **Problem Today (`v0.5.0`):**
  - No `Drop` trait or automatic scope-exit cleanup.
  - No closures/lambdas (needed for ergonomic `.map()`, `.filter()`, sorting comparators, thread spawning).
  - No owned `String`, `Vec<T>`, or `HashMap<K, V>`; users write manual `alloc_bytes`, `free_bytes`, pointer arithmetic, and open-coded hash tables.
- **Design & Implementation Plan:**
  - **Deterministic `Drop` (RAII):**
    - Add `trait Drop { fn drop(&mut self) effects [alloc] }` (or matching effect set).
    - Track initialized live owned locals and temporaries per lexical scope in `borrowck.rs` / `codegen.rs`.
    - Emit reverse-declaration-order drop calls on: normal block exit, `return`, `?` early return, `break`, `continue`, and conditional drop flags when a value is moved on only one branch of an `if`/`match`.
    - Guarantee moved-from values are never double-dropped.
  - **Closures:**
    - Parse `|x: i64, y: i64| -> i64 { x + y }` and short `|x| x + 1`.
    - Desugar to anonymous captured-environment structs + `Fn` / `FnMut` / `FnOnce` trait impls (zero heap allocation when passed to generic/inlined functions or callbacks).
  - **Owned Core Collections (`fef9c/std/collections.fef9`, `fef9c/std/string.fef9`):**
    - `Box<T>` (single heap allocation with `Drop`, enables recursive enums/trees).
    - `String` (UTF-8 guaranteed `{ ptr, len, cap }`, `Drop`, `push`, `push_str`, `as_str(&self) -> &str`, `chars`, `lines`, `split`, `trim`, `format` interpolation).
    - `Vec<T>` (`{ ptr, len, cap }`, `Drop`, `new`, `with_capacity`, `push`, `pop -> Option<T>`, `get -> Option<&T>`, `as_slice -> &[T]`, `sort`, `iter`, `clear`, `reserve`). Note: reuse arena-backed variant `ArenaVec<T>` for arena-scoped hot paths.
    - `HashMap<K: Eq + Hash, V>` (open-addressed SwissTable/Robin-Hood layout, `Drop`, `insert`, `get`, `contains_key`, `remove`, `len`, iteration).
    - `std::io::Writer` trait and ergonomic `println!` / `format!` helpers (zero variadic C `printf` required).
    - Keep `core` collections allocator-aware (`Vec::new_in(&mut arena)`) so bare-metal kernels can use them with a custom allocator.
- **Pass/Fail Verification:**
  - Leak test using a drop-counter struct confirms exact `init_count == drop_count` across normal return, early `return`, `?` propagation, `break`/`continue`, conditional moves, `Vec<String>` cleanup, and `HashMap<String, Vec<i64>>` cleanup.
  - Zero leaks reported under `--check-ub` shadow allocator (once `3.7` lands).
  - Benchmark check: `Vec<T>` push/index loop in `--release` compiles down to tight vectorized pointer loops within 2% of hand-written raw `ptr` code.

#### 3.5 True Module System, Namespaces, Visibility Enforcement & Separate/Incremental Compilation
- **Problem Today (`v0.5.0`):**
  - `frontend.rs` flattens `include` and `use std::...` into a single `Program` AST and `codegen.rs` re-emits one monolithic `.ll` file on every build.
  - No enforced private visibility (other modules can access non-`pub` functions/fields).
  - No namespace isolation (two modules defining `fn helper()` collide with `E0301`).
  - No cycle detection or `.o` object caching for fast rebuilds.
- **Design & Implementation Plan:**
  - **Real Module Graph (`fef9c/src/modules.rs`):**
    - Resolve `mod foo;` -> `foo.fef9` or `foo/mod.fef9`, `use pkg::sub::{a, b as c}`, `pub use` re-exports, and `super::`/`crate::` paths.
    - Build a directed module dependency graph; reject circular module/initialization dependencies cleanly with `E1001` (printing the exact cycle path).
    - Keep unique canonical symbol IDs (`mod_path::item_name`) so private helpers in different modules never collide.
  - **Visibility Enforcement (`typeck.rs`):**
    - Enforce `pub`, `pub(crate)`, and private (default) on structs, struct fields, enums, functions, methods, consts, and statics. Emit `E0316` when external modules access private items.
  - **Separate & Incremental Compilation (`driver.rs` + `build_cache/`):**
    - Emit compact **module interface files (`.fef9i`)** storing exported signatures, layouts, generics AST templates, trait impls, effect summaries, and SHA-256 content hashes.
    - Compile each concrete module to its own `.o` object file cached under `target/cache/<target>-<opt-flags>/`.
    - Only recompile modules whose source hash or imported `.fef9i` interface hash changed; link cached `.o` files with `ld.lld` / `clang` (keep `--lto=thin` option for `--release` cross-module inlining).
- **Pass/Fail Verification:**
  - Multi-module test project with two modules defining identically named private `fn helper()` compiles and runs cleanly.
  - Accessing a private field/function from another module fails with `E0316`; a cyclic import fails with `E1001`.
  - Editing 1 file in a 10-module project recompiles only that module + relinks (verified via `--verbose` build log and measurable incremental speedup).

#### 3.6 Complete Borrow Checker (`borrowck.rs`)
- **Problem Today (`v0.5.0`):**
  - `borrowck.rs` checks `E0401` (no `<'a>`), `E0402` (lexical overlapping loan conflicts), and `E0403` (use-after-move for owned structs).
  - Missing: returning dangling references to locals, escaping local borrows into `static` globals, aliasing dynamic slice/array indices (`&mut arr[i], &mut arr[j]`), partial/disjoint field borrows (`&mut s.a` and `&mut s.b`), and CFG-aware move/reinit tracking across `if`/`else`/`match`/loops.
- **Design & Implementation Plan:**
  - Upgrade `borrowck.rs` to build a lightweight per-function **control-flow graph (CFG) / MIR-lite** pass over statements, branches, and loops.
  - **Dangling return escape (`E0404`):** Reject returning `&local`, `&mut local`, slices over local stack arrays, or structs containing local borrows. Require explicit provenance/ownership transfer (`Box<T>`, `Vec<T>`, `String`, or returning from an input borrow parameter).
  - **Static/global escape (`E0405`):** Reject storing a local borrow into any `static` or outliving struct parameter.
  - **Dynamic index aliasing (`E0406`):** Reject simultaneous mutable borrows of `arr[i]` and `arr[j]` (or `&mut arr[i]` + `&arr[j]`) unless proven statically disjoint; guide users to safe `slice.split_at_mut(idx)` helper.
  - **Partial field borrows:** Represent loan places by field path (`s.a`, `s.b`) instead of whole-variable strings so disjoint mutable field borrows are allowed cleanly.
  - **CFG-aware move, reinit & loop checking (`E0407`):** Track move state per CFG edge (join points mark moved if moved on *any* path), detect moving out of a variable inside a loop without reinitializing it on every iteration, and emit exact drop-flag requirements consumed by `codegen.rs` (`3.4`).
  - Keep `E0401` (forbid `<'a>`) strictly enforced.
- **Pass/Fail Verification:**
  - Negative tests trigger `E0404` (dangling local return), `E0405` (static borrow escape), `E0406` (dynamic index double mutable borrow), and `E0407` (use-after-conditional-move / move in loop).
  - Positive tests pass for disjoint field borrows (`&mut p.x`, `&mut p.y`), `split_at_mut`, non-lexical borrow release before reassignment, and move + reinitialize inside a loop.

#### 3.7 Real Runtime Heap & Uninitialized-Memory UB Verification (`--check-ub`)
- **Problem Today (`v0.5.0`):**
  - Compiled `--check-ub` binaries trap null deref (`E0701`), stack array OOB (`E0702`), unaligned MMIO (`E0705`), and signed `i64` overflow (`E0706`).
  - However, `ub_verifier.rs` is still an offline Rust simulator: compiled binaries do **not** yet detect heap use-after-free, double-free, raw `alloc_bytes` buffer overruns, uninitialized reads (`E0703`), or runtime pointer aliasing (`E0704`). Also `test_runner.rs:43-54` does not yet parse `E0706` from runtime output.
- **Design & Implementation Plan:**
  - Extract a tiny, zero-dependency **runtime UB sanitizer library** (`fef9c/runtime/fef9_ubsan.rs` compiled as a staticlib `.a`/`.lib`, or emitted LLVM IR helper block linked ONLY when `--check-ub` is passed).
  - When `--check-ub` is enabled, route `alloc_bytes`/`alloc_uninit`/`free_bytes`/`Box`/`Vec`/`String` allocations through the shadow tracker:
    - Allocation table with `{ base, size, align, generation, alive, init_bitmap }`.
    - Quarantine freed blocks (delayed reuse + poison byte) to deterministically catch heap **use-after-free (`E0701`)** and **double-free (`E0701`)**.
    - Check every `ptr_read_*` / `ptr_write_*` and slice/offset access against allocation bounds -> **heap OOB (`E0702`)** (with provenance check so jumping from allocation A into adjacent allocation B is still caught!).
    - Track byte-level initialization bitmap for `alloc_uninit` and uninitialized stack slots -> **uninitialized read (`E0703`)**.
    - Track active exclusive borrow epochs on `&mut` / `pure fn` `noalias` parameters -> **aliasing violation (`E0704`)**.
    - Include `E0706` parsing in `test_runner.rs:43-54`.
  - Guarantee **zero runtime overhead and zero extra linked code** in normal and `--release` builds without `--check-ub`.
  - Support optional `--ub-mode=bare` minimal checks (null/bounds/align only) without requiring OS heap/stderr.
- **Pass/Fail Verification:**
  - Real compiled `.fef9` `@test` programs (not Rust simulator unit tests) are executed with `fef9c test --check-ub` and proven to trap with exact codes: heap UAF (`E0701`), double-free (`E0701`), `alloc_bytes(16)` read at offset `16` (`E0702`), `alloc_uninit(16)` read before write (`E0703`), overlapping `noalias` pointer args (`E0704`), unaligned MMIO (`E0705`), and `i64::MAX + 1` (`E0706`).
  - Confirm `--release` builds without `--check-ub` emit zero calls to `__fef9_ub_*` helpers and show 0% benchmark regression.

#### 3.8 Close Type-Checker, Reflection, Source Spans & Parser Recovery Gaps
- **Problem Today (`v0.5.0`):**
  - `typeck.rs:116, 206, 451, 508, 516` use `has_std_import` to let unknown calls/methods containing `__` or targeting unknown structs silently pass as `Ty::Unknown`.
  - `codegen.rs` has 12+ explicit `panic!()` / `.expect()` sites (`973, 986, 988, 990, 996, 1040, 1068, 1432, 1466, 1501, 1583, 1592, 1646, 1648`).
  - AST nodes do not carry exact `Span { file_id, line, col, len }`.
  - `reflection.rs` (`TypeRegistry` / `derive_json_serializer`) is standalone and not wired into `codegen.rs` for `@json` structs.
  - No automated parser/typeck/codegen fuzzing harness exists.
- **Design & Implementation Plan:**
  - **Source Spans & Diagnostic Renderer (`fef9c/src/diag.rs`):**
    - Add `Span { file_id: u32, start: u32, end: u32 }` to tokens, `Stmt`, `Expr`, and all top-level decls.
    - Render human-readable diagnostics with source snippet, caret underlines (`^^^`), error code, and suggested fix hint, plus `--message-format=json` carrying exact `file`, `line`, `col`, `end_line`, `end_col` (directly reused by LSP `3.14`).
  - **Remove `has_std_import` Bypass:**
    - Once real modules (`3.5`) and `std` declarations load properly into `typeck.rs`, delete `has_std_import` completely so every undefined function/method/struct is caught strictly with `E0302`/`E0303`/`E0306`.
  - **Wire `reflection.rs` (`@json` / `type_info<T>()`):**
    - Hook `StructDecl::is_json` into `typeck.rs` and `codegen.rs` to generate real FEF9/LLVM `to_json(&self) -> String` and `from_json(&str) -> Result<Self, JsonError>` implementations (with proper JSON string escaping) plus compile-time `type_info<T>()` metadata.
  - **Multi-Error Recovery & Zero Panics:**
    - Add synchronization tokens (`fn`, `struct`, `enum`, `impl`, `}`, newline) in `frontend.rs` so one syntax error does not stop checking the rest of the file.
    - Convert all `panic!()` / `.expect()` sites in `codegen.rs` into structured internal compiler error (`ICE`) returns or typed upstream errors caught before codegen runs.
  - **Fuzzing & Property Test Suite (`fef9c/tests/fuzz_smoke.rs`):**
    - Add deterministic mutation/grammar fuzzer (plus optional `cargo-fuzz` target) feeding thousands of malformed `.fef9` inputs through `lex -> parse -> typeck -> borrowck -> effects -> ffi_audit -> codegen`, asserting zero panics and bounded runtime/memory.
- **Pass/Fail Verification:**
  - `grep` confirms zero `has_std_import` in `typeck.rs` and zero raw `panic!(`/`.expect(` triggered by invalid user `.fef9` code in `codegen.rs`.
  - Calling `MyStruct::to_json` / `MyStruct::from_json` on an `@json` struct round-trips cleanly including escaped quotes and UTF-8.
  - Multi-error test file with 3 independent errors reports all 3 with exact `line:col` spans in one invocation.
  - Fuzz smoke test runs 5,000+ mutated inputs with 0 crashes/panics.

#### 3.9 `v0.6.0` Ergonomics & Benchmark Re-Verification Gate
- **Goal:** Prove that `v0.6.0`'s safe, high-level features (`Vec<T>`, `String`, `Option`/`Result`, `?`, `Drop`, generics, slices, modules) eliminate the `v0.4.0`/`v0.5.0` boilerplate **without sacrificing speed**.
- **Plan:**
  - Add clean idiomatic `v0.6.0` benchmark variants (separate from raw-ptr baselines if keeping both for transparency) for `binary_trees` (using `Box<Node>` vs `arena`), `file_word_count` (using `HashMap<String, i64>` and `std::fs`), `json_parse` (using `Result` + `String` slices), and `correctness_traps` (using `std::utf8` + `Vec::sort`).
  - Re-run `benchmark_unbiased/run_all.py` (3 warmups, 15 timed interleaved rounds) without altering frozen competitor files.
  - Verify `v0.6.0` cuts LOC by 2x-3x on data-structure/IO tasks while preserving top-tier performance and keeping all 31+ existing + new `v0.6.0` integration tests and RPi4 bare-metal build green.
- **Pass/Fail Verification:**
  - Updated benchmark table recorded with exact medians, mins, stddevs, LOC, and zero regressions > 3% vs `v0.5.0`.
  - Tag milestone `fef9c v0.6.0` in `Cargo.toml` and `devloment.md`.

---

### Release `v0.7.0` - Tier 3 (Concurrency, Async, OS Essentials, Networking & Cross-Platform)

#### 3.10 Concurrency & Async Runtime
- **Problem Today (`v0.5.0`):** No threads, atomics, mutexes, channels, or multi-core execution. `FnDecl::is_async` is parsed, and `Expr::Await` is a no-op passthrough (`codegen.rs:1508`).
- **Design & Implementation Plan:**
  - **Atomics & Sync Primitives (`std::sync`):** Expose LLVM atomic load/store/rmw/cmpxchg (`Ordering::{Relaxed, Acquire, Release, AcqRel, SeqCst}`), `AtomicI64`/`AtomicBool`/`AtomicPtr<T>`, OS-backed `Mutex<T>` (SRWLock on Windows, `pthread_mutex` on Linux/macOS), `RwLock<T>`, `Condvar`, `Arc<T>`, and bounded/unbounded MPSC `channel<T>()`.
  - **OS Threads (`std::thread`):** `thread::spawn<F: FnOnce() -> T + Send, T: Send>(f: F) -> JoinHandle<T>`, `yield_now`, `sleep`, scoped threads (`thread::scope`) allowing safe borrows without `Arc`.
  - **Effect & Data-Race Safety:** Add `effects [concurrent]`. Enforce `Send`/`Sync` trait bounds at thread/channel boundaries (`E0505`), preventing unsynchronized mutable aliasing across threads at compile time.
  - **Real Stackless `async fn` / `.await`:** Lower `async fn f(...) -> T` into a compiler-generated state-machine enum implementing `trait Future { type Output = T; fn poll(&mut self, cx: &mut Context) -> Poll<T> }` plus a lightweight multi-threaded work-stealing executor in `std::async` (zero runtime cost for sync code; `Future` trait works in `--mode=bare` for interrupt-driven kernels).
- **Pass/Fail Verification:**
  - Multi-threaded producer/consumer channel test, `Mutex<i64>` contention test across 6 threads matching exact sum, and parallel matrix/mandelbrot scaling proof (>3x speedup on 6 cores).
  - Negative test fails with `E0505` when trying to move a non-`Send` raw pointer wrapper across `thread::spawn`.
  - Async timer + channel test suspends and resumes correctly across multiple `.await` points with zero data races under `--check-ub`.

#### 3.11 OS Essentials Standard Library
- **Problem Today (`v0.5.0`):** Only basic `file_size`, `file_read_all`, `file_write_all` exist; `read_cntpct` returns `0` on x86_64 Windows (`codegen.rs:1987`). No streaming files, dirs, stdin/stderr, env vars, CLI args, process spawning, or OS randomness.
- **Design & Implementation Plan:**
  - Define clean platform HAL trait/shim (`fef9c/runtime/pal/{windows,posix}.c` or pure FEF9 per-target `std/sys/*.fef9`) with zero leakage into `--mode=bare`.
  - **`std::time`:** `Instant::now()` (QPC on Windows, `clock_gettime(CLOCK_MONOTONIC)` on POSIX), `Duration`, `SystemTime::now()`, `sleep(dur)`.
  - **`std::fs`:** Streaming `File` (`open`, `create`, `read`, `write`, `seek`, `flush`, automatic `Drop` close), `BufReader`/`BufWriter`, `exists`, `metadata`, `remove_file`, `create_dir_all`, `read_dir` iterator, `Path`/`PathBuf`.
  - **`std::io`:** `stdin()`, `stdout()`, `stderr()`, `Read`/`Write`/`BufRead` traits, line reading.
  - **`std::env`:** `args() -> Vec<String>`, `var(&str) -> Option<String>`, `set_var`, `current_dir`, `temp_dir`.
  - **`std::process`:** `Command::new(prog).args(...).spawn()`, `.output() -> Result<Output, IoError>`, `exit(code)`.
  - **`std::rand`:** OS CSPRNG (`BCryptGenRandom` on Windows, `getrandom`/`/dev/urandom` on Linux/macOS).
- **Pass/Fail Verification:**
  - Cross-module integration test exercises monotonic `Instant::elapsed() > 0`, streaming read/write/seek on a 10 MB temp file, directory listing, `env::args()`, child `Command` stdout capture, and CSPRNG entropy check.
  - All new OS APIs declare proper effects (`[io]`, `[env]`, `[proc]`, `[rand]`) and are rejected cleanly under `--mode=bare` (`E0501`).

#### 3.12 Native Networking, TLS & Cryptography
- **Problem Today (`v0.5.0`):** Zero native sockets, DNS, TLS, or HTTP; `apps/weather_66434` calls raw `wininet.dll` via Win32 FFI.
- **Design & Implementation Plan:**
  - **`std::net`:** `IpAddr` (`V4`, `V6`), `SocketAddr`, `dns::resolve`, `TcpStream`, `TcpListener`, `UdpSocket`, timeouts, non-blocking mode, and async variants integrating with `std::async`. Backed by Winsock2 on Windows and POSIX sockets on Linux/macOS.
  - **`std::crypto`:** Pure-FEF9 audited implementations (with hardware AES/SHA intrinsics where available) of SHA-256, SHA-512, HMAC, HKDF, ChaCha20-Poly1305, AES-GCM, X25519, and Ed25519 (usable in both hosted apps and ForgeOS bare-metal kernel!).
  - **`std::tls`:** TLS 1.3 client/server binding over a clean verified backend (platform SChannel/OpenSSL shim optional feature flag, or pure-FEF9 TLS 1.3 state machine reusing `std::crypto`).
  - **`std::http`:** HTTP/1.1 client and lightweight server built cleanly on `std::net` + `std::tls`.
  - **Dogfooding Milestone:** Port `apps/weather_66434/main.fef9` to use pure `std::http` + `@json` struct decoding with zero raw `wininet.dll` FFI.
- **Pass/Fail Verification:**
  - Loopback TCP echo server/client test, UDP ping-pong test, RFC test-vector verification for SHA-256 / ChaCha20-Poly1305 / Ed25519, and local HTTP/1.1 GET/POST integration test.
  - `weather_66434` builds and fetches live/mock JSON without any raw Win32 HTTP FFI.

#### 3.13 Linux & macOS Managed Targets + Physical Raspberry Pi 4 Validation
- **Problem Today (`v0.5.0`):** `driver.rs:61` specializes managed builds only for `target_triple.contains("windows")`; Linux and macOS managed paths are untested. `kernel8.img` boots in QEMU `raspi4b` but is unverified on physical Pi 4 hardware.
- **Design & Implementation Plan:**
  - `driver.rs`: Add tested linker/ABI/flag handling for `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, and `aarch64-apple-darwin` (ELF/Mach-O entry points, PIE/pic, `-lpthread -lm -ldl`, sysroot detection).
  - `codegen.rs`: Select System V AMD64 / AAPCS64 calling conventions automatically from `target_triple` (`c_abi.rs` alignment/struct-passing rules matching C).
  - Set up automated CI matrix (GitHub Actions or local Docker/WSL Linux verification) running `cargo test`, `fef9c test --check-ub`, and cross-target compile checks on all 3 desktop OSes plus `--mode=bare` AArch64.
  - Physical Raspberry Pi 4 verification checklist (`kernel/PI4_HARDWARE_TEST.md`): SD card FAT32 layout (`config.txt`, `start4.elf`, `fixup4.dat`, `kernel8.img`), UART serial log capture at 115200 baud, testing on Pi 4B (1/2/4/8 GB), Pi 400, and CM4 (marking each variant tested only after real hardware confirmation).
- **Pass/Fail Verification:**
  - Hello World, `Vec`/`HashMap`, `std::fs`, `std::thread`, and `std::net` integration tests compile and pass natively on Windows x64, Linux x64/ARM64, and macOS ARM64 (or recorded honestly as pending hardware for macOS/Pi 4 silicon).

---

### Release `v0.8.0` - Tier 4 (IDE, Debugging & Package Manager)

#### 3.14 IDE Support: Language Server (`fef9c lsp`) & VS Code Extension
- **Problem Today (`v0.5.0`):** Only a static browser prototype (`ide/fef9_ide.html`) exists. No LSP server or editor integration provides live type/effect/borrow squiggles, hover, autocomplete, or go-to-definition.
- **Design & Implementation Plan:**
  - **Language Server (`fef9c/src/lsp.rs`, invoked via `fef9c lsp`):**
    - Implement LSP over stdio (JSON-RPC 2.0) backed by an incremental in-memory workspace AST/typeck cache consuming `diag.rs` spans (`3.8`) and `modules.rs` (`3.5`).
    - Capabilities: `textDocument/didOpen|didChange|didSave` live diagnostics (syntax, types, effects, borrows, FFI audits, lints), `hover` (inferred type + effect set + doc comment), `completion` (keywords, local vars, struct fields, methods, `std::` modules), `definition` (jump-to-def across files), `references`, `rename`, `documentSymbol`, `semanticTokens`, and `formatting` (reusing `fmt_lint.rs`).
    - Include `--effect-inlay-hints` showing inferred effects inline on functions.
  - **VS Code Extension (`ide/vscode-fef9/`):**
    - TextMate syntax grammar (`.tmLanguage.json`) covering `v0.6+` keywords, generics, effects, `@json`/`@packed`/`@test`, raw/UTF-8 strings, and comments.
    - Language configuration (bracket pairs, auto-indent, comments), LSP client launcher, build/test task templates, and problem matchers.
- **Pass/Fail Verification:**
  - Automated JSON-RPC harness sends `initialize`, `didOpen`, `didChange`, `hover`, `completion`, `definition`, and `formatting` requests and asserts exact spans, inferred types, and zero crashes on half-typed files.
  - Manual/smoke load in VS Code shows live red squiggles on effect/borrow violations, jump-to-definition across two modules, and format-on-save.

#### 3.15 Full DWARF v5 & Windows CodeView PDB Debug Info
- **Problem Today (`v0.5.0`):** `fef9c/src/debuginfo.rs` (47 lines) emits only a minimal trailer (`!DICompileUnit`, `!DISubprogram`, `i64` only, producer string still says `fef9c 0.1.0`), without per-instruction `!DILocation`, composite struct/enum types, or `#dbg_declare` emitted inside `codegen.rs`.
- **Design & Implementation Plan:**
  - Update producer metadata dynamically to `env!("CARGO_PKG_VERSION")`.
  - Add `!DIBasicType` for all primitives (`i8..i128`, `u8..u128`, `f32`, `f64`, `bool`, `ptr`), `!DICompositeType` for structs/packed structs/tagged-union enums/arrays, `!DIDerivedType` for pointers/references/slices, and proper `!DISubroutineType` signatures.
  - Wire `DebugInfoBuilder` into `codegen.rs` using AST `Span`s (`3.8`): attach `!dbg !N` to every emitted LLVM instruction, emit `#dbg_declare` / `llvm.dbg.declare` for every function parameter and local `let` binding, and emit nested `!DILexicalBlock` scopes so shadowed variables resolve properly.
  - Fix CodeView emission flags on Windows MSVC (`-g -gcodeview` producing real `.pdb`) and DWARF v5 on Linux/macOS/bare-metal AArch64.
- **Pass/Fail Verification:**
  - Compile a multi-function program with structs, enums, and loops using `fef9c build -g`.
  - Verify breakpoints hit on exact source lines, stack traces show real FEF9 function names and line numbers, and local variables print exact values in WinDbg/CDB (Windows) and LLDB/GDB (Linux/QEMU Pi 4).

#### 3.16 Package Manager & Build System
- **Problem Today (`v0.5.0`):** `fef9.toml` supports basic effect ceilings and `fef9.lock.json` stores SHA-256 digests for `--locked` FFI verification, but there is no dependency solver, workspace manager, or package fetching/publishing workflow.
- **Design & Implementation Plan:**
  - Expand `fef9.toml` schema: `[package]`, `[dependencies]` (path, git+rev, registry version), `[dev-dependencies]`, `[workspace]`, `[features]`, `[effects]` (global and per-dependency effect ceilings!), and `[profile.release]` / `[target.<triple>]`.
  - Add `fef9c/src/pkg.rs` with subcommands: `fef9c init`, `fef9c new`, `fef9c add`, `fef9c remove`, `fef9c update`, `fef9c fetch`, `fef9c build`, `fef9c run`, `fef9c test`, `fef9c doc`, and `fef9c publish`.
  - Implement PubGrub-style semver resolver writing reproducible `fef9.lock.json` with SHA-256 digests for every package source and native FFI library.
  - **Signature FEF9 Feature - Supply-Chain Effect Sandboxing:** Enforce declared per-dependency `max_effects` (e.g., a JSON parsing dependency allowed only `[alloc, no_io, no_ffi, no_net]`) during compilation, emitting `E1002` if a dependency silently attempts forbidden I/O, network, or FFI.
  - Support offline vendored cache (`fef9c vendor`) and registry index protocol (static git/HTTP index compatible with self-hosting).
- **Pass/Fail Verification:**
  - End-to-end test creates a workspace with an app crate, a local library crate, and a versioned git/mock-registry crate; verifies `fef9c build --locked` succeeds, tampering with 1 byte fails with `E0903`/`E1003`, and adding `io` to a sandboxed `[alloc]`-only dependency fails with `E1002`.

---

### Release `v1.0.0` - Stage-2 Self-Hosting & Formal Specification

#### 3.17 Stage-2 Self-Hosted Compiler
- **Problem Today (`v0.5.0`):** `compiler/selfhost_front.fef9` is a Stage-1.5 pattern-matching prototype, not a full compiler capable of compiling itself.
- **Design & Implementation Plan:**
  - Rewrite the complete `fef9c` pipeline in pure, idiomatic FEF9 under `compiler/` using `v0.6.0`+ features (modules, generics, tagged unions, `Vec`, `String`, `HashMap`, `Result` + `?`, real borrow safety):
    - `compiler/lexer.fef9`, `parser.fef9`, `ast.fef9`, `modules.fef9`
    - `compiler/typeck.fef9`, `monomorph.fef9`, `borrowck.fef9`, `effects.fef9`, `ffi_audit.fef9`
    - `compiler/codegen.fef9`, `driver.fef9`, `main.fef9`
  - Execute full **triple-stage bootstrap**:
    1. Build **Stage-1** (`fef9c_stage1`) by compiling `compiler/` with Rust `fef9c` (**Stage-0**).
    2. Build **Stage-2** (`fef9c_stage2`) by compiling `compiler/` with `fef9c_stage1`.
    3. Build **Stage-3** (`fef9c_stage3`) by compiling `compiler/` with `fef9c_stage2`.
  - Verify **reproducible fixed point**: Stage-2 and Stage-3 emitted LLVM IR (and stripped deterministic binaries) are byte-for-byte SHA-256 identical.
- **Pass/Fail Verification:**
  - `fef9c_stage2` passes the entire FEF9 integration, conformance, and `--check-ub` test suites plus the bare-metal Pi 4 kernel build.
  - SHA-256(`stage2.ll`) == SHA-256(`stage3.ll`).

#### 3.18 Formal Language Specification & Conformance Suite
- **Problem Today (`v0.5.0`):** Documentation exists (`FEF9_DOCUMENTATION.md`, `FEF9_LLM_MANIFEST.md`, `devloment.md`), but there is no formal normative specification locking down edge-case semantics.
- **Design & Implementation Plan:**
  - Write `spec/FEF9_SPEC_1.0.md` defining:
    1. Lexical grammar & UTF-8 rules.
    2. Complete EBNF surface syntax.
    3. Type system, coercions, generics, trait resolution, and exhaustiveness rules.
    4. Effect algebra, effect polymorphism, `pure fn`, and `--mode=bare` guarantees.
    5. Ownership, move, `Drop` order, borrow checking, and zero-manual-lifetime soundness rules.
    6. Memory model, packed layout, atomics/concurrency ordering, C ABI interop, and UB contract (`E0701`-`E0706`).
    7. Module resolution, visibility, package lockfile, and stability/deprecation policy.
  - Build `tests/conformance/` mapping every numbered spec section to positive and negative `.fef9` conformance tests (runnable against both Stage-0 and Stage-2 compilers).
- **Pass/Fail Verification:**
  - 100% of conformance tests pass on both Stage-0 and Stage-2.
  - Every diagnostic code documented in the spec has at least one automated test triggering it.

#### 3.19 `v1.0.0` Release Sign-Off & ForgeOS Green-Light Audit
- **Plan:**
  - Full clean release build across supported desktop OS targets + bare-metal RPi4 `kernel8.img`.
  - Zero known `blatant_defect` issues, 24-hour fuzz campaign with zero panics, complete API docs generated by `fef9c doc`.
  - Final unbiased benchmark run in `benchmark_unbiased/` recorded in `devloment.md` and `RESULTS.md`.
  - Mark FEF9 `v1.0.0` **production-ready** and resume **ForgeOS** written 100% in FEF9.
- **Pass/Fail Verification:**
  - All 19 checkboxes (`3.1`-`3.19`) verified and checked with logged command output.

---

### Release `v1.1.0` - Post-`v1.0.0` AI-Native Ecosystem & Frontier Eval (After Established Goals `3.1`-`3.19`)

*(These six goals build on top of the established `v0.6.0`-`v1.0.0` compiler, LSP, debugger, package manager, and Stage-2 self-hosted baseline, sharpening FEF9 as the preferred programming language for AIs, agents, and LLMs.)*

#### 3.20 Compressed, Prompt-Ready LLM Spec (`FEF9_LLM_SPEC.md` / `llms.txt`)
- **Goal:** Provide a compact, prompt-ready specification fitting the entire FEF9 mental model into roughly 2k-4k tokens, evolving from the existing `FEF9_LLM_MANIFEST.md` and `spec/FEF9_SPEC_1.0.md` (`3.18`).
- **Design & Implementation Plan:**
  - Pair a minimal, unambiguous EBNF grammar with 10-15 canonical, compiler-verified patterns covering ownership/borrowing (zero manual lifetimes), `Option`/`Result`/`?` error handling, Fortran-style array/matrix math, module imports/visibility, and `unsafe`/FFI boundaries.
  - Publish both `FEF9_LLM_SPEC.md` and a root `llms.txt` index with automated token-budget checks (`2,000 <= tokens <= 4,000`) and compile/check verification of every code block.
- **Pass/Fail Verification:**
  - Token counter confirms `FEF9_LLM_SPEC.md` stays within 2k-4k tokens; CI compiles/checks 100% of embedded snippets cleanly with zero warnings.

#### 3.21 Machine-Readable Compiler Diagnostics with Fix Hints
- **Goal:** Add a `fef9c check --format=json` flag (alongside `--json`) returning stable diagnostic codes, exact line/column spans, and **one concrete suggested patch** per error so AI agents can self-repair in a single turn.
- **Design & Implementation Plan:**
  - Standardize a versioned JSON schema (`schema_version`, `ok`, `file`, `errors[]` with `code`, `stage`, `severity`, `message`, `span: { file, start, end, line, col }`, and `suggested_patch: { title, range, replacement, confidence }`).
  - Cover the highest-frequency agent mistakes first: missing `effects [...]` (`E0503`), missing `unsafe { ... }` (`E0901`), forbidden manual lifetimes (`E0401`), immutability/missing `mut` (`E0308`), non-exhaustive `match` (`E0314`), and invalid `?` (`E0315`).
- **Pass/Fail Verification:**
  - Automated repair test suite triggers each diagnostic class, parses `--format=json`, applies the single `suggested_patch` mechanically without human intervention, and asserts `fef9c check` exits `0` on the very next pass.

#### 3.22 One Canonical Way to Do Things
- **Goal:** Enforce a single idiomatic FEF9 style through `fef9c fmt` and `fef9c lint` (`fmt_lint.rs`) so token sequences stay predictable and subtle ambiguity bugs are eliminated.
- **Design & Implementation Plan:**
  - Expand `fmt_lint.rs` to enforce canonical formatting (indentation, spacing, import sorting, effect clause order, match arm layout) and strict lint rules rejecting redundant syntax, ambiguous constructs, and non-idiomatic patterns (`L0101`-`L0108`).
  - Offer `fef9c fmt --check` and `fef9c lint --strict` for CI and agent verification loops; ensure formatting is idempotent (`fmt(fmt(x)) == fmt(x)`).
- **Pass/Fail Verification:**
  - Formatting round-trip and idempotence tests pass across all `examples/`, `apps/`, `std/`, and `compiler/` files with zero behavioral diffs.

#### 3.23 One-Command, Sandbox-Friendly Toolchain
- **Goal:** Wrap type-checking, linting, and fast unit tests behind a self-contained `fef9c check` / `fef9c test` workflow so agents can verify code quickly without invoking a full LLVM link pass every time.
- **Design & Implementation Plan:**
  - Add a fast front-end/IR-free execution or verification path inside `fef9c check --with-lint` and `fef9c test --fast` (leveraging `comptime.rs` / AST evaluation for pure unit tests when possible, skipping `clang`/`ld.lld` link unless `--native` or `--release` is requested).
  - Keep memory/time limits predictable and require zero external network access so execution works cleanly inside restricted agent sandboxes.
- **Pass/Fail Verification:**
  - `fef9c check` and `fef9c test --fast` complete in sub-second wall time on typical single-module tasks without spawning an external linker process when running pure/frontend checks.

#### 3.24 Explicit Boundary Contracts
- **Goal:** Establish crystal-clear, mechanically enforced rules around `unsafe` blocks, raw pointers, and C/OS FFI, especially for bare-metal kernels and security modules such as `libfef9_sec_core.f9` and `fef9_recon.f9`.
- **Design & Implementation Plan:**
  - Build on `ffi_audit.rs` (`E0901`-`E0903`) and `ub_verifier.rs` (`E0701`-`E0706`) with required boundary metadata/comments for `extern "C"` declarations, audited capability summaries per module (e.g., `fef9c audit --json`), and explicit safe-wrapper contract guidelines for raw pointer slices, MMIO addresses, and security-sensitive routines.
  - Document and enforce clear separation between safe pure-FEF9 logic and auditable `unsafe` / `ffi` boundary shims in both `.fef9` and `.f9` module references.
- **Pass/Fail Verification:**
  - `fef9c audit --json` lists every `unsafe` block, raw pointer operation, and `extern "C"` import with exact `file:line:col` and required effects; security/bare-metal sample modules pass strict boundary checks with zero unaudited leaks.

#### 3.25 Public Idiomatic Corpus + Mini Eval Suite on GitHub
- **Goal:** Publish clean, idiomatic FEF9 reference applications paired with a 50-100 task benchmark to objectively measure frontier AI model coding performance after each compiler milestone.
- **Design & Implementation Plan:**
  - Curate a public repository layout containing idiomatic reference code (desktop app rewrites, security tools, networking/crypto utilities, and the ZIP 66434 weather app) verified under strict `fmt`/`lint`/`check`/`test --check-ub`.
  - Build an automated 50-100 task eval harness (`evals/`) spanning syntax, ownership, effects, generics, async, array math, bare-metal MMIO, security parsing, and single-turn diagnostic self-repair, recording pass@1, self-repair rate, token count, and latency per model after each milestone.
- **Pass/Fail Verification:**
  - Eval harness runs reproducibly offline/locally against candidate outputs, verifies exact correctness hashes + `check --format=json` + `--check-ub`, and generates a comparable JSON/Markdown scorecard across compiler releases.

---

## 5. Diagnostic Code Registry

*(Existing codes verified against `fef9c/src/*.rs` in `v0.5.0`; new codes proposed for `v0.6.0`-`v1.0.0` have zero collisions.)*

| Range | Stage | Existing (`v0.5.0`) | Planned Additions (`v0.6.0`-`v1.0.0`) |
| --- | --- | --- | --- |
| `E0301`-`E0319` | `typeck` | `E0301` duplicate fn, `E0302` undef var, `E0303` undef fn/method, `E0304` arg mismatch, `E0305` assign type mismatch, `E0306` undef struct/field/variant, `E0307` invalid index, `E0308` assign to immutable, `E0309` return type mismatch | `E0310` matrix `@` shape mismatch, `E0311` missing trait bound, `E0312` generic arity/inference error, `E0313` recursive generic instantiation limit, `E0314` non-exhaustive `match`, `E0315` invalid `?` usage, `E0316` private visibility violation |
| `E0401`-`E0407` | `borrowck` | `E0401` manual `<'a>` forbidden, `E0402` lexical borrow/alias conflict, `E0403` use-after-move | `E0404` dangling local return escape, `E0405` local borrow stored in `static`, `E0406` dynamic index aliasing, `E0407` CFG conditional move / move in loop |
| `E0501`-`E0505` | `effects` | `E0501` bare-mode forbidden `std::`/effect, `E0502` `fef9.toml` ceiling exceeded, `E0503` missing callee effect, `E0504` `pure fn` violation | `E0505` `Send`/`Sync` / missing `concurrent` effect |
| `E0601`-`E0602` | `contracts` | `E0601` precondition failed, `E0602` postcondition failed | (retain as-is) |
| `E0701`-`E0706` | `ub_verifier` / `--check-ub` | `E0701` null/dangling/UAF, `E0702` OOB, `E0703` uninit read (sim), `E0704` aliasing (sim), `E0705` unaligned MMIO, `E0706` signed `i64` overflow | Upgrade `E0701`/`E0702`/`E0703`/`E0704` to real runtime `--check-ub` shadow heap traps; add `E0706` parsing in `test_runner.rs` |
| `E0801`-`E0807` | `comptime` | `E0801` forbidden comptime effect, `E0802` step limit, `E0803` fn not found, `E0807` unsupported op | Extend evaluator for `f32`/`i128`/tagged enums |
| `E0901`-`E0903` | `ffi_audit` | `E0901` FFI/raw ptr outside `unsafe`, `E0902` missing `effects [ffi]`, `E0903` `fef9.lock.json` SHA-256 mismatch | (retain + apply to package native deps) |
| `E1001`-`E1005` | `modules` / `pkg` | (new) | `E1001` circular module/init dependency, `E1002` dependency exceeded `max_effects` sandbox, `E1003` package checksum/signature mismatch, `E1004` semver resolution conflict, `E1005` missing package/manifest error |
| `L0101`-`L0104` | `lint` | `L0101`-`L0103` existing style/safety lints | `L0104` unreachable `match` arm, `L0105` unused variable/import/mut |

---

## 6. Recommended Sprint Cadence for `v0.6.0` (First Milestone)

Build `v0.6.0` in four small vertical sprints so `cargo test`, the release binary, and bare-metal Pi 4 builds stay green at every step:

1. **Sprint 1 - Foundations (`3.8` spans/recovery + `3.1` primitives):**
   Add `Span`, `diag.rs`, panic removal in `codegen.rs`, `f32`/`i128`/`u128`, `&[T]`/`&str` slices, `@` matrix dispatch, and `layout.rs` wiring.
2. **Sprint 2 - Type Power (`3.2` generics/traits + `3.3` tagged unions/`?`):**
   Wire AST monomorphizer, trait bounds, algebraic enums, exhaustive `match`, `Option<T>`, `Result<T, E>`, and real `?` propagation.
3. **Sprint 3 - Ergonomics & Project Structure (`3.4` Drop/closures/collections + `3.5` modules + `3.8` `@json`):**
   Ship deterministic `Drop`, closures, `Box`/`String`/`Vec`/`HashMap`, remove `has_std_import` bypass, wire `@json`, and enable real multi-file namespaces + incremental `.o` caching.
4. **Sprint 4 - Safety Lock-In & Proof (`3.6` borrowck + `3.7` runtime `--check-ub` + `3.9` benchmark gate):**
   Finish `E0404`-`E0407`, link the zero-release-cost shadow heap/uninit runtime verifier, run the 5,000-input fuzz test, and pass the `benchmark_unbiased/run_all.py` re-verification gate.

Once `v0.6.0` is green, proceed cleanly to **`v0.7.0`** (`3.10`-`3.13`), **`v0.8.0`** (`3.14`-`3.16`), and **`v1.0.0`** (`3.17`-`3.19`).

### Release `v0.7.0` Sprint Cadence

1. **Sprint 5 (`3.10` Concurrency & Async Runtime):** LLVM hardware atomics, OS-backed `Mutex`/`RwLock`/`Channel`/`thread::spawn`/`JoinHandle`, `effects [concurrent]` + `Send`/`Sync` (`E0505`), `Poll<T>`/`YieldOnce`, and real stackless `async fn`/`.await` state-machine lowering (`async_lower.rs`).
2. **Sprint 6 (`3.11` OS Essentials Standard Library):** `std::time`, streaming `std::fs::File`, `std::io`, `std::env`, `std::process`, `std::rand` OS CSPRNG, and bare-metal exclusion (`E0501`).
3. **Sprint 7 (`3.12` Native Networking, TLS & Cryptography):** `std::net` (TCP/UDP/DNS), pure-FEF9 `std::crypto` (SHA-256/HMAC/AEAD/X25519/Ed25519), `std::http` client/server, and porting `apps/weather_66434` off raw `wininet.dll`.
### Release `v0.8.0` Sprint Cadence

1. **Sprint 9 (`3.14` IDE Support: `fef9c lsp` & VS Code Extension):** JSON-RPC 2.0 stdio Language Server (`fef9c/src/lsp.rs`), incremental diagnostics/hover/completion/definition/references/rename/documentSymbol/semanticTokens/formatting/inlayHint, VS Code extension (`ide/vscode-fef9/`), and automated JSON-RPC harness tests.
2. **Sprint 10 (`3.15` Full DWARF v5 & Windows CodeView PDB Debug Info):** Dynamic version producer, primitive/composite/pointer/subroutine debug types, per-statement `!DILocation`, `#dbg_declare`, nested `!DILexicalBlock`, and `-g -gcodeview` / DWARF v5 verification.
3. **Sprint 11 (`3.16` Package Manager & Build System + `v0.8.0` Gate):** Expanded `fef9.toml`, `fef9c/src/pkg.rs`, semver solver, workspaces, `fef9c init|new|add|remove|update|fetch|vendor|build|run|test|doc|publish`, per-dependency effect sandboxing (`E1002`), and `v0.8.0` release verification.

Once `v0.8.0` is green, proceed to **`v1.0.0`** (`3.17`-`3.19`), and after those established goals are complete, execute **`v1.1.0`** (`3.20`-`3.25`).

### Release `v1.0.0` Sprint Cadence (`19/25` complete - `v1.0.0` RELEASED, ForgeOS Paused)

1. **Sprint 12 (`3.17` Stage-2 Self-Hosted Compiler & Triple-Stage Bootstrap - COMPLETE):** Built 11 modular pure-FEF9 compiler modules under `compiler/` (`ast.fef9`, `lexer.fef9`, `modules.fef9`, `parser.fef9`, `typeck.fef9`, `borrowck.fef9`, `effects.fef9`, `ffi_audit.fef9`, `codegen.fef9`, `driver.fef9`, `main.fef9`), keeping `compiler/selfhost_front.fef9` intact. Fixed `TypeExpr::StrSlice` `@strlen` fallback in `fef9c/src/codegen.rs`. Verified triple-stage bootstrap (`Stage-0 -> Stage-1 -> Stage-2 -> Stage-3`) with bit-for-bit fixed point (`stage2.ll` == `stage3.ll`, `956,335` bytes, `SHA256=38C8A87F388DEE41629F1536D5C302CD883FE8C0880676B42DC3D2F1BAA600BD`), real demo compile+run, 8 diagnostic codes (`E0302`, `E0308`, `E0401`, `E0501`, `E0503`, `E0504`, `E0901`, `E0902`), `--check-ub` `E0702` trap, and Stage-2 bare-metal Raspberry Pi 4 build (`EM_AARCH64=183`, `_start` + `kernel_main`, non-empty `kernel8.img`). Full gate passed: `5,000/5,000` fuzz, `59/59` integration tests, 0 release warnings, `4/4` `fef9c test --check-ub`.
2. **Sprint 13 (`3.18` Formal Language Specification & Conformance Suite - COMPLETE):** Authored normative `spec/FEF9_SPEC_1.0.md` (Sections 1-7 + Diagnostic Code Registry + stability/self-hosting policy) and `tests/conformance/` (`sec1_lexical/` through `sec7_modules_pkg/`, 54 active cases + `run_conformance.py`). Fixed `async_lower.rs` explicit `Poll::<T>` type args and `monomorph.rs` idempotence on repeated `monomorphize_program` calls (caught by conformance testing). Verified `run_conformance.py` at **Stage-0 `54/54` passed (`0` failed)** and **Stage-2 `24/24` passed (`0` failed)**, plus programmatic verification of `E0001`, `E0502`, `E0705`, `E0801`/`E0802`/`E0803`/`E0807`, `E0903`, `E1002`, `E1003`, `E1004` via `conformance_suite_spec_1_0_stage0_and_stage2` (100% of documented spec codes verified). Full gate passed: `60/60` integration tests (`59` + fixed `conformance_suite_spec_1_0_stage0_and_stage2`), `5,000/5,000` fuzz, 0 release warnings, `4/4` `fef9c test --check-ub`, RPi4 bare-metal build OK.
3. **Sprint 14 (`3.19` `v1.0.0` Release Sign-Off & `Prime TIme` GitHub Launch Package - COMPLETE):** Bumped `fef9c`, IR banners, `c_abi.rs`, `test_runner.rs`, and `ide/vscode-fef9/package.json` to **`1.0.0`**. Verified clean release build (0 warnings), `fef9c 1.0.0`, `5,000/5,000` fuzz (0 panics), **`60/60`** integration tests (`17.76s`), `4/4` `fef9c-test 1.0.0 --check-ub`, and bare-metal RPi4 build (`hello_rpi4.elf` + `kernel8.img`). Staged clean, upload-ready GitHub repository in `Prime TIme/` with dual-theme uploaded logo assets (`assets/fef9-logo.png`, `assets/fef9-logo-light.png`), flagship `README.md`, MIT `LICENSE`, `.gitignore`, `.gitattributes`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`, GitHub issue/PR templates, CI workflow, and 9 in-depth guides under `docs/`. **ForgeOS is intentionally paused.** Next: `3.20`-`3.24` (`v1.1.0` AI-native ecosystem) followed by showcase FEF9 applications.

### Release `v1.1.0` Sprint Cadence (`25/25` complete - AI-Native Token Efficiency Track Complete)

1. **Sprint 15 (`3.20` AI-First Mandate + `FEF9_LLM_SPEC.md` & `llms.txt` - COMPLETE):** Added the AI-First Mandate ("Proclamation of Greatness" + 6 Architectural Laws of Maximum LLM Token Efficiency) to `plan3_v0.7.md`. Authored prompt-ready `FEF9_LLM_SPEC.md` (10 hard rules, minimal EBNF grammar + precedence, effect/core/`std::*` map, 13 canonical patterns, diagnostic 1-line fix table, and verification loop), root `llms.txt` (`21/21` verified relative links), automated verifier `scripts/verify_llm_spec.py`, and integration test `llm_spec_320_token_budget_and_all_snippets_compile_cleanly`. Verified exact BPE token counts via `tiktoken`: **`cl100k_base=3,815`**, **`o200k_base=3,855`** (both inside `[2000, 4000]`), **`13/13`** canonical snippets passing both `fef9c check` and `fef9c lint` (`0` findings; `12` managed + `1` bare-metal), `0` em/en dashes. Full gate passed: `cargo build --release` (`0` warnings), **`61/61`** integration tests (`14.36s`), **`5,000/5,000`** fuzz (`4.63s`). Next: `3.21` (`fef9c check --format=json` with single concrete mechanical fix patch per diagnostic).
2. **Sprint 16 (`3.21` Machine-Readable Diagnostics & Single-Turn Mechanical Self-Repair - COMPLETE):** Upgraded `fef9c/src/diag.rs` with `SourceSpan` (`end_line`, `end_col`), `TextPatch`, `apply_patch`, `apply_json_patch`, unified span resolver, and single-turn patch engine covering `E0302`, `E0303` (missing `std::*` auto-import + Levenshtein typo fix), `E0308`, `E0314`, `E0401`, `E0501`, `E0503`, `E0504`, `E0505`, `E0901`, `E0902`, `L0101`, `L0102`, `L0103`, plus anchored 1-line repair hints for all remaining diagnostic codes. Wired `--format=<human|json>` (`--json` alias) into `fef9c check` and `fef9c lint` (`schema_version: "1.0"`, `error_count`, `span`, `fix`) and surfaced `  = help: <summary>` in human output. Updated `FEF9_LLM_SPEC.md` Section 6 verification loop (`cl100k_base=3,818`, `o200k_base=3,858`, `13/13` snippets). Added `check_format_json_321_spans_and_single_turn_self_repair` proving **10/10** real 1-turn self-repairs (`E0308`, `E0401`, `E0503`, `E0504`, `E0505`, `E0501`, `E0901`, `E0902`, `E0303`, `E0302`), `E0314` match arm stub patch, and `L0102` 1-turn lint fix. Full gate passed: `cargo build --release` (`0` warnings), **`62/62`** integration tests (`16.11s`), **`5,000/5,000`** fuzz (`4.99s`). Next: `3.22` (one canonical way to do things via `fef9c fmt` and `fef9c lint`).
3. **Sprint 17 (`3.22` One Canonical Way to Do Things - COMPLETE):** Upgraded `fef9c/src/fmt_lint.rs` to a complete, lossless, strictly idempotent formatter (`submodules`, sorted/deduped `imports` & `effects`, generics, enums, traits, impls, `@layout(...)`, `Base::<T>::member`, `type_args`, real `Expr::Match` & `Expr::Closure`, single trailing `\n`) and added canonical zero-entropy lints **`L0105`** (unused local / unnecessary `let mut`), **`L0106`** (unsorted/duplicate `effects`), **`L0107`** (unsorted/duplicate `use` imports), and **`L0108`** (redundant boolean comparisons & stray trailing semicolons). Added 1-turn machine-applicable patches for `L0105`-`L0108` in `fef9c/src/diag.rs`. Wired `fef9c fmt [--check|--write|-w] [--format=json]` and `fef9c lint [--strict] [--format=json]` scoped to single-file ASTs (`parse_source`) so imported `std::*` modules are never inlined or falsely linted. Canonicalized `FEF9_LLM_SPEC.md` P11 and Section 6 verification loop (`cl100k_base=3,831`, `o200k_base=3,872`, `13/13` snippets, `0` findings). Added `canonical_fmt_and_strict_lint_322_idempotent_and_self_repair` proving strict `fmt(fmt(x)) == fmt(x)` round-trip + **6/6** 1-turn lint fixes (`L0105`-`L0108`) under `--strict`. Full gate passed: `cargo build --release` (`0` warnings), **`63/63`** integration tests (`15.36s`), **`5,000/5,000`** fuzz (`4.94s`). Next: `3.23` (one-command, sandbox-friendly fast verification toolchain).
4. **Sprint 18 (`3.23` One-Command, Sandbox-Friendly Toolchain - COMPLETE):** Created `fef9c/src/fast_eval.rs` (`FastAstInterpreter`) running pure/`no_alloc` `@test` functions directly on monomorphized ASTs with zero linker invocation (`linker_invoked: false`), bounded `step_limit`/`max_depth` (`E0802`), `pre` (`E0601`) / `post` (`E0602`) contract checks, bounds (`E0702`), signed `i64` overflow (`E0706` under `--check-ub`), 2D matrix `@`, generics/traits/mangled `Type__method` lookup, enums/`?`, and clean `NeedsNative` rejection of `unsafe`/FFI/OS intrinsics. Updated `fef9c/src/test_runner.rs` (`execution_mode`, `linker_invoked`, `monomorphize_program` in `run_file_tests`, and `run_file_tests_fast`) and wired `--with-lint`, `--fast`, `--native`, and `--max-steps=<N>` into `fef9c/src/main.rs`. Verified `examples/hello.fef9` (`122 us` / `9 us`) and `tests/native/test_core_language.fef9` (`190 us`) under `--fast --check-ub`, locked in by `toolchain_323_one_command_check_with_lint_and_fast_sandbox_test`.
5. **Sprint 19 (`3.24` Explicit Boundary Contracts - COMPLETE):** Added `.f9`/`mod.f9` submodule resolution in `fef9c/src/modules.rs`. Extended `fef9c/src/ffi_audit.rs` with `audit_boundaries` (exact `file:line:col` for `extern "C" fn`, `unsafe { ... }`, and raw ops, `capability_summary`, strict `E0904`/`E0905`), added `E0904`/`E0905` fix-hint summaries/patches in `fef9c/src/diag.rs`, wired `fef9c audit <file.fef9|.f9> [--strict] [--mode=bare] [--format=json]` in `fef9c/src/main.rs`, and authored `spec/BOUNDARY_CONTRACTS.md`. Verified `kernel/hello_rpi4.fef9` audit and locked in by `boundary_contracts_324_audit_json_strict_and_f9_modules`.
6. **Sprint 20 (`3.25` Public Idiomatic Corpus + 60-Task Eval Suite + Post-`3.25` Benchmark Gate - COMPLETE):** Published `corpus/` (7 reference modules + `corpus/README.md`: `libfef9_sec_core.f9`, `fef9_recon.f9`, `hmac_token_verifier.fef9`, `weather_66434_core.fef9`, `task_monitor_core.fef9`, `arena_matrix_pipeline.fef9`, `rpi4_uart_boundary.fef9`) all passing `check --with-lint --strict` and `audit --strict` (`0` undocumented `unsafe`/`extern`), and `evals/` (`tasks.json`, `run_eval.py`, 60 reference tasks + 6 repair starters across 10 categories). Updated `FEF9_LLM_SPEC.md` (`cl100k_base=3,901`, `o200k_base=3,943`, `13/13` snippets) and `llms.txt` (`30` verified links). Full verification: `cargo build --release` (`0` warnings), **`79/79`** integration tests (`78` + fixed `toolchain_323`), **`5,000/5,000`** fuzz, **`4/4`** `fef9c test --check-ub`, **`60/60`** evals (`repair 6/6`, `cl100k=6,102`, `o200k=6,113`, release `median_check=11.65 ms`, `median_fast_test=11.62 ms`), `0` em/en dashes across 84 new/edited files. Post-`3.25` benchmarks: Suite 1 (`benchmarks/`) `01_matmul` **`139.226 ms`** (`2.20x` vs C++/Rust), `02_lu_solve` **`18.809 ms`** (C++ `17.002`, Rust `18.208`), `03_bump_alloc` **`6.377 ms`** (`4.47x` vs C++, `1.30x` vs Rust). Suite 2 (`benchmark_unbiased/`, 15 interleaved rounds): `mandelbrot` **`159.421 ms`** (1st), `file_word_count` **`385.208 ms`** (1st), `json_parse` **`95.129 ms`** (1st), `regex_dna` **`102.717 ms`** (1st), `matrix_multiply` **`273.905 ms`** (2nd behind Fortran `267.528 ms`; appendix `matmul_f64` **`141.662 ms`**), `nbody` **`187.757 ms`** (3rd behind C++ `159.962` / Rust `177.499`), RPi4 bare-metal `hello_rpi4.elf` `67,448 B` / `kernel8.img` `836 B`; legacy `binary_trees.fef9` surfaced `BUILD_FAIL (E0409)` because `*mut Node` shares `TypeExpr::Ptr` with `&mut Node` under `v1.2.1` soundness checks (follow-up: migrate benchmark file to `ptr` or safe `Arena<Node>`).
