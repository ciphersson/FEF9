# FEF9 Explicit Boundary Contracts (`3.24`)

This document specifies the normative boundary contract rules for `unsafe { ... }` blocks, raw pointers, memory-mapped I/O (MMIO), and C/OS FFI in FEF9 (`.fef9` and `.f9` modules).

## 1. Core Principle: Safe Core, Auditable Edge

Keep business logic, parsing, cryptography, and numeric computation inside safe pure-FEF9 functions (`effects [no_alloc]` or `effects [alloc]`). Isolate every low-level memory, MMIO, or C ABI interaction inside minimal private or well-contracted wrapper functions that declare exact capabilities and document their invariants directly above each boundary site.

## 2. Diagnostic Codes & Enforcement

| Code | Stage | Trigger | Fix |
| --- | --- | --- | --- |
| `E0901` | `ffi_audit` | `extern "C"` call, MMIO op, raw pointer intrinsic, or `ptr_to_u64(&x)` outside `unsafe { ... }` | Wrap the operation in `unsafe { ... }` |
| `E0902` | `ffi_audit` | Function calls an `extern "C"` symbol without declaring `effects [ffi]` | Add `ffi` to `effects [...]` |
| `E0903` | `lockfile` | SHA-256 mismatch or missing entry during `--locked` build | Verify sources and refresh `fef9.lock.json` |
| `E0904` | `ffi_audit` (`--strict`) | `unsafe { ... }` block missing an immediate `// SAFETY:` or `// CONTRACT:` comment | Add `// SAFETY: <invariant>` immediately above `unsafe {` |
| `E0905` | `ffi_audit` (`--strict`) | `extern "C" fn` missing an immediate `// FFI:`, `// SAFETY:`, or `// CONTRACT:` comment | Add `// FFI: <ABI contract>` immediately above `extern "C" fn` |
| `E0701`-`E0706` | `ub_verifier` | Runtime heap UAF, OOB, uninit read, overlapping `&mut`, unaligned MMIO, signed `i64` overflow | Verify with `fef9c test --check-ub` |

## 3. Required Comment Contract Format

When running `fef9c audit --strict`, every boundary site must carry a contiguous `//` comment immediately above it:

- **`extern "C" fn` declarations:** Begin the comment with `// FFI:`, `// SAFETY:`, or `// CONTRACT:`, stating nullability, buffer lengths, ownership transfer, and thread safety.
- **`unsafe { ... }` blocks:** Begin the comment with `// SAFETY:` or `// CONTRACT:`, stating why pointer validity, alignment, bounds, and aliasing invariants hold (and link them to `pre { ... }` checks where applicable).

```fef9
// FFI: POSIX/Win32 C ABI; `s` must be a valid NUL-terminated buffer.
extern "C" fn puts(s: ptr) -> i32

pub fn safe_read_byte(buf: ptr, len: i64, idx: i64) -> u8
    effects [no_alloc]
    pre { idx >= 0 && idx < len }
{
    // SAFETY: `pre` guarantees `0 <= idx < len`; caller supplies live `buf` of length `len`.
    unsafe { return ptr_read_u8(buf, idx) }
}
```

## 4. Bare-Metal & MMIO Rules (`--mode=bare`)

- Bare-metal kernels (`kernel/`, `corpus/bare_metal/`) must pass `fef9c check --mode=bare` (`E0501` forbids `std::*` and OS effects).
- Every MMIO read/write helper should:
  1. Declare `effects [hw_io]`.
  2. Enforce alignment via `pre { (addr & 3) == 0 }` for 32-bit registers (`E0705`).
  3. Document register address, side effects, and barrier requirements (`dsb`/`wfe`) inside `// SAFETY:`.

## 5. Module File Extensions (`.fef9` and `.f9`)

FEF9 resolves submodules using `{name}.fef9`, `{name}/mod.fef9`, `{name}.f9`, and `{name}/mod.f9`. Security and bare-metal reference modules such as `libfef9_sec_core.f9` and `fef9_recon.f9` obey identical parser, type-checker, effect-checker, borrow-checker, and `fef9c audit --strict` rules.

## 6. CLI Audit Command

```text
fef9c audit <file.fef9|.f9> [--strict] [--mode=bare] [--format=json]
```

JSON output (`schema_version: "1.0"`) reports:
- `capability_summary`: `total_fns`, `safe_fns`, `unsafe_fns`, `unsafe_block_count`, `extern_count`, `raw_op_count`, `effects_used`, `undocumented_unsafe_count`, `undocumented_extern_count`, `strict_clean`.
- `extern_imports[]`: Exact `file:line:col`, parameter count, return type, variadic flag, and contract comment.
- `unsafe_blocks[]`: Enclosing function, visibility, effects, `pre` presence, `file:line:col`, `raw_ops_inside`, and safety comment.
- `raw_ops[]`: Every `extern_c`, `mmio`, `raw_ptr`, and `alloc_raw` call site with `in_unsafe` and `file:line:col`.
- `errors[]`: Enriched diagnostics with spans and concrete `fix` patches.
