## Summary
Describe what changed and why.

## Spec & Diagnostic Impact
- [ ] No normative language change, OR
- [ ] Updated `spec/FEF9_SPEC_1.0.md` and `tests/conformance/`

## Verification Checklist
- [ ] `cargo build --release` (0 warnings)
- [ ] `cargo test --test fuzz_smoke`
- [ ] `cargo test --test integration_tests`
- [ ] `fef9c test --check-ub`
- [ ] `python tests/conformance/run_conformance.py`
- [ ] Bare-metal Raspberry Pi 4 build (`--mode=bare`) stays green
