# Contributing to FEF9

Thank you for helping improve **FEF9** (*Frank Edward Forrester 9000*)!

## Development Prerequisites
- **Rust** (stable toolchain, 1.80+ recommended) to build Stage-0 `fef9c`
- **LLVM / Clang 20+** (`clang`, `ld.lld`, `llvm-objcopy`, `llvm-nm`)
- **Python 3.10+** for running conformance tests and benchmark scripts
- **Optional:** WSL2 / Linux GCC for cross-platform POSIX verification

## Local Verification Checklist
Before opening a pull request, run these checks inside `fef9c/`:

```bash
cargo build --release
cargo test --test fuzz_smoke
cargo test --test integration_tests
./target/release/fef9c test --check-ub
```

Then run the formal conformance suite from the repository root:

```bash
python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c
```

If you changed `compiler/`, also verify the triple-stage bootstrap fixed point:

```bash
./fef9c/target/release/fef9c build compiler/main.fef9 --release -o /tmp/fef9c_stage1
/tmp/fef9c_stage1 emit-ir compiler/main.fef9 -o /tmp/stage2.ll
/tmp/fef9c_stage1 build compiler/main.fef9 --release -o /tmp/fef9c_stage2
/tmp/fef9c_stage2 emit-ir compiler/main.fef9 -o /tmp/stage3.ll
sha256sum /tmp/stage2.ll /tmp/stage3.ll
```

## Coding & Design Principles
1. **Zero new external Cargo crates:** `fef9c` stays lean (`std`, `serde`, `serde_json`).
2. **Zero manual lifetime syntax:** `<'a>` is permanently rejected (`E0401`).
3. **Explicit effect discipline:** Every function declares accurate `effects [...]`.
4. **Canonical style:** Keep statements newline-terminated without trailing semicolons.
5. **Real solvers & honest benchmarks:** Never fabricate benchmark or verification numbers.
6. **Conformance coverage:** Any new diagnostic code must be documented in `spec/FEF9_SPEC_1.0.md` and covered by a test in `tests/conformance/`.

## Reporting Issues
Use the templates under `.github/ISSUE_TEMPLATE/` and include the output of `fef9c --version`, your OS, your LLVM version, and a minimal `.fef9` reproducer.
