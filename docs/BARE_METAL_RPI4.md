# Bare-Metal Raspberry Pi 4 Guide

FEF9 compiles freestanding AArch64 kernels directly to ELF64 (`EM_AARCH64=183`) and raw `kernel8.img` binaries with **zero OS dependencies** and **zero runtime**.

---

## 1. Safety Guarantees in `--mode=bare`

When `--mode=bare` is passed:
- Importing OS `std::*` modules is rejected at compile time (`E0501`).
- OS effects (`io`, `alloc`, `ffi`, `net`, `proc`, `env`, `time`, `rand`, `concurrent`) are rejected (`E0501`).
- Allowed effects: `no_alloc`, `hw_io`, `mut_global`.
- `@no_mangle pub fn kernel_main()` triggers automatic emission of the AArch64 `_start` boot stub:
  - Parks secondary cores (1-3) via `mpidr_el1` + `wfe`.
  - Transitions EL3/EL2 to EL1 (in Stage-0 boot stub) and enables FP/SIMD.
  - Initializes `sp` to `__stack_top`.
  - Zeroes `.bss` (`__bss_start`..`__bss_end`).
  - Branches to `kernel_main`.

---

## 2. Building `kernel/hello_rpi4.fef9`

### With Stage-0 (`fef9c`)
```bash
fef9c build kernel/hello_rpi4.fef9 \
  --mode=bare \
  --release \
  --linker-script=kernel/rpi4_linker.ld \
  --raw-bin=kernel/kernel8.img \
  -o kernel/hello_rpi4.elf
```

### With Stage-2 Self-Hosted Compiler (`fef9c_stage2`)
```bash
fef9c_stage2 build kernel/hello_rpi4.fef9 \
  --mode=bare \
  --release \
  --linker-script=kernel/rpi4_linker.ld \
  --raw-bin=stage2_kernel8.img \
  -o stage2_hello_rpi4.elf
```

### With DWARF v5 Debug Info
Add `-g` to emit `.debug_info` and `.debug_line` sections for GDB/LLDB debugging.

---

## 3. Verifying the Output ELF

```bash
llvm-nm kernel/hello_rpi4.elf
# Expect both _start and kernel_main symbols
```

For physical hardware validation steps across Pi 4B, Pi 400, and CM4, follow [`kernel/PI4_HARDWARE_TEST.md`](../kernel/PI4_HARDWARE_TEST.md). Hardware boot claims are only marked confirmed after testing on real silicon.
