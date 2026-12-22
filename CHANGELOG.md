# Changelog

All notable changes to **FEF9** (*Frank Edward Forrester 9000*) are documented here.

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
