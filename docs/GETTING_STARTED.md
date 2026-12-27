# Getting Started with FEF9 `v1.2.0`

This guide walks you from a fresh clone to compiling, checking, testing, debugging, and bootstrapping **FEF9** (*Frank Edward Forrester 9000*) on Windows, Linux, macOS, and bare-metal Raspberry Pi 4.

---

## 1. Prerequisites

| Tool | Required Version | Purpose |
| --- | --- | --- |
| **Rust (`rustc` / `cargo`)** | 1.80+ (stable) | Builds Stage-0 `fef9c` compiler |
| **LLVM / Clang** | 20.x | `clang`, `ld.lld`, `llvm-objcopy`, `llvm-nm`, `lldb` |
| **Python** | 3.10+ | Runs conformance tests and benchmark harnesses |
| **Git** | Any modern | Optional, used for `fef9c` git dependencies |

### Installing LLVM 20
- **Windows:** Install LLVM 20 to `C:\Program Files\LLVM\bin` (ensure `clang.exe`, `ld.lld.exe`, `llvm-objcopy.exe`, `llvm-nm.exe` are present).
  - *Antivirus note:* Because `cargo test` compiles many unsigned temporary `.exe` files rapidly, Windows Defender or third-party AV may falsely quarantine `C:\Program Files\LLVM\bin\clang.exe`. Add minimal exclusions for `C:\Program Files\LLVM\bin` and your local FEF9 repo directory if this happens.
- **Ubuntu / Debian Linux:** `sudo apt install llvm-20 clang-20 lld-20`
- **macOS (Homebrew):** `brew install llvm`

---

## 2. Build the Stage-0 Compiler (`fef9c`)

```bash
cd fef9c
cargo build --release
./target/release/fef9c --version
```

On Windows PowerShell:

```powershell
cd fef9c
cargo build --release
.\target\release\fef9c.exe --version
```

Expected output:

```text
fef9c 1.2.0
```

No external crates beyond `serde` and `serde_json` are required.

---

## 3. Your First FEF9 Program

Create `hello.fef9`:

```fef9
module app::hello

pub pure fn square(x: i64) -> i64
    effects [no_alloc]
{
    return x * x
}

pub fn main() -> i32
    effects [io]
{
    let val = square(7)
    println_str("Hello from FEF9 v1.2.0!")
    print_i64(val)
    return 0
}
```

Check, lint, build, and run it:

```bash
fef9c check hello.fef9
fef9c lint hello.fef9
fef9c build hello.fef9 --release -o hello
./hello
```

Expected output:

```text
Hello from FEF9 v1.2.0!
49
```

---

## 4. Common CLI Commands

| Command | Description |
| --- | --- |
| `fef9c check <file.fef9> [--format=json] [--mode=bare]` | Lex, parse, monomorphize, type-check, borrow-check, effect-check, and FFI-audit |
| `fef9c lint <file.fef9> [--strict]` | Run canonical style and safety lints (`L0101`-`L0108`) |
| `fef9c fmt <file.fef9> [--check] [--write] [--format=json]` | Format to canonical newline-terminated FEF9 style |
| `fef9c emit-ir <file.fef9> -o out.ll` | Emit LLVM 20 IR without invoking Clang |
| `fef9c build <file.fef9> [--release] [--target-cpu=<CPU>] [--profile-phases] [-g] [-o out]` | Compile to native executable (or ELF + raw binary in `--mode=bare`); x86-64 `--release` defaults to portable `x86-64` with runtime `CPUID`/`XGETBV` SIMD dispatch |
| `fef9c --version` / `-V` / `version` | Print compiler version (`fef9c 1.2.0`) |
| `fef9c run <file.fef9>` | Compile and execute immediately |
| `fef9c test [file.fef9] --check-ub` | Run `@test` functions and UB verifier checks (`E0701`-`E0706`) |
| `fef9c lsp [--effect-inlay-hints]` | Start the JSON-RPC 2.0 Language Server over stdio |
| `fef9c init` / `new` / `add` / `remove` / `update` / `fetch` / `vendor` / `doc` / `publish` | Package & workspace manager commands (`fef9.toml`, `fef9.lock.json`) |

---

## 5. Debugging with CodeView PDB / DWARF v5

Pass `-g` (or `--debug`) to `fef9c build`:

```bash
fef9c build hello.fef9 -g -o hello
```

- **Windows:** Emits `-gcodeview -Wl,/DEBUG` producing a `.pdb`. Inspect with `llvm-pdbutil` or debug with `lldb` (`LLDB_USE_NATIVE_PDB_READER=1 lldb hello.exe`).
- **Linux / macOS / Bare-Metal:** Emits `-gdwarf-5`. Inspect with `readelf --debug-dump=info,line` or debug with `gdb` / `lldb`.

---

## 6. VS Code Extension

The repository ships a complete VS Code extension in `ide/vscode-fef9/` with TextMate syntax highlighting, live diagnostics, hover info, autocomplete, go-to-definition, rename, semantic tokens, format-on-save, and effect inlay hints. See `ide/vscode-fef9/README.md` for installation.

---

## 7. Running Verification Suites

```bash
# Inside fef9c/
cargo test --test fuzz_smoke
cargo test --test integration_tests
./target/release/fef9c test --check-ub

# From repository root
python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c
```

To also verify the Stage-2 self-hosted compiler (`compiler/`) and bit-identical fixed point:

```bash
./fef9c/target/release/fef9c build compiler/main.fef9 --release -o fef9c_stage1
./fef9c_stage1 emit-ir compiler/main.fef9 -o stage2.ll
./fef9c_stage1 build compiler/main.fef9 --release -o fef9c_stage2
./fef9c_stage2 emit-ir compiler/main.fef9 -o stage3.ll
```

Compare SHA-256 hashes of `stage2.ll` and `stage3.ll`. They must match byte-for-byte.
