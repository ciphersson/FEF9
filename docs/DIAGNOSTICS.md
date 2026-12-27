# FEF9 Diagnostic & Lint Code Reference (`v1.2.1`)

Every diagnostic emitted by `fef9c` has a stable code, compiler stage, severity, message, and exact `file:line:col` span (where applicable). Every code below is verified by `tests/conformance/` and `conformance_suite_spec_1_0_stage0_and_stage2`.

## I/O & Toolchain (`E00xx`)
- `E0001`: Source/output file I/O failure (missing entry or `include` file).
- `E0099`: Internal codegen, link, or test runner failure.

## Lexer (`E01xx`)
- `E0101`: Unexpected character.
- `E0102`: Unterminated nested block comment.
- `E0103`: Unterminated character literal.

## Parser (`E02xx`)
- `E0201`-`E0234`: Syntax errors with multi-error recovery across top-level declarations, generics, traits, impls, structs, enums, consts, statics, modules, and delimiters.

## Type Checker & Monomorphizer (`E03xx`)
- `E0301`: Duplicate function definition.
- `E0302`: Undefined variable.
- `E0303`: Undefined function or method.
- `E0304`: Argument count mismatch.
- `E0305`: Assignment or expression type mismatch.
- `E0306`: Undefined struct, enum, field, or variant.
- `E0307`: Invalid index or slice target.
- `E0308`: Assignment to immutable binding.
- `E0309`: Return type mismatch.
- `E0310`: Matrix `@` dimension mismatch.
- `E0311`: Unsatisfied trait bound.
- `E0312`: Generic parameter arity or inference error.
- `E0313`: Infinite recursive generic instantiation (depth limit).
- `E0314`: Non-exhaustive `match` expression.
- `E0315`: Invalid `?` error-propagation usage.
- `E0316`: Private item or field visibility violation.

## Borrow Checker (`E04xx`)
- `E0401`: Manual lifetime annotation (`<'a>`) permanently forbidden.
- `E0402`: Conflicting overlapping borrow.
- `E0403`: Use after move.
- `E0404`: Returning dangling reference to local stack variable or assigning inner-scope borrow into longer-lived binding.
- `E0405`: Storing local borrow into `static` global or escaping target.
- `E0406`: Dynamic index aliasing conflict (`&mut arr[i]`, `&mut arr[j]`).
- `E0407`: CFG conditional move or move inside loop without reinitialization.
- `E0408`: Variance violation (passing shorter-lived borrow alongside `&mut <ref_slot>`).
- `E0409`: Borrowed reference or slice field forbidden inside user `struct` (use owned data, `i64` index, or `ArenaRef<T>`; raw `ptr` stays allowed).
- `E0410`: `async fn` cannot hold borrowed reference across `.await`.
- `E0411`: Closure captures by value and cannot mutate an outer captured binding.

## Effects & Isolation (`E05xx`)
- `E0501`: OS module or forbidden effect used in `--mode=bare`.
- `E0502`: Project `fef9.toml` effect ceiling exceeded.
- `E0503`: Missing callee or builtin effect in caller's `effects [...]`.
- `E0504`: `pure fn` violates purity.
- `E0505`: Missing `concurrent` effect or non-`Send`/`Sync` capture.

## Runtime Contracts (`E06xx`)
- `E0601`: Precondition (`pre { ... }`) failed.
- `E0602`: Postcondition (`post(res) { ... }`) failed.

## Undefined Behavior Verifier (`E07xx`, active under `--check-ub`)
- `E0700`: Generic UB trap fallback.
- `E0701`: Null dereference, heap use-after-free, or double-free.
- `E0702`: Out-of-bounds array, slice, `&str`, matrix, or heap allocation access.
- `E0703`: Read of uninitialized memory.
- `E0704`: Overlapping exclusive / `noalias` aliasing violation.
- `E0705`: Unaligned MMIO register access.
- `E0706`: Signed `i64` arithmetic overflow.
- `E0707`: Generational arena use-after-reset or out-of-bounds handle access (`[ARENA E0707]`, exit `102` managed / `llvm.trap()` bare).
- `E0708`: Invalid non-power-of-two arena alignment (`[ARENA E0708]`, exit `102` managed / `llvm.trap()` bare).

## Compile-Time Evaluation (`E08xx`)
- `E0801`: Forbidden effect during compile-time evaluation.
- `E0802`: Comptime step limit exceeded.
- `E0803`: Comptime function not found.
- `E0807`: Unsupported operation in comptime evaluator.

## FFI & Lockfile Integrity (`E09xx`)
- `E0901`: `extern "C"`, raw pointer op, or MMIO outside `unsafe { ... }`.
- `E0902`: `extern "C"` call missing `effects [ffi]`.
- `E0903`: `fef9.lock.json` SHA-256 mismatch.

## Modules & Package Manager (`E10xx`)
- `E1001`: Circular module or `include` dependency.
- `E1002`: Dependency exceeded `max_effects` sandbox in `fef9.toml`.
- `E1003`: Package checksum or lockfile mismatch.
- `E1004`: SemVer dependency resolution conflict.
- `E1005`: Missing `mod` declaration or package error.

## Linter (`L01xx`)
- `L0101`: Function name should use `snake_case` (warning).
- `L0102`: Public function missing explicit `effects [...]` (warning).
- `L0103`: `pure fn` declares impure effect (error).
- `L0104`: Unreachable `match` arm after catch-all pattern (warning).
- `L0105`-`L0108`: Canonical zero-entropy style lints enforced with `fef9c lint --strict` (canonical formatting, explicit types/effects, redundant boolean comparisons).
