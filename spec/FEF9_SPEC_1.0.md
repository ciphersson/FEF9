# FEF9 1.0 Formal Language Specification (`FEF9_SPEC_1.0`)

**Status:** Normative (`v1.0.0` Candidate)  
**Language:** FEF9 (*Frank Edward Forrester 9000*)  
**File Extension:** `.fef9`  
**Reference Compilers:**  
- **Stage-0:** `fef9c` (Rust implementation in `fef9c/src/`)  
- **Stage-2:** `fef9c_stage2` (Pure FEF9 self-hosted compiler in `compiler/`, verified via triple-stage bootstrap fixed point `SHA-256(stage2.ll) == SHA-256(stage3.ll)`)  

Every normative rule in this document maps to automated conformance tests under `tests/conformance/` and exact compiler diagnostic codes.

---

## 1. Lexical Grammar & UTF-8 Rules

### 1.1 Source Encoding & Line Termination
1. All `.fef9` source files MUST be valid UTF-8. String literals preserve raw UTF-8 byte sequences.
2. Statements are newline-terminated. Semicolons (`;`) are accepted as optional separators in legacy/inline contexts, but canonical FEF9 omits trailing semicolons.
3. Horizontal whitespace (`0x20` space, `0x09` tab, `0x0D` carriage return) separates tokens and is ignored otherwise.
4. Any unexpected byte outside valid token classes emits **`E0101`**.

### 1.2 Comments
- **Line comments:** `//` through end of line (`\n` or EOF).
- **Nested block comments:** `/* ... */` nest arbitrarily (`/* outer /* inner */ outer */`). Reaching EOF with unclosed comment depth > 0 emits **`E0102`**.

### 1.3 Identifiers & Keywords
- Identifiers match `[A-Za-z_][A-Za-z0-9_]*`.
- Reserved keywords:
  `module`, `mod`, `use`, `include`, `pub`, `pure`, `async`, `await`, `fn`, `extern`, `struct`, `enum`, `trait`, `impl`, `where`, `const`, `static`, `let`, `mut`, `if`, `else`, `while`, `for`, `in`, `loop`, `break`, `continue`, `return`, `match`, `unsafe`, `as`, `effects`, `pre`, `post`, `true`, `false`, `self`, `Self`, `crate`, `super`, `dyn`.

### 1.4 Literals & Escape Sequences
- **Integer literals:**
  - Decimal: `[0-9][0-9_]*`
  - Hexadecimal: `0[xX][0-9A-Fa-f_]+`
  - Binary: `0[bB][01_]+`
- **Floating-point literals:** `[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9]+)?(f32|f64)?`.
- **Character literals:** Single byte or escape enclosed in single quotes (`'a'`, `'\n'`). Missing closing `'` emits **`E0103`**.
- **String literals:** UTF-8 bytes enclosed in double quotes (`"..."`). Supported escapes: `\n`, `\r`, `\t`, `\0`, `\\`, `\"`, `\'`.

### 1.5 Operators, Delimiters & Forbidden Tokens
- Delimiters: `(`, `)`, `{`, `}`, `[`, `]`, `,`, `:`, `::`, `;`, `.`, `..`, `..=`, `...`, `->`, `=>`, `@`, `?`
- Arithmetic / Matrix: `+`, `-`, `*`, `/`, `%`, `@` (matrix multiplication on `Matrix`)
- Bitwise: `&`, `|`, `^`, `~`, `<<`, `>>`
- Comparison / Logical: `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`
- Assignment: `=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`, `<<=`, `>>=`
- **Manual lifetime tokens (`'a`, `'static`):** Lexed as forbidden lifetime syntax and rejected permanently by the borrow checker with **`E0401`**.

---

## 2. Complete EBNF Surface Syntax

```ebnf
Program       ::= { Item } EOF ;
Item          ::= ModuleDecl | ModDecl | UseDecl | IncludeDecl
                | Attrs ( StructDecl | EnumDecl | TraitDecl | ImplDecl
                        | ConstDecl | StaticDecl | ExternFnDecl | FnDecl ) ;

ModuleDecl    ::= "module" Path ;
ModDecl       ::= [ "pub" ] "mod" Ident [ ";" ] ;
UseDecl       ::= [ "pub" ] "use" Path [ "::" ( "*" | "{" UseList "}" ) ] ;
IncludeDecl   ::= "include" StrLit ;
Path          ::= Ident { "::" Ident } ;

Attrs         ::= { "@" Ident [ "(" [ ArgList ] ")" ] } ;
(* Supported attributes: @no_mangle, @test, @packed, @repr(C), @json *)

ConstDecl     ::= [ "pub" ] "const" Ident [ ":" TypeExpr ] "=" Expr ;
StaticDecl    ::= [ "pub" ] "static" [ "mut" ] Ident ":" TypeExpr [ "=" Expr ] ;

StructDecl    ::= [ "pub" ] "struct" Ident [ GenParams ] "{" { FieldDecl } "}" ;
FieldDecl     ::= [ "pub" ] Ident ":" TypeExpr [ "," ] ;

EnumDecl      ::= [ "pub" ] "enum" Ident [ GenParams ] "{" { VariantDecl } "}" ;
VariantDecl   ::= Ident [ "=" IntLit | "(" TypeList ")" | "{" { FieldDecl } "}" ] [ "," ] ;

TraitDecl     ::= [ "pub" ] "trait" Ident [ GenParams ] "{" { TraitMethod } "}" ;
TraitMethod   ::= "fn" Ident [ GenParams ] "(" ParamList ")" [ "->" TypeExpr ] [ EffectsClause ] ;

ImplDecl      ::= "impl" [ GenParams ] [ Ident "for" ] TypeExpr [ WhereClause ] "{" { FnDecl } "}" ;

ExternFnDecl  ::= "extern" StrLit "fn" Ident "(" ParamList ")" [ "->" TypeExpr ] ;

FnDecl        ::= [ "pub" ] [ "pure" ] [ "async" ] "fn" Ident [ GenParams ]
                  "(" ParamList ")" [ "->" TypeExpr ]
                  [ WhereClause ] [ EffectsClause ] { ContractClause } Block ;

GenParams     ::= "<" GenParam { "," GenParam } ">" ;
GenParam      ::= Ident [ ":" TraitBounds ] | "const" Ident ":" TypeExpr ;
WhereClause   ::= "where" Ident ":" TraitBounds { "," Ident ":" TraitBounds } ;
EffectsClause ::= "effects" "[" [ Ident { "," Ident } ] "]" ;
ContractClause::= "pre" "{" Expr "}" | "post" [ "(" Ident ")" ] "{" Expr "}" ;

TypeExpr      ::= Primitive
                | "&" [ "mut" ] ( "str" | "[" TypeExpr "]" | TypeExpr )
                | "*" [ "mut" ] TypeExpr
                | "ptr"
                | TypeExpr "[" IntLit "]"
                | "Matrix" "[" TypeExpr "," IntLit "," IntLit "]"
                | Path [ "<" TypeOrConstList ">" ]
                | "(" ")" ;

Block         ::= "{" { Stmt } "}" ;
Stmt          ::= LetStmt | AssignStmt | IfStmt | WhileStmt | ForStmt
                | LoopStmt | MatchStmt | ReturnStmt | BreakStmt | ContinueStmt
                | "unsafe" Block | Expr ;

LetStmt       ::= "let" [ "mut" ] Ident [ ":" TypeExpr ] [ "=" Expr ] ;
AssignStmt    ::= LValue AssignOp Expr ;
IfStmt        ::= "if" Expr Block [ "else" ( IfStmt | Block ) ]
                | "if" "let" Pattern "=" Expr Block [ "else" Block ] ;
WhileStmt     ::= "while" Expr Block | "while" "let" Pattern "=" Expr Block ;
ForStmt       ::= "for" Ident "in" Expr ".." Expr Block ;
LoopStmt      ::= "loop" Block ;
MatchStmt     ::= "match" Expr "{" { Pattern [ "if" Expr ] "=>" ( Expr | Block ) [ "," ] } "}" ;
ReturnStmt    ::= "return" [ Expr ] ;

Pattern       ::= "_" | Literal | Ident | Path [ "(" PatternList ")" | "{" FieldPatList "}" ]
                | Pattern "|" Pattern | Literal ".." Literal ;
```

### 2.1 Operator Precedence (Highest to Lowest)
1. Postfix: `()`, `.field`, `.method()`, `[idx]`, `as Type`, `?`, `.await` (left-assoc)
2. Unary: `-`, `!`, `~`, `&`, `&mut`, `*` (right-assoc)
3. Multiplicative / Matrix: `*`, `/`, `%`, `@` (left-assoc)
4. Additive: `+`, `-` (left-assoc)
5. Shift: `<<`, `>>` (left-assoc)
6. Comparison: `<`, `<=`, `>`, `>=` (left-assoc)
7. Equality: `==`, `!=` (left-assoc)
8. Bitwise AND: `&` (left-assoc)
9. Bitwise XOR: `^` (left-assoc)
10. Bitwise OR: `|` (left-assoc)
11. Logical AND: `&&` (left-assoc, short-circuit)
12. Logical OR: `||` (left-assoc, short-circuit)
13. Assignment: `=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`, `<<=`, `>>=` (statement form)

Syntax errors report codes in range **`E0201`-`E0234`** with exact `line:col` spans and recovery at item/statement boundaries.

---

## 3. Type System, Coercions, Generics, Traits & Exhaustiveness

### 3.1 Primitive & Aggregate Types
- **Integers:** signed `i8`, `i16`, `i32`, `i64`, `i128`, `isize`; unsigned `u8`, `u16`, `u32`, `u64`, `u128`, `usize`.
- **Floating-point:** IEEE-754 `f32`, `f64`.
- **Unit & Boolean:** `void` (also `()`), `bool` (`i1` in LLVM IR).
- **Pointers & Fat-Pointer Slices:** opaque `ptr`, typed `*T`/`*mut T`, references `&T`/`&mut T`, slices `&[T]`/`&mut [T]` (`{ ptr, i64 }` length), UTF-8 string slices `&str` (`{ ptr, i64 }`).
- **Fixed Arrays & Matrices:** `T[N]` (contiguous stack/static storage) and `Matrix[T, R, C]`.
- **Packed Bit-Integers:** Inside `@packed` structs, fields may use `u1..u127` / `i1..i127`, lowered via exact shift/mask layout computation (`layout.rs`).

### 3.2 Coercions & Matrix Multiplication
- **Explicit casts only:** Precision-changing integer/float conversions and pointer/integer conversions require `expr as TargetType`. Assigning an incompatible type emits **`E0305`**.
- **Matrix `@` operator:** `A @ B` requires `A: Matrix[T, M, K]` and `B: Matrix[T, K, N]`, yielding `Matrix[T, M, N]`. Shape mismatch emits **`E0310`**.
- **Indexing & slicing:** Only arrays, slices, matrices, `&str`, and (inside `unsafe`) raw pointers may be indexed. Otherwise **`E0307`** is emitted.

### 3.3 Generics, Const Generics & Traits
- Generic declarations (`struct`, `enum`, `fn`, `impl`, `trait`) are compiled via **static AST monomorphization** (`monomorph.rs`) into zero-overhead specialized LLVM functions (no runtime boxing or implicit vtables).
- Builtin core traits: `Copy`, `Clone`, `Drop`, `Eq`, `Ord`, `Hash`, `Debug`, `Display`, `Send`, `Sync`.
- Wrong generic argument count or unresolvable inference emits **`E0312`**.
- Unsatisfied trait bound emits **`E0311`**.
- Infinite recursive generic instantiation (exceeding instantiation depth limit) emits **`E0313`**.

### 3.4 Algebraic Enums, `match` Exhaustiveness & `?`
- Enums support unit, C-value, tuple-payload (`Some(T)`, `Err(E)`), and struct-payload variants.
- Prelude types available in both `managed` and `bare` modes: `Option<T>`, `Result<T, E>`, `Poll<T>`, `YieldOnce`.
- Every `match` over an enum MUST cover all variants (or include an unguarded `_` / binding pattern); missing coverage emits **`E0314`**.
- Arms following an unguarded wildcard/binding pattern emit lint warning **`L0104`**.
- Postfix `?` applies only to `Option<T>` or `Result<T, E>` inside a function returning a compatible `Option<_>` or `Result<_, E>`. On `None`/`Err(e)`, active scope `Drop` hooks run in reverse declaration order before early return. Misuse emits **`E0315`**.

### 3.5 Visibility & Core Type Diagnostics
- Items and struct fields are private to their defining module unless marked `pub`. Cross-module access to a private item emits **`E0316`**.
- Core codes: **`E0301`** (duplicate fn), **`E0302`** (undefined variable), **`E0303`** (undefined function/method), **`E0304`** (argument count mismatch), **`E0305`** (assignment/value type mismatch), **`E0306`** (undefined struct/enum/field/variant), **`E0307`** (invalid index/slice), **`E0308`** (assign to immutable binding), **`E0309`** (return type mismatch).

---

## 4. Effect Algebra, `pure fn`, Concurrency/Async & `--mode=bare`

### 4.1 Closed Effect Lattice
Every function declares its side-effect contract using `effects [...]`:
- `no_alloc`: zero heap allocation (bottom of the lattice)
- `alloc`: dynamic heap allocation (`alloc_bytes`, `free_bytes`, `Box`, `String`, `Vec`, `HashMap`)
- `io`: filesystem and console I/O (`std::fs`, `std::io`, `print_*`)
- `hw_io`: volatile MMIO registers, `nop()`, `wfe()`
- `mut_global`: reads/writes to `static mut`
- `concurrent`: OS threads, mutexes, rwlocks, channels, atomics (`std::thread`, `std::sync`)
- `net`: TCP/UDP sockets, DNS, HTTP/HTTPS (`std::net`, `std::http`)
- `proc`: child process execution, process exit (`std::process`)
- `env`: environment variables, cwd, temp dir, CLI args (`std::env`)
- `time`: monotonic clock, Unix time, sleep (`std::time`)
- `rand`: OS CSPRNG (`std::rand`)
- `ffi`: `extern "C"` calls

### 4.2 Propagation, Ceilings & Purity
- **Propagation (`E0503`):** If function `f` calls `g` (or invokes an effectful builtin / accesses `static mut`), `effects(f)` MUST be a superset of `effects(g)`.
- **Project ceiling (`E0502`):** Any function whose declared or required effects exceed `fef9.toml` `[security].max_effects` is rejected.
- **Purity (`E0504`):** A `pure fn` cannot declare or perform any impure effect. Pure functions may be folded at compile time (`comptime.rs`), which enforces **`E0801`** (forbidden comptime effect), **`E0802`** (step limit exceeded), **`E0803`** (comptime function not found), and **`E0807`** (unsupported comptime operation).

### 4.3 Concurrency & Stackless `async fn`
- Using `std::thread::spawn` or synchronization primitives requires `effects [concurrent]` and `Send`/`Sync`-safe values; violating either emits **`E0505`**.
- `async fn name(...) -> T` lowers via `async_lower.rs` into a zero-heap stackless state machine implementing `poll(&mut self) -> Poll<T>`. `.await` yields on `Poll::Pending` (for example `YieldOnce::new().await`) and resumes at the next state on the subsequent poll. `block_on(fut)` drives a future to completion on the current thread.

### 4.4 `--mode=bare` Guarantees
- Intended for bare-metal kernels (e.g., Raspberry Pi 4 / ForgeOS `aarch64-unknown-none-elf`).
- Importing OS `std::*` modules or declaring/using OS effects (`io`, `alloc`, `ffi`, `net`, `proc`, `env`, `time`, `rand`, `concurrent`) is rejected at compile time with **`E0501`**.
- Permitted bare-metal effects: `no_alloc`, `hw_io`, `mut_global`.
- `@no_mangle pub fn kernel_main()` triggers emission of the AArch64 `_start` boot stub (parking secondary cores, initializing `__stack_top`, zeroing `.bss`, branching to `kernel_main`).

---

## 5. Ownership, Move, Deterministic `Drop` & Borrow Checking

### 5.1 Single Ownership, Moves & RAII `Drop`
- Each owned value has exactly one owner. Assigning or passing a non-`Copy` struct/resource transfers ownership (moves it) to the destination.
- Types implementing `Drop` execute `drop(&mut self)` deterministically in **reverse declaration order** on every exit path: block exit, `return`, `?` early return, `break`, and `continue`.
- Conditional moves across `if`/`match` branches emit stack drop flags so moved-from values are never double-dropped.

### 5.2 Zero Manual Lifetimes (`E0401`)
- FEF9 permanently forbids explicit lifetime parameters (`<'a>`, `&'a T`). References are checked lexically and via CFG escape analysis inside the compiler. Any manual lifetime annotation emits **`E0401`**.

### 5.3 Borrow & Move Soundness Rules
- **`E0402` (Overlapping Loan Conflict):** Simultaneous active mutable and shared (or two mutable) borrows of the same place are rejected. Disjoint struct field borrows (`&mut p.x`, `&mut p.y`) are permitted.
- **`E0403` (Use After Move):** Reading or borrowing a variable after its value was moved (without reassignment) is rejected.
- **`E0404` (Dangling Return Escape):** Returning `&local`, `&mut local`, or a slice referencing a local stack array is rejected.
- **`E0405` (Static/Global Escape):** Storing a local borrow into a `static` global or outliving container is rejected.
- **`E0406` (Dynamic Index Aliasing):** Simultaneous mutable borrows of `arr[i]` and `arr[j]` (where indices are not statically proven distinct) are rejected; use `split_at_mut` for disjoint slices.
- **`E0407` (CFG Conditional Move / Move in Loop):** Using a value moved on any incoming branch or moving out of a binding inside a loop without reinitializing it on every iteration is rejected.

---

## 6. Memory Model, Packed Layout, C ABI Interop & UB Contract

### 6.1 Layout & Concurrency Ordering
- `@packed` structs compute exact bit-level offsets with zero padding (`layout.rs`). `@repr(C)` structs follow target C ABI alignment and field ordering.
- `AtomicI64` and `AtomicBool` lower to LLVM hardware atomic instructions with `seq_cst` ordering.
- `MutexI64`, `RwLock`, and `Channel<T>` wrap OS synchronization primitives (Windows `SRWLOCK`, POSIX `pthread_mutex_t`/`pthread_rwlock_t`).

### 6.2 `unsafe` & C ABI Boundary (`E0901`-`E0903`)
- Raw pointer dereferences, raw pointer indexing, `ptr_read_*`/`ptr_write_*`, `memcpy_bytes`, `memcmp_bytes`, `realloc_bytes`, `mmio_*`, `dsb`, `wfe`, and `extern "C"` calls MUST appear inside `unsafe { ... }`; otherwise **`E0901`** is emitted.
- Calling any `extern "C"` function additionally requires `effects [..., ffi]` on the enclosing function; otherwise **`E0902`** is emitted.
- Locked builds verify source and dependency SHA-256 digests against `fef9.lock.json`; any mismatch emits **`E0903`**.

### 6.3 Runtime Contracts (`E0601`-`E0602`)
- `pre { <expr> }` evaluates at function entry and traps with **`E0601`** if false.
- `post(res) { <expr> }` (or `post { <expr> }`) evaluates at function return (binding the return value to `res` when specified) and traps with **`E0602`** if false.

### 6.4 Undefined Behavior & `--check-ub` Contract (`E0700`-`E0706`)
When compiled with `--check-ub`, binaries link the shadow allocation/provenance verifier (zero runtime cost and zero linked sanitizer IR in normal / `--release` builds without `--check-ub`):
- **`E0700`:** Generic UB verifier trap fallback.
- **`E0701`:** Null pointer dereference, heap use-after-free, or double-free (quarantined allocations).
- **`E0702`:** Stack array, slice, `&str`, matrix, or heap `alloc_bytes` out-of-bounds access (including provenance jumps).
- **`E0703`:** Read of uninitialized memory (`alloc_uninit` byte initialization bitmap).
- **`E0704`:** Overlapping exclusive / `noalias` mutable alias access.
- **`E0705`:** Unaligned MMIO register read/write.
- **`E0706`:** Signed `i64` arithmetic overflow (`add`/`sub`/`mul`).

---

## 7. Modules, Packages, Diagnostic Registry & Stability Policy

### 7.1 Module Resolution & Workspaces
- `mod sub` resolves `sub.fef9` or `sub/mod.fef9` into an isolated namespace (`sub__item`).
- `include "rel.fef9"` merges declarations into the same namespace relative to the including file, with canonical deduplication.
- Circular module or include dependencies emit **`E1001`** with the cycle chain. Missing `mod` declarations emit **`E1005`** (missing `include` or entry files emit **`E0001`**).
- Incremental compilation caches per-module `.o` objects and `.fef9i` interfaces keyed by content SHA-256 hashes.

### 7.2 Package Manager & Supply-Chain Sandboxing
- `fef9.toml` declares `[package]`, `[workspace]`, `[dependencies]` (path, registry, offline git, or vendored), and per-dependency `max_effects = [...]` ceilings.
- Backtracking SemVer solver resolves compatible versions; unsatisfiable constraints emit **`E1004`**.
- Any dependency function exceeding its declared `max_effects` sandbox emits **`E1002`**.
- Package archive/lockfile checksum mismatches emit **`E1003`** (and **`E0903`** during locked builds).

### 7.3 Complete Normative Diagnostic Code Registry

| Code | Stage | Normative Meaning |
| --- | --- | --- |
| `E0001` | `io` | Source/output file I/O failure |
| `E0099` | `codegen`/`link`/`test` | Internal or toolchain invocation error |
| `E0101` | `lexer` | Unexpected character |
| `E0102` | `lexer` | Unterminated block comment |
| `E0103` | `lexer` | Unterminated character literal |
| `E0201`-`E0234` | `parser` | Syntax errors (item, fn, struct, enum, trait, impl, const, static, mod, delimiter) |
| `E0301` | `typeck` | Duplicate function definition |
| `E0302` | `typeck` | Undefined variable |
| `E0303` | `typeck` | Undefined function or method |
| `E0304` | `typeck` | Argument count mismatch |
| `E0305` | `typeck` | Assignment or value type mismatch |
| `E0306` | `typeck` | Undefined struct, enum, field, or variant |
| `E0307` | `typeck` | Invalid index or slice operand |
| `E0308` | `typeck` | Assignment to immutable binding |
| `E0309` | `typeck` | Return type mismatch |
| `E0310` | `typeck` | Matrix `@` dimension mismatch |
| `E0311` | `monomorph` | Unsatisfied trait bound |
| `E0312` | `monomorph` | Generic parameter arity or inference error |
| `E0313` | `monomorph` | Recursive generic instantiation depth limit exceeded |
| `E0314` | `typeck` | Non-exhaustive `match` expression |
| `E0315` | `typeck` | Invalid `?` error-propagation usage |
| `E0316` | `typeck` | Private visibility violation |
| `E0401` | `borrowck` | Manual lifetime annotations (`<'a>`) forbidden |
| `E0402` | `borrowck` | Conflicting overlapping borrow |
| `E0403` | `borrowck` | Use after move |
| `E0404` | `borrowck` | Dangling local reference returned |
| `E0405` | `borrowck` | Local borrow escaped into `static` |
| `E0406` | `borrowck` | Dynamic index aliasing conflict |
| `E0407` | `borrowck` | CFG conditional move or move inside loop without reinit |
| `E0501` | `effects` | Forbidden OS module/effect in `--mode=bare` |
| `E0502` | `effects` | Project `fef9.toml` effect ceiling exceeded |
| `E0503` | `effects` | Missing callee or builtin effect in caller |
| `E0504` | `effects` | `pure fn` violates purity |
| `E0505` | `effects`/`typeck` | Missing `concurrent` effect or non-`Send`/`Sync` capture |
| `E0601` | `contracts` | Runtime precondition (`pre { ... }`) violated |
| `E0602` | `contracts` | Runtime postcondition (`post { ... }`) violated |
| `E0700` | `ub_verifier` | Generic UB trap |
| `E0701` | `ub_verifier` | Null deref, use-after-free, or double-free |
| `E0702` | `ub_verifier` | Out-of-bounds array/slice/matrix/heap access |
| `E0703` | `ub_verifier` | Uninitialized memory read |
| `E0704` | `ub_verifier` | Overlapping exclusive/`noalias` aliasing violation |
| `E0705` | `ub_verifier` | Unaligned MMIO access |
| `E0706` | `ub_verifier` | Signed `i64` arithmetic overflow |
| `E0801` | `comptime` | Forbidden effect in compile-time evaluation |
| `E0802` | `comptime` | Compile-time step limit exceeded |
| `E0803` | `comptime` | Compile-time target function not found |
| `E0807` | `comptime` | Unsupported operation in compile-time evaluator |
| `E0901` | `ffi_audit` | `extern "C"`, raw pointer, or MMIO outside `unsafe` |
| `E0902` | `ffi_audit` | `extern "C"` call missing `effects [ffi]` |
| `E0903` | `ffi_audit` | `fef9.lock.json` SHA-256 mismatch |
| `E1001` | `modules` | Circular module or include dependency |
| `E1002` | `effects`/`pkg` | Dependency exceeded `max_effects` sandbox |
| `E1003` | `pkg` | Package checksum/signature mismatch |
| `E1004` | `pkg` | SemVer resolution conflict |
| `E1005` | `modules`/`pkg` | Missing module or package error |
| `L0101` | `lint` | Non-`snake_case` function name (warning) |
| `L0102` | `lint` | Public function missing explicit `effects [...]` (warning) |
| `L0103` | `lint` | `pure fn` declaring impure effect (error) |
| `L0104` | `lint` | Unreachable `match` arm (warning) |

### 7.4 `v1.0.0` Stability & Self-Hosting Policy
1. **Backward compatibility:** Starting at `v1.0.0`, syntax, primitive layouts, effect names, and diagnostic codes `E0101`-`E1005` / `L0101`-`L0104` are stable across minor (`1.x`) releases. Breaking changes require a major version bump and migration note.
2. **Deprecation policy:** Deprecated features emit warnings for at least one minor release cycle before removal in a major release.
3. **Self-hosting conformance:** A compiler release is conformant when Stage-2 and Stage-3 produce bit-for-bit identical LLVM IR (`SHA-256(stage2.ll) == SHA-256(stage3.ll)`), Stage-0 passes 100% of `tests/conformance/`, and Stage-2 passes 100% of `STAGE2: yes` conformance tests.
