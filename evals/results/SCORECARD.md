# FEF9 Eval Suite Scorecard (reference)

- **Tasks passed:** `60/60` (`pass@1 = 100.0%`)
- **Single-turn repair rate:** `6/6` (`100.0%`)
- **Total solution tokens:** `6102` (`cl100k_base`) / `6113` (`o200k_base`)
- **Median `check --with-lint --strict` latency:** `9.46 ms`
- **Median `test --fast --check-ub` latency (zero linker):** `9.2 ms`

| Category | Passed | Total | Rate |
| --- | --- | --- | --- |
| `async_concurrency` | 6 | 6 | 100.0% |
| `bare_metal_security` | 6 | 6 | 100.0% |
| `collections_strings` | 6 | 6 | 100.0% |
| `effects_purity` | 6 | 6 | 100.0% |
| `enums_error_handling` | 6 | 6 | 100.0% |
| `generics_traits` | 6 | 6 | 100.0% |
| `numeric_matrix` | 6 | 6 | 100.0% |
| `ownership_borrow` | 6 | 6 | 100.0% |
| `single_turn_repair` | 6 | 6 | 100.0% |
| `syntax_control` | 6 | 6 | 100.0% |
