# FEF9 LLM Spec (v1.2.1)

Prompt-ready mental model for **FEF9** (`.fef9`), a fast, safe, effect-checked, self-hosted LLVM 20 systems language. Goal: minimum end-to-end tokens, 1-turn compile & lint pass.

## 1. Ten Rules
1. Newline-terminated statements; no semicolons.
2. Declare `effects [...]` on every `pub fn` (`L0102`, `E0503`); default pure/stack is `[no_alloc]`.
3. Zero manual lifetimes: `<'a>` is forbidden (`E0401`). Use owned values, slices, or arenas.
4. Place `pre { c }` (`E0601`) and `post(r) { c }` (`E0602`) after `effects [...]`, before `{`.
5. `extern "C"`, `ptr_read_*`, `ptr_write_*`, `mmio_*` require `unsafe { }` (`E0901`); `extern "C"` also requires `effects [ffi]` (`E0902`).
6. `snake_case` fn names (`L0101`); `pure fn` forbids impure effects (`L0103`/`E0504`); no dead `match` arms (`L0104`).
7. Exhaustive `match`: cover every enum variant or `_ => ...` (`E0314`).
8. `--mode=bare` forbids `std::*` and OS effects (`E0501`); allowed: `no_alloc`, `hw_io`, `mut_global`.
9. RAII `Drop` frees `String`, `Vec<T>`, `HashMap<K,V>`, `Box<T>`, `File`, `MutexI64`, `Channel<T>`, `JoinHandle`.
10. Zero macros; attributes (`@packed`, `@json`, `@layout(row_major)`, `@test`) are explicit.

## 2. EBNF Grammar & Precedence
```ebnf
prog    := ( "module" path | "use" path | "include" STR )* item*
path    := IDENT ("::" IDENT)*
item    := ("@test")? ("pub")? ("pure")? ("async")? "fn" IDENT gen? "(" params? ")" ("->" type)? effects? contract* block
         | "extern" STR "fn" IDENT "(" params? ")" ("->" type)?
         | ("@packed"|"@json")? ("pub")? "struct" IDENT gen? "{" (IDENT ":" type (","|NL))* "}"
         | ("pub")? "enum" IDENT gen? "{" (variant (","|NL))* "}"
         | ("pub")? "trait" IDENT "{" fn_sig* "}"
         | "impl" gen? (IDENT "for")? type "{" fn_decl* "}"
         | "static" "mut"? IDENT ":" type ("=" expr)?
gen     := "<" IDENT (":" IDENT)? ("," IDENT (":" IDENT)?)* ">"
effects := "effects" "[" (IDENT ("," IDENT)*)? "]"
contract:= "pre" block | "post" "(" IDENT ")" block
type    := "bool"|"char"|"i8".."i128"|"u1".."u128"|"f32"|"f64"|"ptr"|"*mut" type|"&str"
         | "&" "mut"? "[" type "]" | "&" "mut"? type | type "[" expr ("," expr)? "]"
         | path ("<" type ("," type)* ">")? | "fn" "(" types? ")" ("->" type)?
stmt    := "let" "mut"? IDENT (":" type)? "=" expr | "return" expr? | "unsafe" block
         | "if" expr block ("else" (if_stmt|block))? | "while" expr block
         | "for" IDENT "in" expr ".." expr block | "match" expr "{" (pat "=>" (expr|block) ","?)* "}"
```
Precedence: postfix (`.f`, `.m()`, `::<>()`, `[i]`, `?`, `.await`, `as T`) > unary (`- ! & &mut *`) > `@` > `* / %` > `+ -` > bits/shifts > cmp > `&&` > `||` > `= += -=`.

## 3. Effects, Core & `std::*`
Effects: `no_alloc`, `alloc`, `io`, `concurrent`, `net`, `env`, `proc`, `rand`, `time`, `ffi`, `hw_io`, `mut_global`.

Core: `Option<T>` (`Some`/`None`), `Result<T,E>` (`Ok`/`Err`), `Poll<T>` (`Ready`/`Pending`), `YieldOnce`, `block_on`, `Box<T>`, `String`, `Vec<T>`, `HashMap<K,V>`, `println_str`, `println_str_slice`, `print_str`, `print_i64`, `print_u64`, `alloc_bytes`, `free_bytes`, `ptr_read_u8`, `ptr_write_u8`, `u64_to_ptr`, `ptr_to_u64`, `str_slice_from_raw`, `field_count::<T>()`, `mmio_write32`, `mmio_read32`.

`use std::<m>`: `arena` (`Arena<T>`, `ArenaRef<T>`, `ByteArena`), `fs` (`File::open|create`, `exists`, `is_dir`, `create_dir`, `read_dir`, `remove_file`), `time` (`Instant::now`, `.elapsed_ms`, `Duration`, `unix_timestamp`, `sleep_ms`), `rand` (`fill_bytes`, `next_u64`, `range_i64`), `sync` (`AtomicI64`, `AtomicBool`, `MutexI64`, `Channel<T>`), `thread` (`spawn(fn(i64)->i64,arg)`, `JoinHandle::join`, `sleep_ms`, `yield_now`), `crypto` (`sha256_hex`, `sha256_bytes`, `hmac_sha256_hex`, `chacha20_poly1305_seal|open`, `ct_eq`), `net` (`net_tcp_*`, UDP, DNS), `http` (`http_get|post|serve_once`), `env`, `process`, `io`, `json`, `regex`, `sort`, `utf8`.

## 4. Canonical Patterns (All Verified)

### P01: `pure fn`, Contracts, Loop
```fef9
pub pure fn sum_upto(n: i64) -> i64 effects [no_alloc]
    pre { n >= 0 }
    post(res) { res >= 0 }
{
    let mut acc: i64 = 0
    for i in 0..n { acc += i }
    return acc
}
pub fn main() -> i32 effects [no_alloc] {
    if sum_upto(5) == 10 { return 0 }
    return 1
}
```

### P02: Ownership & Disjoint Field Borrows
```fef9
struct Pair { x: i64, y: i64 }
pub fn bump_both(a: &mut i64, b: &mut i64) effects [no_alloc] {
    *a += 10
    *b += 20
}
pub fn main() -> i32 effects [no_alloc] {
    let mut p = Pair { x: 1, y: 2 }
    bump_both(&mut p.x, &mut p.y)
    if p.x == 11 && p.y == 22 { return 0 }
    return 1
}
```

### P03: `String`, `Vec<T>`, `HashMap<K,V>` & `Drop`
```fef9
pub fn main() -> i32 effects [alloc] {
    let mut v: Vec<i64> = Vec::<i64>::new()
    v.push(10)
    let mut hm: HashMap<i64, i64> = HashMap::<i64, i64>::new()
    hm.insert(7, 49)
    let mut s = String::from("fef")
    s.push_str("9")
    if v.len() == 1 && hm.get(7).unwrap_or(-1) == 49 && s.len() == 4 { return 0 }
    return 1
}
```

### P04: Generics & Traits
```fef9
trait Doubler {
    fn doubled(&self) -> i64 effects [no_alloc]
}
struct Wrap { v: i64 }
impl Doubler for Wrap {
    fn doubled(&self) -> i64 effects [no_alloc] { return self.v * 2 }
}
pub fn pick_max<T: Ord>(a: T, b: T) -> T effects [no_alloc] {
    if a > b { return a }
    return b
}
pub fn main() -> i32 effects [no_alloc] {
    let w = Wrap { v: 21 }
    if w.doubled() == 42 && pick_max::<i64>(10, 25) == 25 { return 0 }
    return 1
}
```

### P05: Algebraic `enum`, `match`, `Result` & `?`
```fef9
enum Op { Add(i64), Neg }
pub fn apply_op(base: i64, op: Op) -> i64 effects [no_alloc] {
    match op {
        Op::Add(k) => { return base + k }
        Op::Neg => { return -base }
    }
}
pub fn safe_div(a: i64, b: i64) -> Result<i64, i32> effects [no_alloc] {
    if b == 0 { return Err(1) }
    return Ok(a / b)
}
pub fn chain_div(a: i64, b: i64) -> Result<i64, i32> effects [no_alloc] {
    let q = safe_div(a, b)?
    return Ok(apply_op(q, Op::Add(1)))
}
pub fn main() -> i32 effects [no_alloc] {
    let r = match chain_div(40, 2) { Ok(v) => v, Err(_) => -1 }
    if r == 21 { return 0 }
    return 1
}
```

### P06: Slices, `f32`, `i128` & `@packed`
```fef9
@packed
struct RegFlags { low: u3, mid: u5, high: u8 }
pub fn main() -> i32 effects [no_alloc] {
    let f: f32 = 1.5f32
    let big: i128 = 1000000000i128 * 1000000000i128
    let r = RegFlags { low: 5, mid: 17, high: 200 }
    let arr: i64[3] = [4, 5, 6]
    let sl: &[i64] = arr[0..2]
    let s: &str = "ok"
    if f > 1.0f32 && big > 0i128 && r.high == 200 && sl.len == 2 && s.len == 2 { return 0 }
    return 1
}
```

### P07: `@` Matrix Multiply
```fef9
pub fn main() -> i32 effects [io] {
    let a: f64[2, 3] @layout(row_major) = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    let b: f64[3, 2] @layout(row_major) = [7.0, 8.0, 9.0, 10.0, 11.0, 12.0]
    let c: f64[2, 2] @layout(row_major) = a @ b
    if (c[0, 0] as i64) == 58 { return 0 }
    return 1
}
```

### P08: `@json` Reflection
```fef9
@json
struct User { id: i64, name: String, active: bool }
pub fn main() -> i32 effects [alloc, io] {
    let mut u = User { id: 7, name: String::from("Ada"), active: true }
    let j = u.to_json()
    println_str_slice(j.as_str())
    if field_count::<User>() == 3 { return 0 }
    return 1
}
```

### P09: Stackless `async` / `.await` / `block_on`
```fef9
pub async fn work(x: i64) -> i64 effects [no_alloc] {
    let _y = YieldOnce::new().await
    return x * x
}
pub fn main() -> i32 effects [no_alloc] {
    if block_on(work(6)) == 36 { return 0 }
    return 1
}
```

### P10: Threads, `AtomicI64` & `MutexI64`
```fef9
use std::sync
use std::thread
pub fn worker(raw: i64) -> i64 effects [alloc, concurrent] {
    let mut m = MutexI64::from_raw(raw)
    let _ = m.add(21)
    m.ctrl = u64_to_ptr(0)
    return 21
}
pub fn main() -> i32 effects [alloc, concurrent] {
    let mut a = AtomicI64::new(1)
    let _ = a.fetch_add(4)
    let m = MutexI64::new(21)
    let mut h = spawn(worker, m.to_raw())
    let _ = h.join()
    if a.load() == 5 && m.get() == 42 { return 0 }
    return 1
}
```

### P11: OS (`fs`, `time`, `rand`) & `crypto`
```fef9
use std::crypto
use std::fs
use std::rand
use std::time
pub fn main() -> i32 effects [alloc, io, rand, time] {
    let t0 = Instant::now()
    let _ = exists("README.md")
    let r = next_u64()
    let h = sha256_hex("abc")
    if t0.elapsed_ms() >= 0 && h.len() == 64 && (r >= 0 || r < 0) { return 0 }
    return 1
}
```

### P12: Safe C FFI Wrapper
```fef9
extern "C" fn puts(s: ptr) -> i32
pub fn safe_puts(msg: ptr) -> i32 effects [ffi] {
    unsafe { return puts(msg) }
}
pub fn main() -> i32 effects [ffi] {
    let _ = safe_puts("hi")
    return 0
}
```

### P13: Bare-Metal RPi4 MMIO
```fef9
// MODE: bare
static mut SCRATCH: u32[4]
pub fn write_reg(addr: u64, val: u32) effects [hw_io] {
    unsafe { mmio_write32(addr, val) }
}
pub fn init_scratch() -> u32 effects [mut_global] {
    SCRATCH[0] = 42
    return SCRATCH[0]
}
```

## 5. Diagnostic 1-Line Fixes
- `E0302`/`E0303`: declare symbol or add `use std::<m>`.
- `E0308`: change `let` to `let mut`.
- `E0310`: match inner dims in `a @ b` (`[M,K] @ [K,N]`).
- `E0311`/`E0312`: satisfy trait bound or pass `::<T>`.
- `E0314`/`E0315`: exhaust `match` variants; use `?` only in `Result`/`Option` fn.
- `E0401`: delete `<'a>`.
- `E0402`/`E0406`: end prior borrow or borrow disjoint fields.
- `E0403`/`E0407`: borrow `&x` or stop moving inside loop.
- `E0404`/`E0405`: return owned value, not local ref.
- `E0501`: drop `std::*` and OS effects in `--mode=bare`.
- `E0503`/`E0504`/`E0505`: add callee effect (or `concurrent`); drop `pure` if impure.
- `E0601`/`E0602`: fix caller arg (`pre`) or return (`post`).
- `E0701`-`E0706`: fix UAF, OOB, uninit, overlap, MMIO align, or overflow.
- `E0901`/`E0902`: add `unsafe { }` and `effects [ffi]`.
- `E0903`/`E1003`: verify lockfile SHA-256 hash.
- `E0904`/`E0905`: add `// SAFETY:` above `unsafe {` and `// FFI:` above `extern "C"`.
- `E1001`/`E1005`: break import cycle or fix file path.
- `L0101`/`L0102`/`L0103`/`L0104`: `snake_case`; explicit `effects`; pure check; remove dead arm.

## 6. Agent Verification Loop
```text
fef9c check file.fef9 --with-lint --strict --format=json [--mode=bare]
fef9c audit file.fef9 --strict --format=json [--mode=bare]
fef9c test file.fef9 --fast --check-ub
fef9c fmt file.fef9 --check
fef9c build file.fef9 --release -o out.exe
fef9c build kernel/hello_rpi4.fef9 --mode=bare --release --linker-script=kernel/rpi4_linker.ld --raw-bin=kernel/kernel8.img -o kernel/hello_rpi4.elf
```
