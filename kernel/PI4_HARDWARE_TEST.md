# Raspberry Pi 4 Bare-Metal Hardware Validation Checklist (`kernel/hello_rpi4.fef9`)

This checklist covers real-hardware validation of the FEF9 AArch64 bare-metal kernel (`kernel/hello_rpi4.fef9`) across all Raspberry Pi 4 family variants.

## Validation Status (Honest Record)

| Target | RAM / Form Factor | Build Status | Boot Status |
| --- | --- | --- | --- |
| QEMU `raspi4b` | Emulated Pi 4B | Verified (`.elf` + `kernel8.img`) | Verified (automated test `bare_metal_rpi4_kernel_builds_and_boots_qemu`) |
| Raspberry Pi 4 Model B | 1 GB | Same `kernel8.img` | Pending physical hardware |
| Raspberry Pi 4 Model B | 2 GB | Same `kernel8.img` | Pending physical hardware |
| Raspberry Pi 4 Model B | 4 GB | Same `kernel8.img` | Pending physical hardware |
| Raspberry Pi 4 Model B | 8 GB | Same `kernel8.img` | Pending physical hardware |
| Raspberry Pi 400 | 4 GB keyboard PC | Same `kernel8.img` | Pending physical hardware |
| Compute Module 4 (CM4) | 1/2/4/8 GB | Same `kernel8.img` | Pending physical hardware |

Note: Do not mark any physical variant as Verified until serial UART output below is observed directly on that board.

## 1. Build the Bare-Metal Kernel

From `C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\fef9c`:

```powershell
.\target\release\fef9c.exe build ..\kernel\hello_rpi4.fef9 --mode=bare --release --linker-script=..\kernel\rpi4_linker.ld --raw-bin=..\kernel\kernel8.img -o ..\kernel\hello_rpi4.elf
```

Confirm both outputs exist:
- `kernel\hello_rpi4.elf` (ELF64 AArch64, entry `_start`, linked at `0x80000`)
- `kernel\kernel8.img` (flat raw binary loaded by the Pi 4 GPU firmware)

## 2. Prepare the FAT32 microSD Card

Raspberry Pi 4 boots from its onboard SPI EEPROM and does not need `bootcode.bin`. Format the first partition as FAT32 and place these 4 files in the root directory:

```text
/
  start4.elf      (official Raspberry Pi firmware)
  fixup4.dat      (official Raspberry Pi firmware)
  config.txt      (exact contents below)
  kernel8.img     (built from kernel/hello_rpi4.fef9)
```

Exact `config.txt`:

```ini
arm_64bit=1
enable_uart=1
uart_2ndstage=1
dtoverlay=disable-bt
```

`dtoverlay=disable-bt` frees the full PL011 UART0 peripheral at `0xFE201000` and routes it to GPIO14/15 so it matches `UART0_DR = 0xFE201000` and `UART0_FR = 0xFE201018` in `kernel/hello_rpi4.fef9`.

## 3. Connect 3.3V USB-TTL UART Adapter

Use a 3.3V logic-level adapter only (never 5V on Pi GPIO pins).

| Raspberry Pi 40-Pin Header | Signal | USB-TTL Adapter |
| --- | --- | --- |
| Pin 6 | GND | GND |
| Pin 8 | GPIO14 (UART0 TXD) | RX |
| Pin 10 | GPIO15 (UART0 RXD) | TX |

Do not connect the adapter 5V/VCC pin if powering the Pi via USB-C.

Serial terminal settings:
- Baud rate: `115200`
- Data/Parity/Stop: `8N1`
- Flow control: `None`

## 4. Expected UART Output

On power-up, after the 2nd-stage bootloader handoff to `kernel8.img` at `0x80000`, verify these exact lines appear:

```text
[FEF9-RPI4] Bare-Metal AArch64 Kernel Online!
[FEF9-RPI4] Struct + Array + Bitwise Check: PASS
[FEF9-RPI4] READY
```

After `[FEF9-RPI4] READY`, core 0 executes `wfe()` in an idle loop while secondary cores remain parked by the boot stub.

## 5. Per-Variant Sign-Off Record

When testing physical silicon, record date, board revision, EEPROM firmware version, UART adapter model, and observed output:

- [ ] Pi 4B 1 GB: Date `____-__-__`, EEPROM `________`, Output `________`
- [ ] Pi 4B 2 GB: Date `____-__-__`, EEPROM `________`, Output `________`
- [ ] Pi 4B 4 GB: Date `____-__-__`, EEPROM `________`, Output `________`
- [ ] Pi 4B 8 GB: Date `____-__-__`, EEPROM `________`, Output `________`
- [ ] Pi 400: Date `____-__-__`, EEPROM `________`, Output `________`
- [ ] CM4 (with IO board): Date `____-__-__`, EEPROM `________`, Output `________`
