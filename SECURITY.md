# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `1.2.x` | Yes |
| `1.1.x` | No (upgrade to `1.2.0`) |
| `1.0.x` | No (upgrade to `1.2.0`) |
| `< 1.0.0` | No (upgrade to `1.2.0`) |

## Reporting a Vulnerability
If you discover a soundness hole in the borrow checker, effect sandbox, FFI auditor, `--check-ub` verifier, package lockfile verification, or `std::crypto`, **please do not open a public issue with exploit details**.

Instead, use GitHub's **Private Vulnerability Reporting** feature on the repository Security tab and include:
1. Affected version (`fef9c --version`) and OS/architecture.
2. Minimal `.fef9` reproducer or `fef9.toml` workspace case.
3. Expected diagnostic code (for example `E0404`, `E0501`, `E0701`, `E0901`, `E1002`, `E1003`) versus actual behavior.

## Security Design Guarantees
- **Effect isolation:** `--mode=bare` forbids OS modules/effects (`E0501`). Dependencies are sandboxed via `max_effects` in `fef9.toml` (`E1002`).
- **Explicit unsafe boundary:** Raw pointers, MMIO, and `extern "C"` require `unsafe { ... }` (`E0901`) and `effects [ffi]` (`E0902`).
- **Supply-chain integrity:** `fef9.lock.json` verifies SHA-256 digests (`E0903`, `E1003`).
- **Runtime UB verification & arena safety:** `--check-ub` checks null/UAF/double-free (`E0701`), bounds/provenance (`E0702`), uninitialized reads (`E0703`), overlapping exclusive borrows (`E0704`), unaligned MMIO (`E0705`), and signed `i64` overflow (`E0706`). Slice bounds checks (`E0702`) are unconditional in debug, release, and `--check-ub`, and `std::arena` enforces generational post-reset traps (`[ARENA E0707]`) and power-of-two alignment traps (`[ARENA E0708]`).
- **Antivirus note on Windows:** Rapidly compiling unsigned `.exe` binaries during `cargo test` can trigger false positives on `C:\Program Files\LLVM\bin\clang.exe`. See `docs/GETTING_STARTED.md` for minimal recommended exclusions.
