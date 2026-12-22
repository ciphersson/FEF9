# FEF9 Security Fix Plan

Tracked highest-risk-first remediation plan. Only one phase is executed at a time, stopping for `padayon` approval after each completed phase.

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
- [ ] **Phase 4 (7/10): JSON parser robustness**
- [ ] **Phase 5 (6/10): Safe arena API**
- [ ] **Phase 6 (5/10): CPU feature dispatch**
- [ ] **Phase 7 (4/10): Compiler resource exhaustion and scaling**
- [ ] **Phase 8 (2/10): Linux portability**
- [ ] **Phase 9 (1/10): Speed and benchmark fairness**
