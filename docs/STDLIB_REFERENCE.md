# FEF9 `v1.2.1` Standard Library Reference

FEF9's standard library lives at top-level `std/` (`21` pure-FEF9 `.fef9` modules). Core zero-OS modules work in both `--mode=managed` and `--mode=bare`; OS modules are strictly rejected in `--mode=bare` (`E0501`).

---

## 1. Core & Auto-Injected Modules

| Module | File | Key Types & Functions | Bare-Metal Safe? |
| --- | --- | --- | --- |
| `core` | `std/core.fef9` | `Option<T>` (`Some`/`None`), `Result<T, E>` (`Ok`/`Err`), `Poll<T>` (`Ready`/`Pending`), `YieldOnce` (`new`, `poll`), `Drop`, `?` propagation | Yes |
| `std::string` | `std/string.fef9` | `String` (`new`, `with_capacity`, `from`, `from_cstr`, `len`, `is_empty`, `clear`, `reserve`, `push_byte`, `push_str`, `push_i64`, `push_bool`, `as_str`, `as_cstr`, `eq_str`, `eq`, `Drop`) | Allocator-backed |
| `std::arena` | `std/arena.fef9` | `Arena<T>` (`with_capacity`, `alloc`, `try_alloc`, `get`, `get_checked`, `set`, `reset`, `Drop`), `ArenaRef<T>` (packed 8B `Copy` handle with `(arena_id_16 << 16) | gen_16` tag), `ByteArena` (`with_capacity`, `alloc_bytes`, `read_u8`, `write_u8`, `reset`, `Drop`), `ArenaBytes` (`Copy` handle) | Allocator-backed |
| `std::collections` | `std/collections.fef9` | `Box<T>` (`new`, `get`, `set`, `as_ptr`, `Drop`), `Vec<T>` (`new`, `with_capacity`, `len`, `is_empty`, `clear`, `reserve`, `push`, `pop`, `get`, `set`, `as_slice`, `Drop`), `HashMap<K, V>` | Allocator-backed |
| `std::sync` | `std/sync.fef9` | `AtomicI64`, `AtomicBool` (`seq_cst`), `MutexI64`, `Channel<T>` (`effects [concurrent]`) | Managed |
| `std::thread` | `std/thread.fef9` | `JoinHandle`, `spawn`, `sleep_ms`, `yield_now` (`effects [concurrent]`) | Managed |

---

## 2. Pure-FEF9 Utility & Crypto Modules (Zero `extern "C"`)

| Module | File | Key Capabilities |
| --- | --- | --- |
| `std::utf8` | `std/utf8.fef9` | UTF-8 validation, codepoint counting, indexing, iteration |
| `std::sort` | `std/sort.fef9` | Pure-FEF9 sorting helpers (integers, strings) |
| `std::regex` | `std/regex.fef9` | Pure-FEF9 regular expression matching and counting |
| `std::json` | `std/json.fef9` | Hardened RFC 8259 JSON helpers (`json_skip_ws`, `json_skip_string`, `json_parse_i64`, `json_validate`, `json_validate_bytes`, `json_max_depth`, `json_max_input_bytes`) |
| `std::json_derive` | `std/json_derive.fef9` | Pure-FEF9 `@json` derive serialization/deserialization runtime helpers (extracted from `fef9c/src/reflection.rs`) |
| `std::crypto` | `std/crypto.fef9` | `ct_eq`, `bytes_to_hex`, `sha256_bytes`, `sha256_hex` (FIPS 180-4), `hmac_sha256`, `hmac_sha256_hex` (RFC 4231), `chacha20_block`, `chacha20_xor`, `poly1305_mac` (RFC 8439), `chacha20_poly1305_seal`, `chacha20_poly1305_open` |

*(Crypto note: SHA-512, HKDF, AES-GCM, X25519, and Ed25519 are planned follow-ups beyond the verified `v1.0.0` ChaCha20-Poly1305 / SHA-256 / HMAC suite.)*

---

## 3. Managed OS & Networking Modules

| Module | File | Required Effect | Key APIs |
| --- | --- | --- | --- |
| `std::time` | `std/time.fef9` | `time` | `Duration`, `Instant::now`, `elapsed_ns`, `elapsed_ms`, `unix_timestamp`, `sleep_ms` |
| `std::fs` | `std/fs.fef9` | `io`, `alloc` | `File::open`, `File::create`, `read`, `write`, `write_str`, `seek`, `flush`, `close`, `Drop`, `exists`, `is_dir`, `create_dir`, `remove_file`, `read_dir` |
| `std::io` | `std/io.fef9` | `io` | `write_stdout`, `write_stderr`, `read_stdin` |
| `std::env` | `std/env.fef9` | `env`, `alloc` | `var`, `set_var`, `current_dir`, `temp_dir`, `args` |
| `std::process` | `std/process.fef9` | `proc`, `alloc` | `Output`, `run_command`, `exit_process` |
| `std::rand` | `std/rand.fef9` | `rand` | `fill_bytes`, `next_u64`, `range_i64` (Windows `BCryptGenRandom`, Linux `getrandom`, macOS `arc4random_buf`) |
| `std::net` | `std/net.fef9` | `net`, `alloc` | `TcpStream`, `TcpListener`, `UdpSocket` (with `Drop`), `dns_resolve` |
| `std::http` | `std/http.fef9` | `net`, `alloc` | `HttpResponse`, `http_get`, `http_post`, `http_serve_once`, `https_get` (WinHTTP TLS on Windows) |

---

## 4. Core Compiler Intrinsics / Builtins

- **Memory:** `alloc_bytes(n)`, `alloc_uninit(n)`, `realloc_bytes(p, n)`, `free_bytes(p)`, `memcpy_bytes(dst, src, n)`, `memcmp_bytes(a, b, n)`, `cstr_len(s)`, `sizeof(T)`
- **Pointers (reads/writes require `unsafe`):** `ptr_add(p, off)`, `ptr_to_u64(p)`, `u64_to_ptr(u)`, `ptr_read_u8/u32/u64/f32/f64`, `ptr_write_u8/u32/u64/f32/f64`
- **Hardware / Bare-Metal (`unsafe` + `hw_io`):** `mmio_read8/32`, `mmio_write8/32`, `nop()`, `wfe()`
- **Printing (`io`):** `print_str`, `println_str`, `print_str_slice`, `println_str_slice`, `print_i64`, `print_u64`, `print_i128`, `print_u128`, `print_f32`, `print_f32_fixed`, `print_f64`, `print_f64_fixed`, `print_hex`
- **Numeric:** `sqrt`, `fma`, `checked_add_i64`, `matmul_f64`, `matmul_f64_colmajor`, `matmul_f32`
