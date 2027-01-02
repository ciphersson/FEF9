# Changelog

All notable changes to **FEF9** (*Frank Edward Forrester 9000*) are documented here.

## [1.2.1] - 2026-12-27 (Updated 2027-01-01)
### AI-Native Toolchain (`3.23`-`3.25`) & 13-Item Performance Audit
- **`3.23` One-Command, Sandbox-Friendly Toolchain:** Added `fef9c/src/fast_eval.rs` (`FastAstInterpreter`), `execution_mode` / `linker_invoked` in `test_runner.rs`, and `--with-lint`, `--fast`, `--native`, and `--max-steps=<N>` CLI flags in `main.rs`.
- **`3.24` Explicit Boundary Contracts:** Added `.f9`/`mod.f9` module resolution (`modules.rs`), `audit_boundaries` with `E0904`/`E0905` strict comment contract enforcement (`ffi_audit.rs`, `diag.rs`), `fef9c audit --strict --format=json` (`main.rs`), and `spec/BOUNDARY_CONTRACTS.md`.
- **`3.25` Public Idiomatic Corpus & 60-Task Eval Suite:** Added `corpus/` (7 reference modules + `README.md`) and `evals/` (`tasks.json`, `run_eval.py`, 60 reference tasks + 6 single-turn repair starters across 10 categories; `60/60` pass, `6/6` repair, `cl100k=6,102`, `o200k=6,113`). Updated `FEF9_LLM_SPEC.md` (`cl100k=3,901`, `o200k=3,943`, `13/13` snippets) and `llms.txt` (`30` links).
- **13 Performance Audit Fixes ([`benchmarks/PERF_AUDIT_RESULTS.md`](benchmarks/PERF_AUDIT_RESULTS.md)):**
  - Codegen/Driver: whole-program `define internal` + `inlinehint` on `--release`, single-pointer `self` `noalias`, opt-in `--fp-contract=fast` (keeping default `--release` strictly IEEE-754 bit-exact), `binary_trees.fef9` migrated to `ptr` (`E0409` clean).
  - Stdlib (`std/`): `realloc_bytes` in `Vec::reserve` and `String::reserve`, `O(1)` POD `clear()`/`drop()` in `Vec`/`HashMap`, bulk ASCII `memcpy_bytes` in `std/json_derive.fef9`, single-reserve `String::push_i64`, zero-copy `HashMap::contains_key`, `O(N log N)` `quicksort_cstrs` in `std/sort.fef9`, lazy `Arena::new()` ID allocation.
  - Compiler/Tooling: `OnceLock` cached `std/` & `json_derive` ASTs + `HashSet` dedup in `monomorph.rs`, first-byte check before `cstr_len` in `compiler/ast.fef9` `pool_add_slice`, single-pass `audit_boundaries` (`ffi_audit.rs`), and single-read `check --with-lint` (`main.rs`).
- **Updated Verification & Benchmarks:** `79/79` integration tests, `5,000/5,000` fuzz, `4/4` `fef9c test --check-ub`, `60/60` evals (`median_check=9.46 ms`, `median_fast_test=9.20 ms`). Suite 1: `01_matmul` `140.567 ms`, `02_lu_solve` `15.435 ms`, `03_bump_alloc` `5.221 ms`. Suite 2 (`--release --target-cpu=native`, SHA-256 verified): `nbody` `169.340 ms` (`152.979 ms` `--fp-contract=fast`), `mandelbrot` `145.284 ms`, `binary_trees` `287.885 ms`, `matrix_multiply` `238.473 ms`, `file_word_count` `399.016 ms`, `json_parse` `94.495 ms`, `regex_dna` `109.417 ms`.

### Borrow-Checker Adversarial Hardening (Zero `<'a>`, Zero `--release` Overhead)
- **Inter-Procedural Provenance & Variance (`fef9c/src/borrowck.rs`):** Replaced single-origin tracking with multi-origin `extract_local_borrows` across function calls, `Option<&T>` / ref-holding enums, and slice reborrows (`&str` views). Blocks inner-scope escapes into outer slots (`E0404`, `E0405`) and variance traps (`E0408`: passing a shorter-lived borrow alongside `&mut <ref_slot>`).
- **Zero Hidden Borrows (`fef9c/src/borrowck.rs`):** Added **`E0409`** (bans borrowed reference/slice fields in user structs; raw `ptr` remains allowed and index-based parsers work cleanly), **`E0410`** (bans borrowed references held across `.await` in lowered `__Future_*` structs), and **`E0411`** (bans mutating captured outer bindings inside by-value closures).
- **Range-Accurate Mutable Slices (`borrowck.rs`, `typeck.rs`, `codegen.rs`):** Unwrapped `&mut arr[a..b]` and `&arr[a..b]` as typed slices and recorded constant `PlaceRange::Slice { start, end }` exclusive/shared loans. Disjoint mutable splits (`arr[0..2]` vs `arr[2..4]`) compile cleanly; overlapping splits (`arr[0..3]` vs `arr[2..4]`) fail with **`E0402`** naming the active conflicting holder.
- **Packed 8-Byte Cross-Arena `ArenaRef` / `ArenaBytes` (`std/arena.fef9`, `monomorph.rs`):** Packed a non-zero 16-bit arena ID into the upper 16 bits of `gen` (`arena_tag = (arena_id_16 << 16) | gen_16`), keeping handles at **8 bytes** (single `u32` compare; `generation()` masks `& 65535` to preserve `1, 2, 3...`). Fixed `monomorph.rs` to auto-inject `std/arena.fef9` `statics` (`ARENA_NEXT_ID`). Cross-arena reuse now traps deterministically with **`[ARENA E0707]`** (`rc=102`).
- **Thread, FFI, Codegen & Frontend Fixes:** Added **`E0305`** in `typeck.rs` rejecting capturing closures passed to `fn(...)` pointers (e.g., `spawn`), gated `ptr_to_u64(&...)` behind `unsafe { ... }` (**`E0901`** in `ffi_audit.rs`), emitted `%struct.<Name> = type i64` for unit-only enums in `codegen.rs`, skipped optional UTF-8 BOMs (`\u{feff}`) in `frontend.rs`, and clamped diagnostic patch slices to UTF-8 char boundaries in `diag.rs`.
- **Adversarial Suite & Benchmarks Documentation:** Added [`tests/borrow_adversarial/`](tests/borrow_adversarial/) (42 `.fef9` tests + sanitized `run_adversarial.py`), [`benchmarks/BORROW_ADVERSARIAL_RESULTS.md`](benchmarks/BORROW_ADVERSARIAL_RESULTS.md) (`0` `COMPILES-UNSOUND` in safe code), and [`benchmarks/README.md`](benchmarks/README.md) indexing all benchmark reports.

### Verification
- `fef9c 1.2.1` debug & release builds: `0` warnings.
- `fef9c-stage2 1.2.1-selfhost (pure FEF9)`: `stage2.ll` == `stage3.ll` (`1,045,073` bytes, `SHA256=AD09A3626A7BCD4A5FD9CDE23AFE30B2F56C6B55B1C592A559468E2D39D94469`).
- Tests: **`76/76` integration tests** (including new `borrow_adversarial_suite_all_soundness_holes_closed`), **`5,000/5,000` fuzz inputs**, `std/arena.fef9` strict-lint `0` findings, `verify_llm_spec.py` (`3,850` cl100k / `3,891` o200k tokens, `13/13` snippets).
- Speed check: `binary_trees_safe_arena.fef9` median **`439.61 ms`** (exact output `total=68332206`, zero regression vs `426.71 - 446.08 ms` baseline).

## [1.2.0] - 2026-12-27
### Pure-FEF9 Core Upgrade (`4.1`-`4.7`)
- **`4.1` Extracted `@json` Runtime Helpers Out of Rust:** Moved 593 lines of pure-FEF9 JSON derive runtime helpers from `fef9c/src/reflection.rs` into `std/json_derive.fef9` (reducing `reflection.rs` from `831` -> `237` lines via `include_str!("../../std/json_derive.fef9")`). Verified `fef9c check` OK and `fef9c lint --strict` `0` findings.
- **`4.2` Portable Stage-2 Self-Hosted Compiler Baseline:** Upgraded `compiler/ast.fef9`, `compiler/main.fef9` (`1.2.0-selfhost`), and `compiler/driver.fef9` to default to portable **`-march=x86-64`** (replacing hardcoded `-march=native`), added opt-in `--target-cpu=<CPU>`, and added cross-platform `PATH` discovery fallback for `clang`, `ld.lld`, and `llvm-objcopy`.
- **`4.3` Standalone Pure-FEF9 Conformance Runner (`tools/fef9_conformance.fef9`):** Zero-`unsafe`, zero-`extern "C"`, strict-lint clean standalone runner (`209 KB` release binary) supporting `--stage0`, `--stage2`, `--root`, and `--format=json`. Runs all `54/54` conformance tests in `3.84 s` JSON (**`1.20x` faster** than Python `4.61 s`).
- **`4.4` Standalone Pure-FEF9 Developer Tools (`tools/`):** Added 3 more zero-`unsafe`, zero-`extern "C"`, strict-lint clean tools (`135-170 KB` release binaries):
  - `tools/fef9_fmt_lint.fef9`: Byte-for-byte idempotent canonical `fmt --check`/`--write`/`--format=json` and `lint --strict` (`L0101`-`L0108`).
  - `tools/fef9_pkg.fef9`: FIPS 180-4 SHA-256 `init`/`lock`/`verify` (`E1003`) and manifest/effect `audit` (`E1004`, `E0501`, `E0502`).
  - `tools/fef9_lsp.fef9`: Binary-safe `Content-Length` framed JSON-RPC 2.0 Language Server (`initialize`, `didOpen`/`didChange` diagnostics, `hover`, `definition`, `completion`, `shutdown`, `exit`).
- **`4.5` Stage-2 Parity Expansion (`24/24 -> 37/37`) & Native `@test` Suites:** Expanded Stage-2 across lexer (`E0101`-`E0103`), typeck (`E0305`, `E0307`), borrowck (`E0404`-`E0407` with CFG conditional move), runtime contracts (`pre`/`post` `E0601`/`E0602`), module/visibility checks (`E1005`, `E0316`), and `v1.0.1` security parity in `effects.fef9` / `ffi_audit.fef9`. Added 3 zero-`unsafe`, zero-`extern "C"` native pure-FEF9 `@test` suites under `tests/native/`.
- **`4.6` Modernized Zero-`unsafe` Stage-2 Compiler Passes:** Consolidated all low-level memory and symbol-table access inside `compiler/ast.fef9`, bringing all 8 higher-level Stage-2 compiler passes (`borrowck`, `effects`, `ffi_audit`, `typeck`, `lexer`, `modules`, `parser`, `codegen`) to **`0` `unsafe { }` blocks**. Fixed a stray duplicate `mod` loop in `compiler/modules.fef9`.
- **`4.7` Top-Level `std/` & Triple-Bootstrap CI/Release Workflows:** Promoted all `21` `.fef9` stdlib modules from `fef9c/std/` to top-level `std/` (`fef9c/src/frontend.rs` resolves `<repo>/std/` first). Updated `.github/workflows/ci.yml` to enforce the `std/` layout, install `tiktoken` before cross-platform `scripts/verify_llm_spec.py`, verify the **Stage-2 == Stage-3 SHA-256 fixed point**, and build/run all 4 pure-FEF9 tools and native `@test` suites. Updated `.github/workflows/release.yml` to package `fef9c`, `fef9c_stage2` (Windows), top-level `std/`, and all 4 pure-FEF9 tools.

### Verification & Hygiene
- `fef9c 1.2.0` debug & release builds: `0` warnings.
- `fef9c_stage2 1.2.0-selfhost` triple bootstrap (`11` modules, `168` functions): `stage2.ll` == `stage3.ll` (`1,045,073` bytes, `SHA256=C35B33BA1031934505404AE60FA2D99F484F5AAF4DDFC602AD0B7C6F82E6D381`).
- Tests: **`75/75` integration tests**, **`5,000/5,000` fuzz inputs**, `54/54` Stage-0 & `37/37` Stage-2 conformance, `verify_llm_spec.py` (`3,850` cl100k / `3,891` o200k tokens, `13/13` snippets).
- Live benchmark check (3 warmups + 9 runs, `8/8` exact SHA-256 output matches): `6/9` faster than `v0.6.0` under `--target-cpu=native` (`nbody` `169.76 ms`, `mandelbrot` `150.32 ms`, `binary_trees` `299.45 ms`, `binary_trees_safe_arena` `426.71 ms`, `file_word_count` `375.58 ms`, `json_parse` `93.05 ms`), `matmul_intrinsic` `138.90 ms` portable, `regex_dna` `102.65 ms` portable.
- Hygiene: fixed stray em dash in `fef9c/src/typeck.rs`; made `scripts/verify_llm_spec.py` default `--compiler` cross-platform; passed full zero-PII/secret audit.

## [1.1.0] - 2026-12-25
### SemVer Note & Intermediate Patch History (`v1.0.1`)
- Following `v1.0.0`, an internal `v1.0.1` security-audit patch addressed 5 hardening gaps surfaced by a 10-point exploit audit. Because this public release ships **both** those security fixes (plus Phases 1-7) **and** backward-compatible new features, it is published as **`v1.1.0`** under SemVer 2.0.0. All compiler tool banners (`c_abi.rs`, `fmt_lint.rs`, `test_runner.rs`) now read `env!("CARGO_PKG_VERSION")` directly from `fef9c/Cargo.toml`.

### Security Updates
- **Phase 1 (10/10) - JSON Memory Corruption (UAF in `emit_enum_lit`):** Fixed missing `self.mark_moved(...)` when moving droppable payloads into tagged-union enum variants (`VariantPayload::Tuple` and `VariantPayload::Struct`) in `fef9c/src/codegen.rs`, eliminating the `User::from_json` return-path UAF (`100/100` Linux corruption before fix -> `0/100` debug & release on Windows and Linux WSL2 after fix). Also null-terminated byte `0` in `String::with_capacity`.
- **Phase 2 (9/10) - `--check-ub` Safety Checker Hardening:** Expanded the shadow heap table from `4096` to `65536` slots with clamped `@__fef9_ub_count` scans, poisoned quarantined freed buffers (`0xDE`), added `@__fef9_ub_check_slice`, `@__fef9_ub_check_write_slice`, and `@__fef9_ub_check_live_bounds`, and instrumented all 7 previously unguarded read/slice/string/hash/memcmp paths with zero release overhead and zero false positives across examples and conformance tests.
- **Phase 3 (8/10) - `String`, `Vec`, and `HashMap` Ownership:** Added `drop_in_place::<T>(p)` and `mark_moved` in `ptr_write__`; rewrote `HashMap` (`grow`, `insert`, `get`, `remove`, new `clear`) to eliminate spurious local key/value copies and bounded tombstone probing; ensured `Vec::{clear,drop}`, `HashMap::{clear,drop,remove,insert}`, and `Box::drop` drop owned elements; closed borrowck holes for owned collection returns, derived-slice loans, mutating methods, and borrowed moves (`E0402`/`E0403`/`E0404`).
- **Phase 4 (7/10) - JSON Parser Robustness & Struct ABI Layout Fix:** Hardened `@json` (`fef9c/src/reflection.rs`) and `fef9c/std/json.fef9` against malformed inputs, unescaped control bytes, bad escapes, lone surrogates, invalid UTF-8, `i64`/`f64`/narrow-int overflows (including `fcmp oeq`-safe `Inf`/`NaN` checks), duplicate keys (including decoded `\uXXXX` and nested objects), trailing data, and unbounded input/nesting via iterative limits (`JSON_MAX_DEPTH = 64`, `JSON_MAX_INPUT_BYTES = 16777216`, error codes `0..=10`). Fixed `type_align_bytes`/`type_size_bytes` in `fef9c/src/codegen.rs` to compute LLVM ABI aligned struct offsets and tail padding (fixing `Result<Metrics, i32>` payload overflow).
- **Phase 5 (6/10) - Safe Arena Safety Guarantees:** Closed scoped `arena` silent-wrap overflow and early-return memory leaks (`DropEntry`/`__ArenaBase`), enforced scoped-arena escape rejection (`E0404`), borrow conflicts across `reset`/`alloc` (`E0402`), use-after-move (`E0403`), and droppable-copy rejection (`E0407`), with runtime generational traps (`[ARENA E0707]`/`[ARENA E0708]`, exit `102` managed / `llvm.trap()` bare).
- **Intermediate Audit (`v1.0.1`) - 10-Point Exploit Audit Hardening:** Enforced `E0503` (`no_alloc`/`no_io`/`arena`) and `E0504` (`pure fn`) even inside `unsafe { }`; gated `ptr_read_f32`, `ptr_write_f32`, `ptr_read::<T>`, `ptr_write::<T>`, and `drop_in_place::<T>` behind `unsafe { }` (`E0901`); fixed custom `impl Drop` to also drop owned droppable fields in reverse declaration order; made `emit_slice` range bounds checks unconditional in debug, release, and `--check-ub` (`[UB E0702]`); ensured `Vec::set` calls `drop_in_place::<T>` via `needs_drop::<T>()` before overwriting slots.
- **Phase 6 (5/10) - Runtime CPU Feature Dispatch & Portable Baseline:** Changed default x86-64 managed `--release` builds from `-march=native` to portable `-march=x86-64` (SSE2) so binaries no longer emit illegal AVX2/FMA instructions on older CPUs (e.g., AVX1-only Intel i5-2400S Sandy Bridge). Added cached x86-64 `CPUID` + `XGETBV` dispatcher `@__fef9_cpu_tier()` and 3-tier multi-versioned `matmul_f64`/`matmul_f32` kernels (`_sse2`, `_avx`, `_avx2_fma`), verified via `llvm-objdump -d`. Non-x86-64 targets emit zero x86 asm.
- **Phase 7 (4/10) - Resource Exhaustion & Compiler Scaling Hardening:** Eliminated dead private functions via BFS reachability DCE (`compute_reachable_fns`) before LLVM (preserving full type/effect/borrow/FFI checking on all functions). `unused n=25,000` IR shrank `4747.9 KB -> 0.6 KB` (**7,913x**), `llvm_opt` `420.8 -> 67.7 ms` (**6.22x**), total `1420.5 -> 614.4 ms` (**2.31x**). Replaced repeated std scans with single-pass `scan_program_needs` + concrete fast path (`mono` up to **16.3x** faster), switched `effects.rs` to O(1) `HashSet` lookups, added immutable scalar SSA parameter lowering (`is_ssa_val`), and short-circuited `expire_dead_loans`.

### Feature Updates
- **Safe Generational Arena (`std::arena`):** Added pure-FEF9 zero-`unsafe` `Arena<T>`, `ArenaRef<T>` (8B `Copy` handle), `ByteArena`, `ArenaBytes` (`Copy` handle), and compile-time `needs_drop::<T>()`. Added zero-`unsafe` benchmark `benchmark_unbiased/v06_ergonomics/binary_trees_safe_arena.fef9` (71 LOC, `446.078 ms` vs `Vec` pool `622.587 ms`).
- **CPU Dispatch Controls:** Added `cpu_dispatch_tier() -> i32` builtin, opt-in `--target-cpu=<CPU>` CLI flag, and managed-only `FEF9_FORCE_CPU_TIER` test override (hard-clamped to `min(req, hw_tier)`).
- **Compiler Diagnostics, Profiling & Versioning:** Added `--profile-phases` JSON phase timing output, `fef9c --version` / `-V` / `version` printing `fef9c 1.1.0`, and dynamic `env!("CARGO_PKG_VERSION")` banners across `c_abi.rs`, `fmt_lint.rs`, and `test_runner.rs`.
- **RFC 8259 JSON Validation API (`std::json`):** Added `json_max_depth()`, `json_max_input_bytes()`, `json_validate_bytes(buf, len)`, and `json_validate(raw)`.
- **AI-First Tooling (`3.20`-`3.22`) & Core Mandate:** Shipped `FEF9_LLM_SPEC.md` (`3,850` `cl100k_base` / `3,891` `o200k_base` tokens, `13/13` verified snippets), `llms.txt`, `scripts/verify_llm_spec.py`, `fef9c check --format=json` (`schema_version: "1.0"` with `span` + single `fix` patch), lossless idempotent `fef9c fmt` (`--check`, `--write`/`-w`, `--format=json`), and canonical lints `L0105`-`L0108` with `fef9c lint --strict`. Documented the immutable dual core mandate (faster/lighter than Fortran, Rust, JS, C++, Python; #1 LLM token efficiency).

### Repository Hygiene
- Builds on the path-scrubbing commit (`e98414c`) across published benchmark docs/scripts (`benchmark_unbiased/`), `docs/GITHUB_UPLOAD_GUIDE.md`, and `kernel/PI4_HARDWARE_TEST.md`, and passed a full zero-PII/secret audit across all tracked text files.

## [1.0.0] - 2026-12-21
### Release Sign-Off
- Bumped compiler, LLVM IR banners, C ABI emitter, test runner, and VS Code extension to `1.0.0`.
- Verified clean release build (0 warnings), `5,000/5,000` fuzz inputs (0 panics), `60/60` integration tests, `4/4` `fef9c test --check-ub`, and bare-metal Raspberry Pi 4 build (`hello_rpi4.elf` + `kernel8.img`).
- Prepared publication-ready GitHub repository package (`Prime TIme/`) with dual-theme logo assets, formal spec, conformance suite, and full documentation.
- **Note:** ForgeOS kernel/OS development is intentionally paused until after FEF9 `v1.1.0` AI-native goals (`3.20`-`3.24`) and showcase FEF9 applications.

### Added
- **Stage-2 Self-Hosted Compiler (`compiler/`):** 11 modular pure-FEF9 compiler modules (`170` functions) executing a triple-stage bootstrap (`Stage-0 -> Stage-1 -> Stage-2 -> Stage-3`) with bit-for-bit identical LLVM 20 IR (`956,335` bytes, `SHA256=38C8A87F388DEE41629F1536D5C302CD883FE8C0880676B42DC3D2F1BAA600BD`).
- **Formal Specification (`spec/FEF9_SPEC_1.0.md`):** Normative Sections 1 to 7, complete EBNF grammar, effect algebra, ownership/borrow rules, memory/UB contract, module/package semantics, and Diagnostic Code Registry.
- **Conformance Suite (`tests/conformance/`):** 54 active `.fef9` cases across all 7 spec sections plus `run_conformance.py`. Verified **Stage-0 `54/54` passed** and **Stage-2 `24/24` passed**, with 100% of documented diagnostic codes tested.

### Fixed
- `codegen.rs`: Pointer-to-`&str` coercion now computes runtime length via `@strlen` in managed mode when literal length is not cached.
- `async_lower.rs`: Synthesized `Poll::Pending` and `Poll::Ready` literals carry explicit `Poll::<T>` type arguments.
- `monomorph.rs`: `monomorphize_program` is now strictly idempotent on repeated calls, eliminating spurious `E0312` on `Poll::Pending`.

## [0.8.0] - 2026-12-21
- Added `fef9c lsp` JSON-RPC 2.0 Language Server and `ide/vscode-fef9/` extension.
- Added full DWARF v5 and Windows CodeView PDB debug info (`-g`/`--debug`, verified with `llvm-pdbutil`, `lldb`, Linux `readelf`, and bare-metal ELF).
- Added package manager (`fef9c init|new|add|remove|update|fetch|vendor|doc|publish`), workspaces, backtracking SemVer solver (`E1004`), SHA-256 `fef9.lock.json` (`E1003`), and per-dependency effect sandboxing (`E1002`).

## [0.7.0] - 2026-12-21
- Added concurrency & stackless async runtime (`std::thread`, `std::sync`, `effects [concurrent]`/`E0505`, `async fn`/`.await`/`block_on`).
- Added OS essentials stdlib (`std::time`, `std::fs::File`, `std::io`, `std::env`, `std::process`, `std::rand`).
- Added networking & pure-FEF9 crypto (`std::net`, `std::http`, `std::crypto` SHA-256, HMAC-SHA256, Poly1305, ChaCha20-Poly1305 AEAD); ported `apps/weather_66434`.
- Added Linux (`x86_64`/`aarch64`) and macOS (`aarch64`/`x86_64`) managed targets plus WSL2 Ubuntu execution verification and CI workflow.

## [0.6.0] - 2026-12-21
- Added `f32`, `i128`, `u128`, `@packed` bit-integers, fat-pointer slices (`&[T]`, `&mut [T]`, `&str`), and `@` matrix multiplication dispatch (`E0310`).
- Added real AST monomorphization, generics, const generics, traits (`E0311`-`E0313`).
- Added tagged-union algebraic enums, exhaustive `match` (`E0314`), `Option<T>`, `Result<T, E>`, and real `?` propagation (`E0315`).
- Added deterministic `Drop` (RAII), closures, `Box<T>`, `String`, `Vec<T>`, `HashMap<K, V>`.
- Added real module namespaces, visibility enforcement (`E0316`), cycle detection (`E1001`), and incremental `.o` compilation.
- Completed borrow checker (`E0404`-`E0407`) and real runtime `--check-ub` shadow verifier (`E0701`-`E0706`).
- Added `diag.rs` spans, multi-error recovery, zero panics in `codegen.rs`, `@json` reflection, and `5,000`-input fuzz smoke test.
