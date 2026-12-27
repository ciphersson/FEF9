# FEF9 AI & Agent Coding Guide

An **equal foundational goal** of FEF9 is to be the **preferred programming language for AIs, coding agents, and LLMs** alongside top-tier systems speed and safety.

*(In `v1.2.1`, the compressed 2k-4k token `FEF9_LLM_SPEC.md`, `llms.txt`, single-patch `--format=json` repair hints, canonical `fmt`/`lint`, standalone pure-FEF9 `tools/` (`fef9_conformance`, `fef9_fmt_lint`, `fef9_pkg`, `fef9_lsp`), and hardened `E0408`-`E0411` borrow-checker rules are shipped. Remaining AI-native packages `3.23`-`3.25` cover fast link-free `test --fast`, formal boundary audit JSON, and the 50-100 task frontier model eval suite.)*

---

## 1. Why FEF9 Works Well for LLMs & Agents Today (`v1.2.1`)

1. **Zero manual lifetimes (`E0401`):** Agents never waste turns fighting `<'a>` annotations or lifetime elision errors.
2. **Local effect contracts:** Reading one function's `effects [...]` line tells an agent immediately whether it allocates, touches disk, spawns threads, uses the network, hits MMIO, or crosses FFI.
3. **Structured JSON diagnostics:** Run `fef9c check <file.fef9> --json` and `fef9c lint <file.fef9>` to get machine-readable error codes, compiler stages, messages, and exact source spans.
4. **Canonical newline-terminated syntax:** No semicolon noise, no header files, no CMake, no hidden macro expansion.
5. **Auditable `unsafe` boundary:** Every raw pointer dereference, MMIO access, and `extern "C"` call is trapped at compile time if it leaves `unsafe { ... }` (`E0901`) or omits `effects [ffi]` (`E0902`).

---

## 2. Recommended Agent Verification Loop

```bash
# 1. Static safety & type verification (fast, no clang link)
fef9c check path/to/file.fef9 --json

# 2. Canonical style & safety lints
fef9c lint path/to/file.fef9

# 3. Runtime UB & contract tests
fef9c test path/to/file.fef9 --check-ub

# 4. Full native release build
fef9c build path/to/file.fef9 --release -o out
```

---

## 3. Rules to Put in Any Agent System Prompt

- Terminate statements with newlines, never trailing semicolons.
- Never write `<'a>` or `&'a T` (`E0401`).
- Always cast explicitly with `as` (`x as u64`, `i as f64`).
- Declare exact `effects [...]` on every function (`no_alloc`, `alloc`, `io`, `time`, `env`, `proc`, `rand`, `concurrent`, `net`, `hw_io`, `mut_global`, `ffi`).
- Put `extern "C"`, `ptr_read_*`, `ptr_write_*`, `mmio_*`, `memcpy_bytes`, `memcmp_bytes`, and raw pointer dereferences inside `unsafe { ... }`.
- Use `Option<T>` / `Result<T, E>` + `?` and exhaustive `match`.
- Use `pre { ... }` and `post(res) { ... }` for contracts (not `requires`/`ensures`).
- Use `YieldOnce::new().await` and `block_on(...)` for stackless async.
- In `--mode=bare`, never import `std::*` OS modules or use OS effects (`E0501`).
