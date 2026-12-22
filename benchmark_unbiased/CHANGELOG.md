# FEF9 Benchmark CHANGELOG

Phase 1 competitor code was verified and frozen before any `.fef9` file was written.
All `fef9c` checks, lints, and builds use `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c\target\release\fef9c.exe`.
No files in `fef9c\` or `kernel\` were modified.

## Phase 2 Check and Lint Results (Initial Run)

All 8 initial `.fef9` files passed `fef9c.exe check` (exit 0) and `fef9c.exe lint` (exit 0, 0 findings) on the first attempt:
- `nbody\fef9_ffi\nbody_ffi.fef9`: check exit 0, lint exit 0, 0 findings
- `mandelbrot\fef9\mandelbrot.fef9`: check exit 0, lint exit 0, 0 findings
- `binary_trees\fef9\binary_trees.fef9`: check exit 0, lint exit 0, 0 findings
- `matrix_multiply\fef9\matrix_multiply.fef9`: check exit 0, lint exit 0, 0 findings
- `matrix_multiply\fef9_intrinsic\matrix_multiply_intrinsic.fef9`: check exit 0, lint exit 0, 0 findings
- `file_word_count\fef9\file_word_count.fef9`: check exit 0, lint exit 0, 0 findings
- `json_parse\fef9\json_parse.fef9`: check exit 0, lint exit 0, 0 findings
- `correctness_traps\fef9\correctness_traps.fef9`: check exit 0, lint exit 0, 0 findings, `test --check-ub` exit 0 (2/2 passed)

## Real `fef9c` Bugs and Findings Uncovered (Compiler Source NOT Modified)

### Finding 1: Variadic `extern "C"` Call Codegen Bug (`fef9c/src/codegen.rs:1732`)
- **Symptom:** `nbody_ffi.fef9` printed `0.000000000` twice instead of `-0.169075164` and `-0.169083134`.
- **Root cause:** In emitted `nbody_ffi.ll` line 545, `fef9c` declared `declare i32 @printf(ptr, ...)` but emitted a non-variadic call:
  `%call.3 = call i32 @printf(ptr @.str.0, double %ld.2)`
  instead of `call i32 (ptr, ...) @printf(ptr @.str.0, double %ld.2)`.
  On the Windows x64 ABI, variadic calls require floating-point arguments to be mirrored in general-purpose registers (`RDX`), so MSVC `printf` read `0.0` instead of the `double` argument.
- **Minimal reproducer (printed `0.000000000`):**
```fef9
module bug::variadic_call
extern "C" fn printf(fmt: ptr, ...) -> i32
pub fn main() -> i32
    effects [ffi, io]
{
    let x: f64 = -0.169075164
    unsafe {
        printf("%.9f\n", x)
    }
    return 0
}
```
- **Verification of `energy()`:** Replacing `printf` with `print_i64((e * 1000000000.0) as i64)` printed `-169075163` and `-169083133`, confirming `sqrt` and the physics loop computed the exact values.
- **Benchmark workaround (without editing `fef9c`):** Removed `extern "C" fn printf` from `nbody_ffi.fef9` (keeping only `extern "C" fn sqrt`) and added a pure-FEF9 `print_f64_9(v: f64)` formatter using `println_str`.

### Finding 2: Undocumented Column-Major Convention in `matmul_f64` Intrinsic
- **Symptom:** When fed row-major `A` and `B`, `matrix_multiply_intrinsic.fef9` produced:
  - `diag_sum_scaled=258207676` (matched row-major trace)
  - `c00_scaled=251686` (mismatched row-major `261945`)
  - `clast_scaled=252090` (mismatched row-major `244974`)
- **Root cause:** The built-in `@__fef9_matmul_f64_simd` kernel expects column-major matrices. Prior repo tests used matrices filled with all `1.0` values, which hid the layout convention.
- **Benchmark update (appendix only, outside equal-algorithm Tier A table):** Updated `matrix_multiply_intrinsic.fef9` to store `A` and `B` in column-major order (`j * N + i`) and read `C` in column-major order, disclosed explicitly in `RESULTS.md`.

## Phase 2 Revisions Applied
- `nbody\fef9_ffi\nbody_ffi.fef9`: replaced variadic `printf` with pure-FEF9 `print_f64_9(v: f64)` helper; `extern "C"` list is now strictly `[sqrt]`.
- `matrix_multiply\fef9_intrinsic\matrix_multiply_intrinsic.fef9`: switched buffer indexing to column-major to match `@__fef9_matmul_f64_simd`.
- No Phase 1 competitor files were edited.

## v0.5.0 Upgrade (All Findings Resolved, Pure-FEF9 Stdlib Added)

All Phase 1 competitor files (`cpp`, `rust`, `fortran`, `js`, `python`) and `FEF9_Complete_Backup` remained untouched.

### Compiler Upgrades (`fef9c 0.5.0`)
- Fixed variadic `extern "C"` call signature emission in `fef9c/src/codegen.rs` (Win64 `printf("%.9f\n", x)` now prints `-0.169075164` accurately).
- Added entry-block `alloca` hoisting across all functions (`fn_allocas` buffer emitted directly after `entry:`) to unlock full LLVM `mem2reg` SSA promotion.
- Added scientific notation float literals (`1.66e-03`) in `fef9c/src/frontend.rs`.
- Fixed UTF-8 string literal double-encoding bug in `fef9c/src/frontend.rs` (caught by `stdlib_utf8_sort_and_general_regex`; lexer now collects raw `Vec<u8>` bytes and decodes UTF-8 properly).
- Added `sizeof(Type)` AST node (`Expr::SizeOf`) lowered via LLVM `getelementptr` + `ptrtoint`.
- Fixed `matmul_f64` default layout to standard row-major (`matmul_f64_colmajor` also added).
- Added 13 native hardware math builtins: `sqrt`, `rsqrt` (`vrsqrtss` + 2x `f64` Newton-Raphson on x86_64, portable `1.0 / sqrt(x)` elsewhere), `fabs`, `floor`, `ceil`, `sin`, `cos`, `exp`, `log`, `pow`, `fma`, `min_f64`, `max_f64`, plus `-fno-math-errno` in `driver.rs`.
- Added `print_f64_fixed(val, digits)`, `alloc_uninit(size)`, `arena.reset()`, `checked_add_i64(a, b, out_ovf)`, `--check-ub` signed `i64` overflow traps (`E0706`), and managed file I/O builtins (`file_size`, `file_read_all`, `file_write_all`).
- Added auto-resolution for pure-FEF9 standard library modules in `fef9c/std/`: `utf8.fef9`, `sort.fef9`, `regex.fef9` (256-bit char masks, first-byte LUT fast path for fixed unions, lockstep Thompson NFA for quantifiers), and `json.fef9`.
- Added 9 new integration tests (total 31/31 passing, 0 warnings).

### FEF9 Benchmark Updates (v0.5.0)
- `nbody`: added pure-FEF9 Tier A `nbody.fef9` using native `sqrt`, `rsqrt`, and `print_f64_fixed`; updated Tier B `nbody_ffi.fef9` to prove fixed variadic `extern "C" printf`.
- `mandelbrot`: switched to native `file_write_all`, `alloc_uninit`, and 8-pixel lockstep iteration (zero `extern "C"`).
- `binary_trees`: switched to built-in `arena` + `arena.reset()` + `sizeof(Node)` (zero `extern "C"`, disclosed).
- `matrix_multiply`: equal-algorithm explicit `i-k-j` loop with `k`-unroll-by-4 and `alloc_uninit` (zero `extern "C"`); appendix `matrix_multiply_intrinsic.fef9` now uses fixed row-major `matmul_f64`.
- `file_word_count` and `json_parse`: switched to native `file_read_all` (zero `extern "C"`).
- `regex_dna`: added pure-FEF9 `regex_dna.fef9` using `std::regex` (zero `extern "C"`).
- `correctness_traps`: switched to native `file_read_all`, `checked_add_i64`, `std::utf8`, and `std::sort` (zero `extern "C"`).
