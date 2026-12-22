---
name: Bug report
about: Report a compiler bug, miscompilation, or diagnostic mismatch
labels: bug
---

## Summary
Describe the bug concisely.

## Environment
- FEF9 version (`fef9c --version`):
- OS & architecture:
- LLVM / Clang version (`clang --version`):
- Mode (`--mode=managed` or `--mode=bare`):

## Minimal Reproducer (`.fef9`)
```fef9
module repro

pub fn main() -> i32
    effects [no_alloc]
{
    return 0
}
```

## Expected Behavior
What should have happened (including expected diagnostic code if negative test)?

## Actual Output
Paste exact stdout/stderr and exit code.
