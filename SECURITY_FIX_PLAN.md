# FEF9 Security Fix Plan

> **IMMUTABLE CORE MANDATE (Always-On Engineering Law):** Every FEF9 design, compiler pass, stdlib API, and security fix must simultaneously uphold:
> 1. **Performance & Lightweight Leadership:** Faster and more lightweight than Fortran, Rust, JavaScript, C++, and Python.
> 2. **#1 LLM Token Efficiency:** The best programming language for LLMs and coding agents, minimizing total end-to-end tokens (minimal boilerplate, zero `unsafe` for common fast patterns, zero manual lifetimes, canonical syntax, clear machine-readable errors).

Tracked highest-risk-first remediation plan. Only one phase is executed at a time, stopping for `padayon` approval after each completed phase.

> **Release Note (`v1.1.0`):** Under SemVer 2.0.0, Phases 1-7 and the intermediate `v1.0.1` security-audit patch are published together as **`v1.1.0`** because this release also adds backward-compatible features (`std::arena`, runtime `CPUID`/`XGETBV` dispatch + `--target-cpu=<CPU>`, `--profile-phases`, `--version`, and `std::json` RFC 8259 validation).

## Phase Checklist

- [x] **Phase 1 (10/10): JSON memory corruption (UAF in `emit_enum_lit`)**
  - **Root cause:** `LlvmEmitter::emit_enum_lit` in `fef9c/src/codegen.rs` moved payload expressions into tagged-union enum slots (`VariantPayload::Tuple` and `VariantPayload::Struct`) without calling `self.mark_moved(...)`. In `User::from_json`, `return Ok(res)` copied `res: User` into `%struct.Result__User__i32`, left `%dflag.res = 1`, and then `Stmt::Return` ran `emit_drops_down_to(0)` which freed `res.name.data` before returning. `String::with_capacity` in `fef9c/std/string.fef9` also omitted initial null termination at byte 0.
  - **Before-fix reproduction:**
    - Linux WSL2 `x86_64-unknown-linux-gnu`: `linux_debug` `100/100` mismatches (`exit=0`, line 5 `b'KX\x8d\x0e'`), `linux_release` `100/100` mismatches (`exit=0`, line 5 `b'\x86!\x13$'`).
    - Windows `x86_64-pc-windows-msvc`: deterministic heap-reuse clobber test printed `CLOBBER_111111` instead of `Ada "Lovelace"`.
    - Emitted IR (`User__from_json`): `load %struct.User, ptr %res.30` followed immediately by `call void @String__drop(ptr %dfld.68)` before `ret %struct.Result__User__i32`.
  - **Fix applied:** Called `self.mark_moved(arg_e)` / `self.mark_moved(fexpr)` for droppable payloads in `emit_enum_lit` (`fef9c/src/codegen.rs`) and initialized `ptr_write_u8(buf, 0, 0)` in `String::with_capacity` (`fef9c/std/string.fef9`).
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `3.51s`).
    - `cargo build --release`: passed (`0` warnings, `21.68s`).
    - `cargo test --test integration_tests`: `64/64` passed (`17.99s`), including `phase1_json_user_roundtrip_no_uaf_debug_release_and_heap_reuse` (IR assertion + Windows 100/100 debug + 100/100 release + heap-reuse clobber + struct-variant enum move, full stdout, empty stderr, exit `0`).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`5.07s`).
    - Linux WSL2 `x86_64-unknown-linux-gnu`: `linux_debug` `0/100` mismatches, `linux_release` `0/100` mismatches (byte-exact stdout, empty stderr, exit `0`).
- [x] **Phase 2 (9/10): Safety checker hole (`--check-ub`)**
  - **Before-fix reproduction:** Under `--check-ub`, all three Phase 1 UAF-style fixtures exited `0` silently while reading freed heap memory: `dangling_slice_println_and_index` (`Ada "Lovelace"\n65`), `str_slice_from_raw_freed` (`A`), and `memcmp_and_println_str_freed` (`A`).
  - **Root cause:** `--check-ub` in `fef9c/src/codegen.rs` left `str_slice_from_raw`, `slice_from_raw__<T>`, `print_str_slice`/`println_str_slice`, `print_str`/`println_str`/`cstr_len`, `memcmp_bytes`, slice/`&str` indexing (`Expr::Index`), and `hash_key__String`/`hash_key__StrSlice` uninstrumented. In addition, the shadow heap table (`4096` slots) did not clamp `@__fef9_ub_count` before scanning and did not poison freed buffers.
  - **Fix applied:** Upgraded the shadow table to `65536` slots with clamped `@__fef9_ub_count` scans, poisoned quarantined freed buffers (`0xDE`) in `@__fef9_ub_free` and `@__fef9_ub_realloc`, added `@__fef9_ub_check_slice`, `@__fef9_ub_check_write_slice`, and `@__fef9_ub_check_live_bounds`, and instrumented all 7 unguarded read/slice/string/hash paths (managed `--check-ub` only; zero release overhead verified).
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `3.80s`).
    - `cargo build --release`: passed (`0` warnings, `22.44s`).
    - `cargo test --test integration_tests`: `65/65` passed (`17.92s`), including `phase2_check_ub_catches_dangling_slices_freed_strings_and_zero_false_positives` (10/10 trap cases exit `102` with exact `[UB E0701]`/`[UB E0702]`, Phase 1 JSON roundtrip + empty/cleared `String` + empty `Vec` slice pass cleanly under `--check-ub`, and `--release` emits zero `@__fef9_ub_` symbols).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`4.98s`).
    - `fef9c.exe test --check-ub`: `4/4` passed.
    - Zero false-positive sweep under `--check-ub`: `9/9` passed (`hello`, `crypto_net_demo`, and all 7 positive managed conformance files, exit `0`).
    - `python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c.exe`: `54/54` passed (`0` failed).
- [x] **Phase 3 (8/10): `String`, `Vec`, and `HashMap` ownership**
  - **Before-fix reproduction:**
    - `HashMap<String, i64>` trapped under `--check-ub` with `exit=102`: `[UB E0701] Double-free detected` after inserting and calling `get` twice on the same key.
    - `fef9c check` silently accepted use-after-move on `String` (`exit=0`, `ok: true`) and mutation of `String` while a derived `as_str()` slice was still live (`exit=0`, `ok: true`).
  - **Root causes:**
    - `HashMap::{grow,insert,get,remove}` in `fef9c/std/collections.fef9` copied stored keys/values into local variables (`cur_k`, `k`, `v`), triggering spurious `Drop` on stored buffers; `HashMap::insert` had an unbounded probe loop on tombstone saturation and lacked `clear()`; `Vec::{clear,drop}`, `HashMap::{drop,remove,insert}`, and `Box::drop` did not drop contained droppable elements.
    - `ptr_write__` in `fef9c/src/codegen.rs` did not call `self.mark_moved(...)` on moved values, and there was no `drop_in_place::<T>(p)` generic builtin.
    - `fef9c/src/borrowck.rs` did not register variables initialized from `Call`/`MethodCall` returning owned structs (`String`, `Vec`, `HashMap`, `Box`), did not record shared loans on derived slices (`as_str`, `as_slice`, `as_cstr`, `as_ptr`, `Expr::Slice`), and did not reject mutating collection methods or moves while borrowed.
  - **Fix applied:** Added `drop_in_place::<T>(p)` (`monomorph.rs`, `typeck.rs`, `codegen.rs`) and `mark_moved` in `ptr_write__`; rewrote `HashMap` and `Vec`/`Box` drop/clear/grow/insert/get/remove in `fef9c/std/collections.fef9` (zero spurious local copies, bounded tombstone-safe probing, full element dropping, added `HashMap::clear`); closed owned-return, derived-slice loan, mutating-method, and borrowed-move holes in `fef9c/src/borrowck.rs`.
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `3.49s`).
    - `cargo build --release`: passed (`0` warnings, `21.85s`).
    - `cargo test --test integration_tests`: `66/66` passed (`19.27s`), including `phase3_string_vec_hashmap_ownership_stress_and_borrowck` (7 negative borrowck checks `E0403`/`E0402`/`E0404` + NLL positive + full runtime stress under `--check-ub`, debug, and release across edge lengths `[0, 1, 5, 6, 7, 14, 15, 16, 31, 32, 64]`, nested collections, structs, returns, `clear`/reuse, and 32 tombstone insert/remove cycles, exact stdout, empty stderr, exit `0`).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`5.16s`).
    - `python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c.exe`: `54/54` passed (`0` failed).
- [x] **Phase 4 (7/10): JSON parser robustness**
  - **Before-fix reproduction:** Running `User::from_json(raw)` on 11 malformed inputs accepted all 11/11 silently: `trailing_data`, `duplicate_key`, `bad_escape` (`\q`), `lone_surrogate` (`\uD800`), `huge_i64_overflow` (`99999999999999999999999` wrapped silently to `200376420520689663`), `trailing_comma`, `missing_comma`, `nested_unknown_obj` (`__fef9_json_skip_value` stopped at inner `}` and corrupted `id` to `0`), `malformed_unknown`, `control_char_in_str`, and `invalid_utf8`. Neither parser enforced nesting depth or input size limits.
  - **Root causes:**
    - `fef9c/src/reflection.rs`: `__fef9_json_read_string` did not reject unescaped control bytes `< 0x20`, invalid UTF-8, bad escapes, or lone surrogates; `__fef9_json_read_i64` used unchecked signed arithmetic without leading-zero or delimiter checks; `__fef9_json_read_f64` omitted exponents, overflow/NaN checks (and `codegen.rs` emits `fcmp one` for float `!=`, so `(val - val) != 0.0` missed `Inf`); `__fef9_json_read_bool` omitted trailing delimiter checks; `__fef9_json_skip_value` scanned naively to `,`/`}` instead of parsing nested containers; synthesized `from_json` lacked comma-state validation, duplicate-key tracking, narrow integer bounds checks, trailing-data checks, and depth/size limits.
    - `fef9c/std/json.fef9`: `json_skip_string` skipped `\u` blindly without hex, UTF-8, control-char, or surrogate validation; `json_parse_i64` used unchecked signed accumulation without delimiter or negative-length guards; there was no iterative `json_validate` / `json_validate_bytes` validator.
    - **Bonus compiler layout bug discovered by Phase 4's `Metrics` struct test (`fef9c/src/codegen.rs`):** `type_size_bytes` computed struct size as an unaligned sum (`8 + 1 + 1 + 8 + 1 = 19` for `Metrics { score: f64, small: u8, tiny: i8, bigu: u64, ok: bool }`) instead of LLVM ABI aligned layout (`32` bytes, `ok` at offset `24`), causing `%struct.Result__Metrics__i32 = type { i64, [24 x i8] }` to overflow the payload slot and corrupt `m.ok`.
  - **Documented parser limits & error codes (`Result<T, i32>` / `json_validate`):**
    - `JSON_MAX_DEPTH = 64` (iterative fixed `u8[64]` stack, zero recursion)
    - `JSON_MAX_INPUT_BYTES = 16777216` (16 MiB)
    - `0` = valid (`json_validate` / internal skipper), `1` = expected `{` / invalid root, `2` = unexpected EOF / unterminated container, `3` = invalid string (unterminated, control byte `< 0x20`, invalid UTF-8, bad escape, bad `\uXXXX`, lone surrogate), `4` = expected `:` after key, `5` = invalid value (bad bool/null/number, leading zero, overflow/NaN/Inf, narrow-int range error, bad suffix), `6` = malformed comma or missing delimiter, `7` = duplicate object key (including decoded `\uXXXX`, top-level and nested objects in `@json`), `8` = nesting depth exceeded (`> 64`), `9` = trailing non-whitespace data, `10` = input size exceeded (`> 16 MiB` or negative length).
  - **Fix applied:**
    - `fef9c/src/monomorph.rs`: auto-inject `std::collections` when `@json` is used (for duplicate-key `HashMap<String, i64>`) and assert `json_derive_helpers_source()` parses with zero errors.
    - `fef9c/src/reflection.rs`: full RFC 8259 + RFC 3629 UTF-8 string decoding, strict escapes + surrogate pairs, `u64` overflow-safe `[i64::MIN, i64::MAX]` parsing (safe under `--check-ub`), exponent + `fcmp oeq`-safe Inf/NaN checks in `__fef9_json_read_f64` (also catching 400-digit integer-part overflow), delimiter checks on bool/numbers, iterative depth-bounded `__fef9_json_skip_value` with nested duplicate-key detection, strict comma/trailing-data/size/depth/narrow-int-range checks in `synthesize_json_methods`, and `\b`/`\f`/`\u00XX` escaping in `__fef9_json_push_escaped`. Preserved `res`/`key` locals and single `return Ok(res)` for Phase 1 IR assertions.
    - `fef9c/std/json.fef9`: preserved existing `json_skip_ws`, `json_skip_string`, `json_parse_i64` signatures with full hardening, added `json_max_depth()`, `json_max_input_bytes()`, `json_validate_bytes(buf, len)`, and `json_validate(raw)`.
    - `fef9c/src/codegen.rs`: added `type_align_bytes` and fixed `type_size_bytes` to compute ABI aligned struct offsets + tail padding (respecting `@packed` and `@packed` bitfield structs). Verified `%struct.Result__Metrics__i32 = type { i64, [32 x i8] }`.
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `4.50s`).
    - `cargo build --release`: passed (`0` warnings, `24.81s`).
    - IR layout check: `VERIFIED: %struct.Result__Metrics__i32 = type { i64, [32 x i8] }`.
    - `cargo test --test integration_tests`: `67/67` passed (`26.38s`), including `phase4_json_parser_robustness_limits_and_fuzz` (all 11 prior failures, 25+ adversarial cases, `i64::MIN`/`i64::MAX`, `f64` exponents/overflow, narrow int bounds, valid & invalid UTF-8/surrogates, depth `64` ok vs `65`/`500` `Err(8)`, `16 MiB + 1` `Err(10)`, roundtrip control/UTF-8, `std::json`, and 500 seeded fuzz inputs under `--check-ub`, debug, and release, exact stdout `FAILS=0\nPHASE4_OK\n`, empty stderr, exit `0`).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`9.11s`).
    - `python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c.exe`: `54/54` passed (`0` failed).
- [x] **Phase 5 (6/10): Safe arena API**
  - **Before-fix reproduction:**
    - `use std::arena` / `Arena::<i64>::with_capacity(8)`: failed (`exit=1`, `E0201: Unexpected top-level token Arena` because `arena` was lexed as keyword `TokKind::Arena`, plus `E0312: Unknown generic type Arena`).
    - Scoped `arena pool(size: 64)` overflow (`alloc(48)` + `alloc(48)`): printed `SILENT_WRAP_CLOBBER` and exited `0` even under `--check-ub` (silent wrap to offset `0`).
    - Scoped `arena pool(size: 1_kb) { return 0 }`: emitted `hasCalloc=True hasFree=False` (memory leak on early return).
    - Returning `pool.alloc(size: 16, align: 8)` out of `escape() -> ptr`: passed `fef9c check --format=json` with `ok: true`, `exit=0` (no `E0404` escape rejection).
  - **Root causes:**
    - No safe, documented `std::arena` library existed, and `frontend.rs` rejected `arena` as a segment in `module`/`use` paths.
    - `codegen.rs` freed scoped `arena` backing buffers only on fallthrough (not via `drop_scopes` on early `return`/`break`/`?`), and silently wrapped to offset `0` on overflow even under `--check-ub`.
    - `borrowck.rs` did not track active scoped arena allocations for `E0404` escape checking, did not register `Arena`/`ByteArena` as move-tracked owned types, and did not track `slice` / `reset` / `alloc` loans; it also treated value-handle structs like `ArenaRef<T>` and `ArenaBytes` as move-only.
    - `typeck.rs` had no compile-time check preventing copying droppable `T` out of `Arena<T>` (`E0407`), and `monomorph.rs`/`codegen.rs` lacked `needs_drop::<T>()` and `arena_trap`.
  - **Safe Arena Contract (`fef9c/std/arena.fef9`, zero `unsafe` for callers):**
    - **Allocation:** Contiguous aligned slab; O(1) growing `Arena::alloc` (preserves indices & `gen` across grow), fixed-capacity non-reallocating `Arena::try_alloc` and `ByteArena::alloc_bytes` (return `None` when full, never wrap).
    - **Reset:** O(1) for POD types via compile-time `needs_drop::<T>()`; runs `drop_in_place::<T>` over `[0..len)` for droppable `T`; resets `len`/`cursor` to `0` and bumps 32-bit `gen` (skipping `0`).
    - **Lifetime & post-reset safety:** Compile-time `E0402` (slice borrow across `reset`/`alloc`), `E0403` (use-after-move of `Arena`/`ByteArena`), `E0404` (scoped arena pointer or slice escape), `E0407` (copying droppable `T` out via `get`/`get_checked`); runtime generational handles (`ArenaRef<T>` Copy 8B handle, `ArenaBytes` Copy handle) make post-reset `get`/`read_u8` return `None`, `set`/`write_u8` return `false`, and `*_checked`/`slice` trap `[ARENA E0707]` (exit `102` managed, `llvm.trap()` bare). `Drop` frees original `raw_buf` exactly once on scope exit or early return.
    - **Alignment:** Validates power-of-two alignment (trapping `[ARENA E0708]` exit `102` on invalid align); over-allocates `cap * stride + align_bytes` so `data` and every slot satisfy `addr % align_bytes == 0` while freeing `raw_buf` stays `--check-ub` provenance-clean.
  - **Files changed/added:**
    - `fef9c/std/arena.fef9` (new pure-FEF9 generational `Arena<T>`, `ArenaRef<T>`, `ByteArena`, `ArenaBytes`)
    - `fef9c/src/frontend.rs`, `fef9c/src/monomorph.rs`, `fef9c/src/typeck.rs`, `fef9c/src/borrowck.rs`, `fef9c/src/codegen.rs`, `fef9c/src/lsp.rs`
    - `fef9c/tests/integration_tests.rs` (`phase5_safe_arena_api_alignment_reset_borrowck_and_ub`)
    - `benchmark_unbiased/v06_ergonomics/binary_trees_safe_arena.fef9` (new zero-`unsafe` benchmark variant)
    - `SECURITY_FIX_PLAN.md`, `plan3_v0.7.md` (immutable core mandate added)
  - **Benchmark comparison (depth 18 `binary_trees`, 3 warmups + 10 interleaved rounds, `--release`, identical SHA-256 `11c9dec98838825b`):**
    - `raw_scoped_arena` (`binary_trees.fef9`): median `308.604 ms`, min `301.313 ms`, stdev `5.591 ms`, `146` LOC, `7` `unsafe`, `145,408` B
    - `v06_vec_pool` (`binary_trees_v06.fef9`): median `622.587 ms`, min `615.110 ms`, stdev `37.786 ms`, `72` LOC, `0` `unsafe`, `145,920` B
    - `safe_arena_api` (`binary_trees_safe_arena.fef9`): median `446.078 ms`, min `429.110 ms`, stdev `6.954 ms`, `71` LOC (**2.06x shorter** than raw, **1.40x faster** than `Vec`), `0` `unsafe`, `148,480` B
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `2.55s`).
    - `cargo build --release`: passed (`0` warnings, `24.00s`).
    - `cargo test --test integration_tests`: `68/68` passed (`22.62s`), including `phase5_safe_arena_api_alignment_reset_borrowck_and_ub` (6 compile-time rejections `E0402`/`E0403`/`E0404`/`E0407`, early-return `free` IR assertion, 6 runtime traps exit `102`, alignment `64`/`256`, droppable `Arena<String>`, `ByteArena`, and zero-`unsafe` depth-10 `Arena<Node>` tree across `--check-ub`, debug, and release).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`9.12s`).
    - `python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c.exe`: `54/54` passed (`0` failed).
    - Em/en dash scan across all 11 touched files: `em=0 en=0`.
- [x] **Security Patch `v1.0.1` (Research Exploit Audit & Hardening)**
  - **10-point audit summary:** The submitted research snippet used Rust syntax (`std::alloc`, `std::cell::Cell`, `vec![]`, `println_str!`, `format!`, `Box::from_raw`), which FEF9 does not expose; 5 of the 10 items already had no equivalent vulnerability or were already covered by prior phases, and the audit surfaced 5 real compiler/stdlib hardening gaps now fixed in `fef9c v1.0.1`:
    1. **Test 1 (Global allocator double-free/UAF):** Covered by Phase 2 (`--check-ub` shadow table `E0701`) + Phase 5 (`std::arena`). `v1.0.1` also seals `unsafe` `alloc_bytes`/`free_bytes` inside `no_alloc` functions (`E0503`).
    2. **Test 2 (Overlapping slices):** Shared read-only overlapping slices (`arr[0..3]`, `arr[1..4]`) are memory-safe; mutating while sliced is rejected by `borrowck` (`E0402`).
    3. **Test 3 (Effect bypass via `unsafe {}` in `pure`/`no_alloc`/`no_io`):** **REAL GAP -> FIXED.** `effects.rs` previously allowed `alloc_bytes`, `println_str`, `arena`, FS, and time builtins inside `pure`/`no_alloc`/`no_io` functions (including inside `unsafe {}`). Before fix: `r1 exit=0, ok: true`. After fix: `E0503` (`no_alloc`/`no_io`) and `E0504` (`pure fn`) enforced even inside `unsafe {}`.
    4. **Test 4 (Struct layout / padding):** Covered by Phase 4 ABI alignment fix (`type_align_bytes` + `type_size_bytes`); `v1.0.1` also gates `ptr_read_f32`/`ptr_write_f32`/`ptr_read::<T>`/`ptr_write::<T>`/`drop_in_place::<T>` behind `unsafe {}` (`E0901`). Before fix: `r4 exit=0, ok: true`.
    5. **Test 5 (Custom `impl Drop` field teardown):** **REAL GAP -> FIXED.** `codegen.rs` `emit_drop_value` returned early after calling a custom `impl Drop::drop`, leaking owned fields (before fix: `hasWrapperDrop=True hasInnerStringDrop=False`). Now runs custom `drop` first and then drops droppable fields in reverse declaration order.
    6. **Test 6 (Async / `YieldOnce`):** Single-threaded cooperative stackless state machine; `Cell`/`RefCell` do not exist in FEF9, and cross-thread sharing requires `Send` (`E0505`).
    7. **Test 7 (Generics / trait bounds):** Covered by `monomorph.rs` + `typeck.rs` + `E0312`/`E0313`.
    8. **Test 8 (`Vec` out-of-bounds write / `Vec::set` overwrite leak):** **REAL GAP -> FIXED.** `Vec::set` in `std/collections.fef9` now calls `drop_in_place::<T>` via `needs_drop::<T>()` before overwriting a slot (zero POD overhead).
    9. **Test 9 (`HashMap` negative/positive key handling):** Re-verified in `v1.0.1` regression test (`1, 10, 100, -1, -10, -100`); ownership/tombstone safety fixed in Phase 3.
    10. **Test 10 (String/array slice range beyond end):** **REAL GAP -> FIXED.** `emit_slice` in `codegen.rs` only checked slice bounds when `--check-ub` was enabled (before fix in `--release`: `s[2..999]` printed `997`, `exit=0`). Now unconditionally verifies `lo >= 0`, `lo <= hi`, and `hi <= len` in debug, release, and `--check-ub`, trapping `[UB E0702]` (exit `102` managed, `llvm.trap()` bare).
  - **Version bump:** `fef9c/Cargo.toml` bumped from `1.0.0` to `1.0.1`; `fef9c --version` / `-V` / `version` prints `fef9c 1.0.1`. Docs updated (`SECURITY_FIX_PLAN.md`, `FEF9_DOCUMENTATION.md`, `FEF9_LLM_SPEC.md`, `plan3_v0.7.md`).
  - **Files changed:** `fef9c/Cargo.toml`, `fef9c/src/main.rs`, `fef9c/src/effects.rs`, `fef9c/src/ffi_audit.rs`, `fef9c/src/codegen.rs`, `fef9c/std/collections.fef9`, `fef9c/tests/integration_tests.rs`, `SECURITY_FIX_PLAN.md`, `FEF9_DOCUMENTATION.md`, `FEF9_LLM_SPEC.md`, `plan3_v0.7.md`.
- [x] **Phase 6 (5/10): CPU feature dispatch**
  - **Before-fix reproduction:** Compiling a `matmul_f64` program with `--release` and disassembling via `llvm-objdump -d` showed:
    - `BEFORE_FIX matmul (-march=native): cpuid=0 xgetbv=0 ymm=104 vfmadd=32`
    - `driver.rs` passed `-march=native` unconditionally on Windows `--release`, emitting 256-bit AVX2/FMA (`vfmadd*`) instructions with zero `cpuid`, zero `xgetbv`, and zero AVX1-only or SSE2 fallback kernels (guaranteed `STATUS_ILLEGAL_INSTRUCTION` on Intel i5-2400S Sandy Bridge AVX-only or SSE2-only CPUs).
  - **Root causes:**
    - `fef9c/src/driver.rs` unconditionally passed `-march=native` for Windows `--release` builds.
    - `fef9c/src/codegen.rs` emitted only a single `@__fef9_matmul_f64_simd` / `@__fef9_matmul_f32_simd` kernel using `@llvm.fmuladd.v4f64` / `@llvm.fmuladd.v8f32` without runtime CPUID/XGETBV feature dispatch or fallback kernels.
  - **Fix applied:**
    - `fef9c/src/driver.rs`: changed default x86_64 managed `--release` baseline to portable `-march=x86-64` (SSE2 baseline for general code); added `build_native_with_cpu` and `compile_ir_to_obj_with_cpu` for opt-in `--target-cpu=<CPU>` (keeping legacy signatures backward-compatible).
    - `fef9c/src/main.rs`: added `--target-cpu=<CPU>` CLI flag and documented it in `print_usage()`.
    - `fef9c/src/typeck.rs`: added `cpu_dispatch_tier() -> i32` (`effects [no_alloc]`: `0=sse2`, `1=avx`, `2=avx2_fma`).
    - `fef9c/src/codegen.rs`: added real cached x86_64 `CPUID` + `XGETBV` (`OSXSAVE` + `AVX` + `XCR0[2:1]==0b11` + `FMA` + leaf 7 `AVX2`) dispatcher `@__fef9_cpu_tier()` (`#20`, zero AVX/FMA instructions), managed-only test override `FEF9_FORCE_CPU_TIER` (`0`/`sse2`/`scalar`, `1`/`avx`, `2`/`avx2`/`avx2_fma`) **hard-clamped to `min(req, hw_tier)`** so overrides can never exceed hardware support, and 3-tier multi-versioned kernels for both `matmul_f64` and `matmul_f32`:
      - `_sse2` (`#20`: `"target-features"="-avx,-avx2,-fma"`, scalar/SSE2 `fmul`/`fadd`)
      - `_avx` (`#21`: `"target-features"="+avx,-avx2,-fma"`, 256-bit `ymm` explicit `fmul`/`fadd`, zero FMA, zero AVX2; Intel i5-2400S Sandy Bridge safe)
      - `_avx2_fma` (`#22`: `"target-features"="+avx2,+fma"`, `@llvm.fmuladd.v4f64` / `@llvm.fmuladd.v8f32`)
      - Non-x86_64 targets (e.g., `aarch64`) emit portable `@__fef9_cpu_tier() -> 0` and portable matmul IR with zero x86 asm or attributes.
  - **1024x1024 `matmul_f64` portable `--release` timings (identical `c[0]=28591`, 5 runs each):**
    - `auto` (detected `tier=2`): median `149.14 ms`, min `145.90 ms`
    - `avx2_fma` (`tier=2`): median `141.88 ms`, min `140.56 ms` (zero speed regression vs `143.124 ms` baseline)
    - `avx` (`tier=1`, Sandy Bridge AVX1-safe): median `195.16 ms`, min `192.83 ms` (**2.15x faster** than SSE2)
    - `sse2` (`tier=0`, baseline x86-64): median `420.07 ms`, min `406.77 ms`
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `6.52s`).
    - `cargo build --release`: passed (`0` warnings, `26.54s`).
    - `cargo test --test integration_tests`: `70/70` passed (`29.31s`), including `phase6_cpu_feature_dispatch_cpuid_fallbacks_and_disassembly` (runtime execution across `auto`/`sse2`/`avx`/`avx2_fma` in debug and portable release, `llvm-objdump -d` disassembly assertions proving exact ISA isolation per symbol, explicit `--target-cpu=sandybridge` build/run, and ARM64 isolation check).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`9.42s`).
    - `python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c.exe`: `54/54` passed (`0` failed).
    - Em/en dash scan across all 6 touched files: `em=0 en=0`.
- [x] **Phase 7 (4/10): Compiler resource exhaustion and scaling**
  - **Profiling instrumentation added:** `--profile-phases` CLI flag (in `modules.rs`, `frontend.rs`, `driver.rs`, `main.rs`) emitting JSON breakdown of `lex_ms`, `parse_ms`, `monomorph_ms`, `typeck_ms`, `effects_ms`, `borrowck_ms`, `ffi_audit_ms`, `codegen_ms`, `llvm_opt_ms`, `link_ms`, `total_ms`, `ir_bytes`, `fns_total`, `fns_emitted`.
  - **Bottlenecks identified & fixed:**
    1. **Uneliminated dead private functions (`fef9c/src/codegen.rs`):** All 25,001 functions were emitted to LLVM IR even when only `f_0` and `main` were reachable. Added `compute_reachable_fns` BFS reachability DCE before LLVM (preserving `main`, `kernel_main`, `pub`, `no_mangle`, `export_c`, `@test`, transitive helpers, method candidates, fn-ptr callbacks, and `Drop` on reachable structs). `typeck`, `effects`, `borrowck`, and `ffi_audit` still run on ALL functions first so errors in dead functions are never suppressed.
    2. **Repeated std scans & monomorph cloning (`fef9c/src/monomorph.rs`):** Replaced 5 separate `program_mentions_type_or_json` walks with one single-pass `scan_program_needs` collector and added a fast path returning `Ok(program.clone())` immediately for purely concrete modules with no generics, impls, enums, traits, async, json, closures, generic builtins, or auto-injected std types.
    3. **O(N^2) name lookups (`fef9c/src/effects.rs`):** Replaced `all_fns.iter().any(...)` and `program.extern_fns.iter().any(...)` with O(1) `HashSet<&str>` lookups (`all_fn_names`, `extern_fn_names`).
    4. **Redundant scalar parameter stack traffic & reallocs (`fef9c/src/codegen.rs`, `fef9c/src/frontend.rs`, `fef9c/src/borrowck.rs`):** Added `is_ssa_val` immutable scalar SSA parameter lowering (skipping `alloca`/`store`/`load` when `!emit_debug` and param is never assigned, address-taken, or used as field/index/slice/method receiver), pre-allocated `Lexer::tokenize` and `LlvmEmitter::body` buffers, and short-circuited `expire_dead_loans` when `self.loans.is_empty()`.
  - **BEFORE vs AFTER (median of 3 trials, `fef9c v1.0.1 --release --profile-phases`, identical stdout verified on every row):**
    - `unused n=100` (`out=1`): `fns 101->2`, IR `19.3->0.6 KB`, total `259.9->142.4 ms`
    - `unused n=1000` (`out=1`): `fns 1001->2`, IR `188.8->0.6 KB`, total `238.5->159.7 ms`
    - `unused n=5000` (`out=1`): `fns 5001->2`, IR `946.2->0.6 KB`, `opt 116.2->68.8 ms`, total `334.9->305.8 ms`
    - `unused n=10000` (`out=1`): `fns 10001->2`, IR `1893.0->0.6 KB`, `mono 74.3->16.6 ms`, `opt 189.9->47.0 ms`, total `551.7->283.1 ms`
    - `unused n=25000` (`out=1`): `fns 25001->2`, IR `4747.9->0.6 KB` (**7,913x smaller**), `mono 218.9->38.0 ms` (**5.76x faster**), `tc 239.9->81.9 ms`, `cg 90.2->24.8 ms`, `opt 420.8->67.7 ms` (**6.22x faster**), total `1420.5->614.4 ms` (**2.31x faster**)
    - `used n=100` (`out=4759`): IR `33.0->23.7 KB`, total `152.9->153.3 ms`
    - `used n=1000` (`out=47995`): IR `333.9->241.1 KB`, `mono 12.5->2.0 ms`, total `259.8->234.5 ms`
    - `used n=5000` (`out=243834`): IR `1694.8->1231.0 KB`, `mono 159.6->9.8 ms` (**16.3x faster**), total `1015.9->788.2 ms`
    - `used n=10000` (`out=489604`): IR `3413.1->2485.3 KB`, `mono 127.9->18.7 ms`, total `2074.7->1820.8 ms`
    - `used n=25000` (`out=1224077`): IR `8597.1->6277.8 KB` (**-27.0%**), `mono 319.6->47.0 ms` (**6.80x faster**), `tc 380.9->116.0 ms` (**3.28x faster**), `opt 5646.6->6095.5 ms` (LLVM `-O3` on 25,000 live calls dominates at 90.6%), total `6837.1->6724.3 ms`
  - **Files changed:** `fef9c/src/modules.rs`, `fef9c/src/frontend.rs`, `fef9c/src/driver.rs`, `fef9c/src/main.rs`, `fef9c/src/monomorph.rs`, `fef9c/src/effects.rs`, `fef9c/src/borrowck.rs`, `fef9c/src/codegen.rs`, `fef9c/tests/integration_tests.rs`.
  - **After-fix verification:**
    - `cargo build` (debug): passed (`0` warnings, `7.14s`).
    - `cargo build --release`: passed (`0` warnings, `23.76s`).
    - `cargo test --test integration_tests`: 70/70 existing tests passed (initial run), then `phase7_scaling_dce_ssa_params_and_profile_phases` passed after fixing `fn ssa_mut(mut a: i64)` test syntax (`1.23s`).
    - `cargo test --test fuzz_smoke`: `5,000/5,000` passed (`8.70s`).
    - `python tests/conformance/run_conformance.py --stage0 fef9c/target/release/fef9c.exe`: `54/54` passed (`0` failed).
    - Em/en dash scan across all 10 touched files: `em=0 en=0`.
- [ ] **Phase 8 (2/10): Linux portability**
- [ ] **Phase 9 (1/10): Speed and benchmark fairness**
