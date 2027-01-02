# FEF9 Public Idiomatic Corpus (`3.25`)

Curated, strict-lint clean, boundary-audited FEF9 reference modules spanning security, cryptography, desktop apps, bare-metal Raspberry Pi 4 MMIO, and numeric matrix pipelines.

| Module | Domain | Mode | Boundary Audit |
| --- | --- | --- | --- |
| [libfef9_sec_core.f9](security/libfef9_sec_core.f9) | Security core (constant-time compare, TLV bounds, bounded reader) | Managed | 1 documented `unsafe` (`pre` guarded) |
| [fef9_recon.f9](security/fef9_recon.f9) | Defensive service/HTTP status inspection | Managed | Zero `unsafe` |
| [hmac_token_verifier.fef9](crypto_net/hmac_token_verifier.fef9) | HMAC-SHA256 token signer/verifier (`std::crypto`) | Managed | Zero `unsafe` |
| [weather_66434_core.fef9](desktop/weather_66434_core.fef9) | Cross-platform ZIP 66434 (Hiawatha, KS) weather core (GUI: [main.fef9](../apps/weather_66434/src/main.fef9)) | Managed | Zero `unsafe` |
| [task_monitor_core.fef9](desktop/task_monitor_core.fef9) | Desktop metric ring-buffer summarizer | Managed | Zero `unsafe` |
| [rpi4_uart_boundary.fef9](bare_metal/rpi4_uart_boundary.fef9) | Raspberry Pi 4 Mini-UART aligned MMIO wrapper | `--mode=bare` | 3 documented `unsafe` |
| [arena_matrix_pipeline.fef9](numeric/arena_matrix_pipeline.fef9) | Pure `f64[2, 2]` `@` matrix pipeline | Managed | Zero `unsafe` |

Verify any module in one command:

```text
fef9c check <file> --with-lint --strict --format=json
fef9c audit <file> --strict --format=json
fef9c test <file> --fast --check-ub
```
