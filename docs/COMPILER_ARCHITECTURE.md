# FEF9 Compiler Architecture

FEF9 ships **two** verified compilers that agree on language semantics and pass the formal conformance suite:

1. **Stage-0 (`fef9c/`):** Written in Rust (`std`, `serde`, `serde_json` only). Supports the full `v1.2.1` language, generics, traits, tagged unions, async lowering, LSP, DWARF v5 / CodeView PDB debug info, package manager, and incremental `.o` compilation.
2. **Stage-2 (`compiler/`):** Written 100% in pure FEF9 (`11` modules, `168` functions, `0` `unsafe { }` blocks across all 8 higher-level passes). Verified via a true **triple-stage bootstrap** (`Stage-0 -> Stage-1 -> Stage-2 -> Stage-3`) with bit-for-bit identical LLVM 20 IR (`SHA-256`).

---

## 1. Stage-0 Pipeline (`fef9c/src/`)

```text
.fef9 source
  -> frontend.rs      (Lexer + recursive-descent parser + multi-error recovery + Span)
  -> modules.rs       (Module graph, cycle detection E1001, visibility metadata, .fef9i cache)
  -> async_lower.rs   (Stackless async fn / .await -> Poll<T> state-machine structs)
  -> monomorph.rs     (Idempotent AST monomorphization, traits, std auto-inject, @json derive)
  -> typeck.rs        (Strict type checking E0301-E0316, matrix @ shape check)
  -> borrowck.rs      (Zero lifetimes E0401, CFG borrow/escape/aliasing/move E0402-E0407)
  -> effects.rs       (Closed effect lattice E0501-E0505, dep sandboxing E1002)
  -> ffi_audit.rs     (unsafe/ffi audit E0901-E0902, SHA-256 lockfile E0903)
  -> comptime.rs      (Bounded pure-fn constant folding E0801-E0807)
  -> layout.rs        (@packed bitfield offset/shift/mask layout computation)
  -> tensor_pass.rs   (Tiled AVX2/FMA SIMD matrix kernel lowering)
  -> debuginfo.rs     (DWARF v5 & Windows CodeView PDB metadata builder)
  -> codegen.rs       (Zero-panic LLVM 20 IR emitter + optional --check-ub runtime IR)
  -> driver.rs        (Target-aware clang / ld.lld / rust-objcopy invocation)
```

### Additional Stage-0 Modules
- `diag.rs`: Source-span diagnostic renderer (human carets + structured JSON).
- `fmt_lint.rs`: Canonical formatter and linter (`L0101`-`L0104`).
- `lsp.rs`: Framed `Content-Length` JSON-RPC 2.0 Language Server over stdio.
- `pkg.rs`: `fef9.toml` parser, workspaces, backtracking SemVer solver (`E1004`), path/registry/git/vendor resolution, SHA-256 `fef9.lock.json` (`E1003`), `fef9c doc`, `fef9c publish`.
- `reflection.rs`: Compile-time `@json` serializer/deserializer synthesis.
- `c_abi.rs`: C ABI wrapper generation and `dllexport` / `dso_local` handling.
- `ub_verifier.rs` & `test_runner.rs`: Shadow allocation/provenance UB verification (`E0700`-`E0706`) and `@test` runner.

---

## 2. Stage-2 Self-Hosted Compiler (`compiler/`)

| Module | Responsibility |
| --- | --- |
| `compiler/ast.fef9` | Flat growable arenas (`StrBuf`, `I64Buf`), FNV-1a interned string pool, AST node encodings, `Compiler` context, file I/O |
| `compiler/lexer.fef9` | Lexer with `(line, col)` spans, nested block comments, escapes, lifetime detection (`E0401`) |
| `compiler/modules.fef9` | Recursive `include` graph loader with deduplication, cycle detection (`E1001`), `use std::` bare tracking |
| `compiler/parser.fef9` | Recursive-descent + precedence-climbing parser, `struct`, `enum`, `impl`, `extern "C"`, attributes, effects |
| `compiler/typeck.fef9` | Symbol registration, builtin signatures, type resolution, `E0301`-`E0309` |
| `compiler/borrowck.fef9` | Manual lifetime ban (`E0401`), overlapping call borrows (`E0402`), struct move tracking (`E0403`) |
| `compiler/effects.fef9` | Bitmask effect checker: bare-mode (`E0501`), callee propagation (`E0503`), purity (`E0504`) |
| `compiler/ffi_audit.fef9` | Enforces `unsafe { ... }` (`E0901`) and `effects [ffi]` (`E0902`) |
| `compiler/codegen.fef9` | Deterministic LLVM 20 IR emitter (Windows managed, AArch64 RPi4 bare-metal, `--check-ub` `E0702`/`E0706`) |
| `compiler/driver.fef9` | Drives `clang`, `ld.lld`, `llvm-objcopy` with portable `-march=x86-64` default, `--target-cpu=<CPU>`, and `PATH` discovery |
| `compiler/main.fef9` | CLI entry point (`check`, `emit-ir`, `build`, `run`, `--version`) |

*(Note: `compiler/selfhost_front.fef9` is preserved as the earlier Stage-1/1.5 self-hosting milestone.)*

---

## 3. Triple-Stage Bootstrap Fixed Point

```text
Stage-0 (Rust fef9c)
   | compiles compiler/main.fef9
   v
Stage-1 (fef9c_stage1.exe)
   | compiles compiler/main.fef9 -> stage2.ll (1,045,073 bytes) + fef9c_stage2.exe
   v
Stage-2 (fef9c_stage2.exe)
   | compiles compiler/main.fef9 -> stage3.ll (1,045,073 bytes) + fef9c_stage3.exe
   v
ASSERT SHA-256(stage2.ll) == SHA-256(stage3.ll)
  = AD09A3626A7BCD4A5FD9CDE23AFE30B2F56C6B55B1C592A559468E2D39D94469
```

Because `compiler/` avoids timestamps, temp-file paths inside IR, and pointer-address ordering, the emitted LLVM IR reaches a deterministic fixed point byte-for-byte.

Stage-2 additionally compiles:
- Real multi-feature managed programs (structs, arrays, loops, recursion, bitwise, FFI).
- Core diagnostic checks (`E0302`, `E0308`, `E0401`, `E0501`, `E0503`, `E0504`, `E0901`, `E0902`).
- Runtime `--check-ub` bounds traps (`E0702`).
- Bare-metal Raspberry Pi 4 kernel (`kernel/hello_rpi4.fef9` -> `EM_AARCH64=183` ELF with `_start` and `kernel_main`, plus `kernel8.img`).
- `37/37` `STAGE2: yes` conformance tests in `tests/conformance/` (including `pre`/`post` contracts `E0601`/`E0602` and `mod` visibility `E0316`/`E1005`).
- 4 standalone zero-`unsafe`, zero-`extern "C"` pure-FEF9 CLI tools in `tools/` (`fef9_conformance`, `fef9_fmt_lint`, `fef9_pkg`, `fef9_lsp`).

---

## 4. Target Matrix

| Target Triple | Mode | Status |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` | Managed | Full native, CodeView PDB + LLDB verified |
| `x86_64-unknown-linux-gnu` | Managed | ELF `.o` + live WSL2 Ubuntu execution across 9 subsystems verified |
| `aarch64-unknown-linux-gnu` | Managed | ELF `EM_AARCH64` `.o` cross-compile verified |
| `aarch64-apple-darwin` | Managed | Mach-O `MH_MAGIC_64` `.o` cross-compile verified |
| `aarch64-unknown-none-elf` | Bare | RPi4 ELF + `kernel8.img` + DWARF v5 verified (physical Pi 4 checklist in `kernel/PI4_HARDWARE_TEST.md`) |
