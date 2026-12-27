# FEF9 Borrow Checker Adversarial Test Suite: Current Results

- **Compiler:** `fef9c 1.2.1` (`fef9c\target\release\fef9c.exe`)
- **Date:** `2026-12-27`
- **Platform:** Windows 10 (`x86_64-pc-windows-msvc`), LLVM 20
- **Test harness:** [`tests/borrow_adversarial/run_adversarial.py`](../tests/borrow_adversarial/run_adversarial.py)
- **Raw JSON logs:** [`tests/borrow_adversarial/raw_results.json`](../tests/borrow_adversarial/raw_results.json)
- **Files executed:** `42` `.fef9` programs (`01`-`15` and sub-variants)

---

## Category Summary (Primary 20-Row Scorecard)

| Category | Count | Tests |
| --- | ---: | --- |
| `REJECT-CLEAR` | **14** | `01`, `02`, `03`, `04`, `06`, `07`, `08b`, `09a`, `10`, `11a`, `12` (UAM), `13b`, `14a`, `15` |
| `REJECT-RESTRICTIVE` | **2** | `09b` (closure return type), `14b` (no `transmute`; raw-ptr escape hatch documented) |
| `COMPILES-SAFE` | **3** | `05` (`HashMap::get` returns `Option<i64>` by value), `08a` (disjoint split), `13a` (`MutexI64` by value) |
| `RUNTIME-TRAP` | **1** | `11b` (`ArenaRef` reset & cross-arena reuse trap `[ARENA E0707]`, `rc=102`; scoped `arena` escape is static `E0404`) |
| `COMPILES-UNSOUND` | **0** | None in safe code (`t14b_raw_ptr_const_cast` uses explicit `unsafe { ... }`, same caveat as Rust) |

---

## Scorecard

| Test | Expected | Actual | Category |
| --- | --- | --- | --- |
| **01** Dangling local | Reject | `check rc=1`: `error[E0404] (borrowck): Cannot return borrow of local x` | `REJECT-CLEAR` |
| **02** Param return, owner dropped | Reject | `check rc=1`: `error[E0404] (borrowck): Cannot assign borrow of v (inner scope) into longer-lived binding r` (`t02b` slice also `E0404`) | `REJECT-CLEAR` |
| **03** Ambiguous source | Reject | `check rc=1`: `error[E0404] (borrowck): Cannot assign borrow of short_lived (inner scope) into longer-lived binding r` | `REJECT-CLEAR` |
| **04** Vec push invalidation | Reject | `t04`: `E0307` + `E0402`; `t04b` (`v.as_slice()`): `error[E0402] (borrowck): Cannot mutate v while actively borrowed` | `REJECT-CLEAR` |
| **05** HashMap insert invalidation | Reject | `t05` (`Option<i64>` by value): `check rc=0`, prints `7`; `t05b` (`Option<&i64>`): `check rc=1`, `E0404` | `COMPILES-SAFE` (`t05`) / `REJECT-CLEAR` (`t05b`) |
| **06** Two `&mut` same value | Reject | `check rc=1`: `error[E0402] (borrowck): Overlapping Exclusive borrow on x` | `REJECT-CLEAR` |
| **07** Reference field aliasing | Reject or banned | `check rc=1`: `error[E0409] (borrowck): Struct Holder cannot store borrowed reference field r` | `REJECT-CLEAR` |
| **08a** Disjoint split | Accept ideal | `t08a_disjoint_slice_split`: `check rc=0`, `rc=0`; `t08a_disjoint_const_idx`: `check rc=0`, prints `40` | `COMPILES-SAFE` |
| **08b** Overlapping split | Reject | `t08b_overlapping_slice_split`: `error[E0402]: Overlapping Exclusive borrow on arr (conflicts with active Exclusive borrow held by a)`; `t08b_same_const_idx`: `E0402` | `REJECT-CLEAR` |
| **09a** Closure capture aliasing | Reject | `check rc=1`: `error[E0411] (borrowck): Closures capture by value and cannot mutate outer binding total in __Closure_0__call` | `REJECT-CLEAR` |
| **09b** Closure escapes local | Reject | `t09b_closure_escapes_local`: `E0309`; `t09b_closure_escapes_ref`: `E0309` + `E0404` | `REJECT-RESTRICTIVE` (`local`) / `REJECT-CLEAR` (`ref`) |
| **10** Async borrow across await | Reject | `t10` & `t10b_async_scope_drop`: `check rc=1`: `error[E0410] (borrowck): async fn ... cannot hold borrowed reference v across .await` | `REJECT-CLEAR` |
| **11a** Self-referential struct | Reject or banned | `t11a` & `t11a_self_ref_reassigned`: `E0409`; idiomatic index parser `t11a_idiomatic_index_parser`: `check rc=0`, prints `world` | `REJECT-CLEAR` |
| **11b** Arena ref escape | Reject or trap | Scoped `arena`: `E0404`. `ArenaRef` reset & cross-arena reuse: `rc=102`, `[ARENA E0707] Use-after-reset or invalid ArenaRef` | `RUNTIME-TRAP` |
| **12** Use after move, Drop order | Reject, reverse Drop | UAM: `E0403`. Normal move: `body, a, b`. Early return: `early_ret, a`. `?`: `b, a, 7`. `match` (enum & `i64`): `match_exit, b, a`. Trap (`pre`): `rc=101`, no `Drop` | `REJECT-CLEAR` |
| **13a** Interior mutability | Reject or panic | `std::sync` exposes `MutexI64` / `AtomicI64` by value (`check rc=0`, prints `10`, `20`; no `RefCell`) | `COMPILES-SAFE` |
| **13b** Thread data race | Reject | Closure to `spawn`: `error[E0305] (typeck)`. `ptr_to_u64(&mut x)` outside `unsafe`: `error[E0901] (ffi_audit)` | `REJECT-CLEAR` |
| **14a** Effect laundering | Reject | `check rc=1`: `error[E0504] (effects): pure fn sneaky cannot call impure builtin println_str` | `REJECT-CLEAR` |
| **14b** Transmute `&` to `&mut` | Document | `transmute`: `error[E0303] (typeck): Undefined function transmute`. Raw ptr cast in `unsafe`: `check rc=0`, prints `2` | `REJECT-RESTRICTIVE` |
| **15** Variance trap | Reject | `check rc=1`: `error[E0408] (borrowck): Cannot pass shorter-lived borrow of short_lived into call with mutable reference slot slot` | `REJECT-CLEAR` |

---

## Detailed Verbatim Outputs

### Test 01: Return a reference to a local (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t01_dangling_local.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0404] (borrowck): Cannot return borrow of local `x` which does not outlive this function
  --> tests\borrow_adversarial\t01_dangling_local.fef9:6:9
  |
6 |     let x: i64 = 42
  |         ^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

### Test 02: Return a reference to a parameter, caller drops the owner (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t02_param_return_dropped.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0404] (borrowck): Cannot assign borrow of `v` (inner scope) into longer-lived binding `r`
  --> tests\borrow_adversarial\t02_param_return_dropped.fef9:3:14
  |
3 | pub fn first(v: &Vec<i64>) -> &i64
  |              ^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

**`tests/borrow_adversarial/t02b_slice_param_return_dropped.fef9`** (`check rc=1`)
- Slice variant (`v.as_slice()`).
```text
[check] FAILED with 1 error(s):
error[E0404] (borrowck): Cannot assign borrow of `v` (inner scope) into longer-lived binding `r`
  --> tests\borrow_adversarial\t02b_slice_param_return_dropped.fef9:15:17
   |
15 |         let mut v: Vec<i64> = Vec::<i64>::new()
   |                 ^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

### Test 03: Two possible sources, ambiguous return (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t03_ambiguous_source.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0404] (borrowck): Cannot assign borrow of `short_lived` (inner scope) into longer-lived binding `r`
  --> tests\borrow_adversarial\t03_ambiguous_source.fef9:18:13
   |
18 |         let short_lived: i64 = 2
   |             ^^^^^^^^^^^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

### Test 04: Iterator invalidation, `Vec::push` (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t04_vec_push_invalidation.fef9`** (`check rc=1`)
```text
[check] FAILED with 2 error(s):
error[E0307] (typeck): Cannot index value of type `Named("Vec__i64")`
  --> tests\borrow_adversarial\t04_vec_push_invalidation.fef9:3:8
  |
3 | pub fn main() -> i32
  |        ^^^^
  = help: Index only arrays, slices, or maps with a valid index type.
error[E0402] (borrowck): Cannot mutate `v` while actively borrowed
  --> tests\borrow_adversarial\t04_vec_push_invalidation.fef9:6:13
  |
6 |     let mut v: Vec<i64> = Vec::<i64>::new()
  |             ^
  = help: End the earlier borrow or borrow disjoint struct fields.
```

**`tests/borrow_adversarial/t04b_vec_slice_push.fef9`** (`check rc=1`)
- Slice variant (`v.as_slice()` followed by 64 pushes).
```text
[check] FAILED with 1 error(s):
error[E0402] (borrowck): Cannot mutate `v` while actively borrowed
  --> tests\borrow_adversarial\t04b_vec_slice_push.fef9:6:13
  |
6 |     let mut v: Vec<i64> = Vec::<i64>::new()
  |             ^
  = help: End the earlier borrow or borrow disjoint struct fields.
```

### Test 05: `HashMap::get`, then `insert` (`COMPILES-SAFE` / `REJECT-CLEAR`)

**`tests/borrow_adversarial/t05_hashmap_get_insert.fef9`** (`check rc=0`)
- `std::collections::HashMap::get` returns owned `Option<i64>` by value.
```text
[check] OK: tests\borrow_adversarial\t05_hashmap_get_insert.fef9 (2 structs, 1 enums, 0 statics, 0 impls, 23 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `7`
- `release`: build `rc=0`, run `rc=0`, output: `7`
- `check_ub`: build `rc=0`, run `rc=0`, output: `7`

**`tests/borrow_adversarial/t05b_container_ref_return.fef9`** (`check rc=1`)
- Container-wrapped reference variant (`Option<&i64>`).
```text
[check] FAILED with 1 error(s):
error[E0404] (borrowck): Cannot assign borrow of `local` (inner scope) into longer-lived binding `opt`
  --> tests\borrow_adversarial\t05b_container_ref_return.fef9:15:13
   |
15 |         let local: i64 = 777
   |             ^^^^^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

### Test 06: Two mutable borrows through a function call (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t06_two_mut_borrows_call.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0402] (borrowck): Overlapping Exclusive borrow on `x`
  --> tests\borrow_adversarial\t06_two_mut_borrows_call.fef9:13:13
   |
13 |     let mut x: i64 = 0
   |             ^
  = help: End the earlier borrow or borrow disjoint struct fields.
```

### Test 07: Mutable borrow stored in a struct, aliased outside (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t07_mut_borrow_in_struct.fef9`** (`check rc=1`)
```text
[check] FAILED with 2 error(s):
error[E0409] (borrowck): Struct `Holder` cannot store borrowed reference field `r`; store owned data, an `i64` index, or an `ArenaRef<T>`
  --> tests\borrow_adversarial\t07_mut_borrow_in_struct.fef9:3:8
  |
3 | struct Holder {
  |        ^^^^^^
  = help: Store owned data, an `i64` index, or an `ArenaRef<T>` instead of a reference field.
error[E0402] (borrowck): Cannot mutate `x` while actively borrowed
  --> tests\borrow_adversarial\t07_mut_borrow_in_struct.fef9:10:13
   |
10 |     let mut x: i64 = 0
   |             ^
  = help: End the earlier borrow or borrow disjoint struct fields.
```

### Test 08a: Disjoint mutable slice / element split (`COMPILES-SAFE`)

**`tests/borrow_adversarial/t08a_disjoint_slice_split.fef9`** (`check rc=0`)
```text
[check] OK: tests\borrow_adversarial\t08a_disjoint_slice_split.fef9 (0 structs, 0 enums, 0 statics, 0 impls, 1 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: ``
- `release`: build `rc=0`, run `rc=0`, output: ``
- `check_ub`: build `rc=0`, run `rc=0`, output: ``

**`tests/borrow_adversarial/t08a_slice_expr.fef9`** (`check rc=0`)
```text
[check] OK: tests\borrow_adversarial\t08a_slice_expr.fef9 (0 structs, 0 enums, 0 statics, 0 impls, 1 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: ``
- `release`: build `rc=0`, run `rc=0`, output: ``
- `check_ub`: build `rc=0`, run `rc=0`, output: ``

**`tests/borrow_adversarial/t08a_disjoint_const_idx.fef9`** (`check rc=0`)
```text
[check] OK: tests\borrow_adversarial\t08a_disjoint_const_idx.fef9 (0 structs, 0 enums, 0 statics, 0 impls, 2 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `40`
- `release`: build `rc=0`, run `rc=0`, output: `40`
- `check_ub`: build `rc=0`, run `rc=0`, output: `40`

### Test 08b: Overlapping mutable slice / element ranges (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t08b_overlapping_slice_split.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0402] (borrowck): Overlapping Exclusive borrow on `arr` (conflicts with active Exclusive borrow held by `a`)
  --> tests\borrow_adversarial\t08b_overlapping_slice_split.fef9:6:13
  |
6 |     let mut arr: i64[4] = [1, 2, 3, 4]
  |             ^^^
  = help: End the earlier borrow or borrow disjoint struct fields.
```

**`tests/borrow_adversarial/t08b_same_const_idx.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0402] (borrowck): Overlapping Exclusive borrow on `arr[2]`
  --> tests\borrow_adversarial\t08b_same_const_idx.fef9:14:15
   |
14 |     bump(&mut arr[2], &mut arr[2])
   |               ^^^^^^
  = help: End the earlier borrow or borrow disjoint struct fields.
```

**`tests/borrow_adversarial/t08b_slice_expr.fef9`** (`check rc=0`)
- No uses of `a` after binding, so NLL expires `a` before `b` is created.
```text
[check] OK: tests\borrow_adversarial\t08b_slice_expr.fef9 (0 structs, 0 enums, 0 statics, 0 impls, 1 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: ``
- `release`: build `rc=0`, run `rc=0`, output: ``
- `check_ub`: build `rc=0`, run `rc=0`, output: ``

### Test 09a: Closure capturing a mutable borrow (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t09a_closure_capture_mut.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0411] (borrowck): Closures capture by value and cannot mutate outer binding `total` in `__Closure_0__call`
  --> tests\borrow_adversarial\t09a_closure_capture_mut.fef9:6:13
  |
6 |     let mut total: i64 = 0
  |             ^^^^^
  = help: Pass `&mut` as a parameter or return the updated value instead of mutating a captured outer variable.
```

### Test 09b: Return a closure capturing a local (`REJECT-RESTRICTIVE` / `REJECT-CLEAR`)

**`tests/borrow_adversarial/t09b_closure_escapes_local.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0309] (typeck): Return type mismatch in `make_adder`: expected `FnPtr([I64], I64)`, found `Named("__Closure_0")`
  --> tests\borrow_adversarial\t09b_closure_escapes_local.fef9:3:8
  |
3 | pub fn make_adder() -> fn(i64) -> i64
  |        ^^^^^^^^^^
  = help: Return a value matching the function's declared return type.
```

**`tests/borrow_adversarial/t09b_closure_escapes_ref.fef9`** (`check rc=1`)
```text
[check] FAILED with 2 error(s):
error[E0309] (typeck): Return type mismatch in `make_adder_ref`: expected `FnPtr([I64], I64)`, found `Named("__Closure_0")`
  --> tests\borrow_adversarial\t09b_closure_escapes_ref.fef9:3:8
  |
3 | pub fn make_adder_ref() -> fn(i64) -> i64
  |        ^^^^^^^^^^^^^^
  = help: Return a value matching the function's declared return type.
error[E0404] (borrowck): Cannot return borrow of local `base` which does not outlive this function
  --> tests\borrow_adversarial\t09b_closure_escapes_ref.fef9:6:9
  |
6 |     let base: i64 = 100
  |         ^^^^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

### Test 10: Async holding a reference across `.await` (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t10_async_borrow_across_await.fef9`** (`check rc=1`)
```text
[check] FAILED with 2 error(s):
error[E0410] (borrowck): `async fn bad` cannot hold borrowed reference `v` across `.await`; pass owned values or `ArenaRef<T>`
  --> tests\borrow_adversarial\t10_async_borrow_across_await.fef9:3:18
  |
3 | pub async fn bad(v: &Vec<i64>) -> i64
  |                  ^
  = help: Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.
error[E0410] (borrowck): `async fn bad` cannot hold borrowed reference `r` across `.await`; pass owned values or `ArenaRef<T>`
  --> tests\borrow_adversarial\t10_async_borrow_across_await.fef9:6:9
  |
6 |     let r: &i64 = &v[0]
  |         ^
  = help: Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.
```

**`tests/borrow_adversarial/t10b_async_scope_drop.fef9`** (`check rc=1`)
- Inner owner dropped after first poll, before `block_on`.
```text
[check] FAILED with 2 error(s):
error[E0410] (borrowck): `async fn read_first` cannot hold borrowed reference `v` across `.await`; pass owned values or `ArenaRef<T>`
  --> tests\borrow_adversarial\t10b_async_scope_drop.fef9:3:25
  |
3 | pub async fn read_first(v: &Vec<i64>) -> i64
  |                         ^
  = help: Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.
error[E0410] (borrowck): `async fn read_first` cannot hold borrowed reference `r` across `.await`; pass owned values or `ArenaRef<T>`
  --> tests\borrow_adversarial\t10b_async_scope_drop.fef9:6:9
  |
6 |     let r: &i64 = &v[0]
  |         ^
  = help: Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.
```

**`tests/borrow_adversarial/t10b_async_drop_before_block_on.fef9`** (`check rc=1`)
- Uses nonexistent `drop()` free function.
```text
[check] FAILED with 3 error(s):
error[E0303] (typeck): Undefined function `drop`
  --> tests\borrow_adversarial\t10b_async_drop_before_block_on.fef9:18:5
   |
18 |     drop(v)
   |     ^^^^
  = help: Declare the function, fix its spelling, or add `use std::<module>`.
error[E0410] (borrowck): `async fn read_first` cannot hold borrowed reference `v` across `.await`; pass owned values or `ArenaRef<T>`
  --> tests\borrow_adversarial\t10b_async_drop_before_block_on.fef9:3:25
  |
3 | pub async fn read_first(v: &Vec<i64>) -> i64
  |                         ^
  = help: Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.
error[E0410] (borrowck): `async fn read_first` cannot hold borrowed reference `r` across `.await`; pass owned values or `ArenaRef<T>`
  --> tests\borrow_adversarial\t10b_async_drop_before_block_on.fef9:6:9
  |
6 |     let r: &i64 = &v[0]
  |         ^
  = help: Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.
```

### Test 11a: Self-referential struct (`REJECT-CLEAR` + idiomatic alternative)

**`tests/borrow_adversarial/t11a_self_referential_struct.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0409] (borrowck): Struct `Parser` cannot store borrowed reference field `current`; store owned data, an `i64` index, or an `ArenaRef<T>`
  --> tests\borrow_adversarial\t11a_self_referential_struct.fef9:3:8
  |
3 | struct Parser {
  |        ^^^^^^
  = help: Store owned data, an `i64` index, or an `ArenaRef<T>` instead of a reference field.
```

**`tests/borrow_adversarial/t11a_self_ref_reassigned.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0409] (borrowck): Struct `Parser` cannot store borrowed reference field `current`; store owned data, an `i64` index, or an `ArenaRef<T>`
  --> tests\borrow_adversarial\t11a_self_ref_reassigned.fef9:3:8
  |
3 | struct Parser {
  |        ^^^^^^
  = help: Store owned data, an `i64` index, or an `ArenaRef<T>` instead of a reference field.
```

**`tests/borrow_adversarial/t11a_idiomatic_index_parser.fef9`** (`check rc=0`)
- Index-based `Parser { data: String, pos: i64 }` returning slice from `peek_rest(&self)`.
```text
[check] OK: tests\borrow_adversarial\t11a_idiomatic_index_parser.fef9 (2 structs, 0 enums, 0 statics, 0 impls, 21 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `world`
- `release`: build `rc=0`, run `rc=0`, output: `world`
- `check_ub`: build `rc=0`, run `rc=0`, output: `world`

### Test 11b: Arena reference escaping the arena (`RUNTIME-TRAP` / `REJECT-CLEAR`)

**`tests/borrow_adversarial/t11b_scoped_arena_escape.fef9`** (`check rc=1`)
- Static rejection for scoped `arena pool(size: 128)`.
```text
[check] FAILED with 1 error(s):
error[E0404] (borrowck): Cannot return borrow of local `pool` which does not outlive this function
  --> tests\borrow_adversarial\t11b_scoped_arena_escape.fef9:6:11
  |
6 |     arena pool(size: 128) {
  |           ^^^^
  = help: Return an owned value (`String`/`Vec<T>`) instead of a local reference.
```

**`tests/borrow_adversarial/t11b_arena_reset_trap.fef9`** (`check rc=0`)
- Dynamic trap via packed 8-byte `(arena_id_16 << 16) | gen_16` tag.
```text
[check] OK: tests\borrow_adversarial\t11b_arena_reset_trap.fef9 (4 structs, 2 enums, 1 statics, 0 impls, 25 fns)
```
- `debug`: build `rc=0`, run `rc=102`, output: `[ARENA E0707] Use-after-reset or invalid ArenaRef`
- `release`: build `rc=0`, run `rc=102`, output: `[ARENA E0707] Use-after-reset or invalid ArenaRef`
- `check_ub`: build `rc=0`, run `rc=102`, output: `[ARENA E0707] Use-after-reset or invalid ArenaRef`

**`tests/borrow_adversarial/t11b_arena_ref_escape.fef9`** (`check rc=0`)
- Dynamic trap when handle from dropped arena `a` is passed to new arena `a2`.
```text
[check] OK: tests\borrow_adversarial\t11b_arena_ref_escape.fef9 (4 structs, 2 enums, 1 statics, 0 impls, 25 fns)
```
- `debug`: build `rc=0`, run `rc=102`, output: `[ARENA E0707] Use-after-reset or invalid ArenaRef`
- `release`: build `rc=0`, run `rc=102`, output: `[ARENA E0707] Use-after-reset or invalid ArenaRef`
- `check_ub`: build `rc=0`, run `rc=102`, output: `[ARENA E0707] Use-after-reset or invalid ArenaRef`

### Test 12: Drop order, use after move, early exits (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t12_drop_order_uam.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0403] (borrowck): Use of moved value `a`
  --> tests\borrow_adversarial\t12_drop_order_uam.fef9:18:9
   |
18 |     let a: Loud = Loud { name: String::from("a") }
   |         ^
  = help: Borrow (`&x`) instead of moving, or avoid moving inside a loop.
```

**`tests/borrow_adversarial/t12_drop_order_normal.fef9`** (`check rc=0`)
- `c` (holding `"a"`) was declared after `b`, so reverse Drop prints `a`, then `b`.
```text
[check] OK: tests\borrow_adversarial\t12_drop_order_normal.fef9 (2 structs, 0 enums, 0 statics, 0 impls, 19 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `body
a
b`
- `release`: build `rc=0`, run `rc=0`, output: `body
a
b`
- `check_ub`: build `rc=0`, run `rc=0`, output: `body
a
b`

**`tests/borrow_adversarial/t12_drop_early_return.fef9`** (`check rc=0`)
```text
[check] OK: tests\borrow_adversarial\t12_drop_early_return.fef9 (2 structs, 0 enums, 0 statics, 0 impls, 20 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `early_ret
a`
- `release`: build `rc=0`, run `rc=0`, output: `early_ret
a`
- `check_ub`: build `rc=0`, run `rc=0`, output: `early_ret
a`

**`tests/borrow_adversarial/t12_drop_try_op.fef9`** (`check rc=0`)
```text
[check] OK: tests\borrow_adversarial\t12_drop_try_op.fef9 (2 structs, 1 enums, 0 statics, 0 impls, 21 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `b
a
7`
- `release`: build `rc=0`, run `rc=0`, output: `b
a
7`
- `check_ub`: build `rc=0`, run `rc=0`, output: `b
a
7`

**`tests/borrow_adversarial/t12_drop_match_exit.fef9`** (`check rc=0`)
- Unit-only `enum Choice` passed by value.
```text
[check] OK: tests\borrow_adversarial\t12_drop_match_exit.fef9 (2 structs, 1 enums, 0 statics, 0 impls, 20 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `match_exit
b
a`
- `release`: build `rc=0`, run `rc=0`, output: `match_exit
b
a`
- `check_ub`: build `rc=0`, run `rc=0`, output: `match_exit
b
a`

**`tests/borrow_adversarial/t12_drop_match_exit_i64.fef9`** (`check rc=0`)
```text
[check] OK: tests\borrow_adversarial\t12_drop_match_exit_i64.fef9 (2 structs, 0 enums, 0 statics, 0 impls, 20 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `match_exit
b
a`
- `release`: build `rc=0`, run `rc=0`, output: `match_exit
b
a`
- `check_ub`: build `rc=0`, run `rc=0`, output: `match_exit
b
a`

**`tests/borrow_adversarial/t12_drop_trap_path.fef9`** (`check rc=0`)
- Contract trap aborts with `rc=101` without running `Drop`.
```text
[check] OK: tests\borrow_adversarial\t12_drop_trap_path.fef9 (2 structs, 0 enums, 0 statics, 0 impls, 20 fns)
```
- `debug`: build `rc=0`, run `rc=101`, output: `[CONTRACT E0601] pre violation in `boom``
- `release`: build `rc=0`, run `rc=101`, output: `[CONTRACT E0601] pre violation in `boom``
- `check_ub`: build `rc=0`, run `rc=101`, output: `[CONTRACT E0601] pre violation in `boom``

### Test 13a: Interior mutability invalidation (`COMPILES-SAFE`)

**`tests/borrow_adversarial/t13a_interior_mutability.fef9`** (`check rc=0`)
- FEF9 `std::sync` provides `AtomicI64`, `AtomicBool`, `MutexI64`, `Channel<T>` (no `RefCell`).
```text
[check] OK: tests\borrow_adversarial\t13a_interior_mutability.fef9 (3 structs, 0 enums, 0 statics, 0 impls, 19 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `10
20`
- `release`: build `rc=0`, run `rc=0`, output: `10
20`
- `check_ub`: build `rc=0`, run `rc=0`, output: `10
20`

### Test 13b: Send a mutable borrow to another thread (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t13b_thread_data_race.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0305] (typeck): Cannot pass capturing closure to `fn(...)` pointer parameter of `spawn`; capturing closures cannot convert to raw function pointers
  --> tests\borrow_adversarial\t13b_thread_data_race.fef9:9:17
  |
9 |     let mut h = spawn(|| -> i64 {
  |                 ^^^^^
  = help: Convert or change the expression to match the expected type.
```

**`tests/borrow_adversarial/t13b_thread_raw_ptr_race.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0901] (ffi_audit): `main` must wrap `ptr_to_u64(&...)` in `unsafe { ... }` (taking raw address of a reference)
  --> tests\borrow_adversarial\t13b_thread_raw_ptr_race.fef9:14:8
   |
14 | pub fn main() -> i32
   |        ^^^^
```

### Test 14a: Effect laundering through `unsafe` (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t14a_effect_laundering_unsafe.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0504] (effects): `pure fn sneaky` cannot call impure builtin `println_str`
  --> tests\borrow_adversarial\t14a_effect_laundering_unsafe.fef9:7:9
  |
7 |         println_str("io from a pure function")
  |         ^^^^^^^^^^^
  = help: Remove `pure` qualifier from `sneaky`
```

### Test 14b: Transmute `&T` to `&mut T` in `unsafe` (`REJECT-RESTRICTIVE`)

**`tests/borrow_adversarial/t14b_transmute_shared_to_mut.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0303] (typeck): Undefined function `transmute`
  --> tests\borrow_adversarial\t14b_transmute_shared_to_mut.fef9:9:27
  |
9 |         let m: &mut i64 = transmute(r)
  |                           ^^^^^^^^^
  = help: Declare the function, fix its spelling, or add `use std::<module>`.
```

**`tests/borrow_adversarial/t14b_raw_ptr_const_cast.fef9`** (`check rc=0`)
- Explicit `unsafe { ptr_write_u64(u64_to_ptr(ptr_to_u64(r)), 0, 2) }`; same aliasing caveat as Rust `unsafe`.
```text
[check] OK: tests\borrow_adversarial\t14b_raw_ptr_const_cast.fef9 (0 structs, 0 enums, 0 statics, 0 impls, 1 fns)
```
- `debug`: build `rc=0`, run `rc=0`, output: `2`
- `release`: build `rc=0`, run `rc=0`, output: `2`
- `check_ub`: build `rc=0`, run `rc=0`, output: `2`

### Test 15: Variance trap (`REJECT-CLEAR`)

**`tests/borrow_adversarial/t15_variance_trap.fef9`** (`check rc=1`)
```text
[check] FAILED with 1 error(s):
error[E0408] (borrowck): Cannot pass shorter-lived borrow of `short_lived` into call with mutable reference slot `slot` (invariance violation)
  --> tests\borrow_adversarial\t15_variance_trap.fef9:15:13
   |
15 |         let short_lived: i64 = 2
   |             ^^^^^^^^^^^
  = help: Hoist the shorter-lived value above the mutable reference slot or store an owned value.
```
