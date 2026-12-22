# FEF9 `v1.0.0` Language Guide

A practical, example-driven guide to writing idiomatic, fast, and safe **FEF9**. For the formal normative rules, see [`spec/FEF9_SPEC_1.0.md`](../spec/FEF9_SPEC_1.0.md).

---

## 1. Core Design Philosophy

FEF9 blends four goals into one minimal language:
1. **Fortran-class numerics:** contiguous fixed arrays, `@` matrix multiplication lowered to AVX2/FMA kernels, explicit `noalias` semantics.
2. **Rust-class safety without `<'a>` lifetimes:** ownership, deterministic `Drop` (RAII), CFG borrow checking (`E0401`-`E0407`), and `--check-ub` shadow verification.
3. **Modern ergonomics:** newline-terminated statements (no trailing semicolons), `Option<T>` / `Result<T, E>` + `?`, closures, owned `String` / `Vec<T>` / `HashMap<K, V>`, and stackless `async fn` / `.await`.
4. **AI/LLM-native clarity:** explicit `effects [...]` contracts, one canonical syntax, structured JSON diagnostics, and strict `unsafe` boundaries.

---

## 2. Types, Variables & Explicit Casts

Bindings are immutable by default. Add `mut` to reassign.

```fef9
let x: i64 = 42
let mut y: f64 = 3.5
let f: f32 = 1.25f32
let big: i128 = 1000000000000i128 * 1000000000i128
let u: u128 = 99u128
let flag: bool = true
let msg: &str = "FEF9"
```

There are **no implicit precision-losing coercions**. Cast explicitly with `as`:

```fef9
let n: i64 = 10
let ratio: f64 = (n as f64) / 4.0
let byte_val: u8 = (n & 0xFF) as u8
```

---

## 3. Effect System (`effects [...]`)

Every function declares its exact side-effect contract. The compiler verifies transitive caller-to-callee propagation (`E0503`), purity (`E0504`), project ceilings (`E0502`), and bare-metal isolation (`E0501`).

| Effect | Permits | Allowed in `--mode=bare`? |
| --- | --- | --- |
| `no_alloc` | Pure computation, zero heap | Yes |
| `hw_io` | Volatile MMIO, `nop()`, `wfe()` | Yes |
| `mut_global` | Reads/writes to `static mut` | Yes |
| `alloc` | Heap (`Box`, `String`, `Vec`, `HashMap`, `alloc_bytes`) | No (`E0501`) |
| `io` | Files, stdin/stdout/stderr, `print_*` | No (`E0501`) |
| `time` | Monotonic clocks, sleep | No (`E0501`) |
| `env` | Env vars, cwd, temp dir, CLI args | No (`E0501`) |
| `proc` | Child processes, exit | No (`E0501`) |
| `rand` | OS CSPRNG | No (`E0501`) |
| `concurrent` | Threads, mutexes, channels, atomics | No (`E0501`) |
| `net` | TCP/UDP sockets, DNS, HTTP/HTTPS | No (`E0501`) |
| `ffi` | `extern "C"` calls (also requires `unsafe`) | No (`E0501`) |

### `pure fn` and Runtime Contracts

`pure fn` forbids impure effects and `static mut` mutation (`E0504`) and unlocks compile-time constant folding. Functions may attach runtime `pre` (`E0601`) and `post` (`E0602`) contracts:

```fef9
pub pure fn positive_double(x: i64) -> i64
    effects [no_alloc]
    pre { x > 0 }
    post(res) { res > x }
{
    return x * 2
}
```

---

## 4. Control Flow

```fef9
pub pure fn sum_evens(limit: i64) -> i64
    effects [no_alloc]
{
    let mut total: i64 = 0
    for i in 0..limit {
        if i % 2 != 0 {
            continue
        }
        total += i
    }
    return total
}
```

`while`, `loop`, `break`, `continue`, `if`/`else if`/`else`, `if let`, `while let`, and exhaustive `match` are all built in.

---

## 5. Structs, `@packed` Bitfields, `@json`, and `impl`

```fef9
@packed
struct ControlReg {
    enable: u1,
    mode: u3,
    divider: u4,
    reserved: u8
}

struct Point {
    pub x: f64,
    pub y: f64
}

impl Point {
    pub fn norm_sq(&self) -> f64
        effects [no_alloc]
    {
        return self.x * self.x + self.y * self.y
    }
}
```

Add `@json` to a struct to automatically synthesize `to_json(&self) -> String` and `from_json(&str) -> Result<Self, JsonError>` via compile-time reflection (`reflection.rs`).

---

## 6. Generics, Const Generics & Traits

All generics use static AST monomorphization (`monomorph.rs`) for zero runtime overhead:

```fef9
trait Summarizable {
    fn score(&self) -> i64
        effects [no_alloc]
}

struct FixedBuf<T, const N: usize> {
    data: T[N]
}

pub fn pick_max<T: Ord>(a: T, b: T) -> T
    effects [no_alloc]
{
    if a > b { return a }
    return b
}
```

Unsatisfied bounds fail with `E0311`, wrong arity/inference with `E0312`, and infinite recursive instantiation with `E0313`.

---

## 7. Tagged Unions, Exhaustive `match`, `Option<T>`, `Result<T, E>`, and `?`

```fef9
enum Shape {
    Circle(f64),
    Rect { w: f64, h: f64 },
    Empty
}

pub fn checked_div(a: i64, b: i64) -> Result<i64, i32>
    effects [no_alloc]
{
    if b == 0 { return Err(1) }
    return Ok(a / b)
}

pub fn compute() -> Result<i64, i32>
    effects [no_alloc]
{
    let q = checked_div(84, 2)?
    return Ok(q)
}
```

Missing `match` variants emit `E0314`. Unreachable arms emit lint warning `L0104`. Misusing `?` outside a matching `Option`/`Result` function emits `E0315`.

---

## 8. Ownership, Deterministic `Drop`, and Zero Manual Lifetimes

- Never write `<'a>` or `&'a T` (`E0401`).
- Non-`Copy` structs move on assignment/pass (`E0403` on reuse).
- Borrow conflicts fail with `E0402`, dangling local returns with `E0404`, static escapes with `E0405`, dynamic index aliasing with `E0406`, and CFG conditional/loop moves with `E0407`.
- Disjoint struct field borrows (`&mut p.x`, `&mut p.y`) are permitted safely.
- `Drop::drop(&mut self)` runs deterministically in reverse declaration order on block exit, `return`, `?`, `break`, and `continue`.

---

## 9. Owned Collections & Slices

```fef9
pub fn demo_collections() -> i64
    effects [alloc]
{
    let mut v: Vec<i64> = Vec::<i64>::new()
    v.push(10)
    v.push(32)
    let mut s = String::from("FEF9")
    s.push_str(" v1.0")
    let sl: &[i64] = v.as_slice()
    return sl.len + s.len
}
```

All `Box<T>`, `String`, `Vec<T>`, and `HashMap<K, V>` values clean up deterministically with zero GC.

---

## 10. Matrix Math (`@`)

```fef9
pub fn mat_mul(a: f64[2, 3], b: f64[3, 2]) -> f64[2, 2]
    effects [no_alloc]
{
    return a @ b
}
```

Mismatched inner dimensions are rejected at compile time with `E0310`. Tiled AVX2/FMA SIMD kernels power `matmul_f64` and `@`.

---

## 11. Concurrency & Stackless `async fn` / `.await`

```fef9
pub async fn inner_step(x: i64) -> i64
    effects [no_alloc]
{
    let _y = YieldOnce::new().await
    return x * 2
}

pub fn run_async() -> i64
    effects [no_alloc]
{
    return block_on(inner_step(21))
}
```

`async fn` lowers to a zero-heap stackless state machine implementing `poll(&mut self) -> Poll<T>`, usable even in bare-metal kernels! OS threads and sync primitives (`std::thread`, `AtomicI64`, `MutexI64`, `Channel<T>`) require `effects [concurrent]` (`E0505`).

---

## 12. Modules, Packages & `unsafe` FFI

- `mod sub` isolates items under `sub__` and enforces `pub` visibility (`E0316`).
- `include "rel.fef9"` merges declarations into the current namespace with cycle detection (`E1001`).
- Missing `mod` declarations emit `E1005`; missing `include` or entry files emit `E0001`.
- Raw pointers, MMIO, and `extern "C"` calls MUST be wrapped inside `unsafe { ... }` (`E0901`). `extern "C"` also requires `effects [ffi]` (`E0902`).

```fef9
extern "C" fn abs(x: i32) -> i32

pub fn safe_abs(x: i32) -> i32
    effects [ffi]
{
    let mut r: i32 = 0
    unsafe { r = abs(x) }
    return r
}
```
