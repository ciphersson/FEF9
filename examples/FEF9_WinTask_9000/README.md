# FEF9 WinTask 9000 v2.1 PRO

The ultimate sleek, modern, **Administrator-elevated** Windows 10/11 Task Manager replacement written **100% in [FEF9](https://github.com/ciphersson/FEF9)** using pure native Win32, GDI, DWM, Toolhelp32, PSAPI, Advapi32, Shell32, NTDLL, and IP Helper APIs.

Built for power users: zero Electron, zero Python, zero flicker, tiny native binary with embedded custom multi-resolution EXE icon and Windows 11 native rounded edges.

- **Prebuilt Binary (302.5 KB)**: [**Download `FEF9_WinTask_9000.exe`**](releases/FEF9_WinTask_9000.exe) + [**`FEF9_WinTask_9000.exe.manifest`**](releases/FEF9_WinTask_9000.exe.manifest) *(keep both files side by side for UAC elevation & Per-Monitor V2 DPI)*
- **FEF9 Language**: https://github.com/ciphersson/FEF9
- **Author / Website**: http://Frankforrester.com
- **License**: MIT — see [LICENSE](LICENSE)

## What's New in v2.1

### All Logical CPU Cores Displayed (Up to 128 Cores)
- Uses `GetActiveProcessorCount(0xFFFF)` across all processor groups (never drops cores on >64-core or high-thread CPUs).
- Dynamically scales the grid (`2 / 4 / 6 / 8 / 12` columns) with compact top CPU card (`168px`) and **no early clipping**, so **100% of logical cores** display live per-core sparklines and `C0..CN` percentages.

### Live GPU Engine Utilization & Dedicated VRAM Usage (PDH)
- Uses Windows Performance Data Helper (`pdh.dll`):
  - `\GPU Engine(*)\Utilization Percentage` → live GPU % graph (60-sample area chart, Current & Peak %).
  - `\GPU Adapter Memory(*)\Dedicated Usage` → live dedicated VRAM Used / Total bar and readout (MB/GB).
- Displays live **GPU %** and **VRAM Used/Total** in the **Performance → GPU & VRAM** tab, **Status Bar**, and **Widget HUD**.

### Editable Startup Entries (`Startup` Tab)
- Lists both **Enabled** (`Run`) and **Disabled** (`RunDisabled_WinTask9000`) entries across `HKCU` and `HKLM`.
- Click any row and use **Disable / Enable** (safely moves the registry value between keys) or **Delete** (with confirmation).

---

## What's Included from v2.0

### Core Fixes & Window Polish
- **Immediate Refresh After Killing a Process**: After `Kill`, `Kill Tree`, `Kill All`, or `Delete`, WinTask sleeps briefly (`140ms`), re-enumerates processes, and **forces a display rebuild even when the list is frozen**, so dead processes disappear instantly.
- **Custom Multi-Resolution EXE Icon**: Embedded `assets/wintask9000.ico` (16/32/48/64/128/256 px) compiled via `windres` and linked directly into `FEF9_WinTask_9000.exe`.
- **Native Rounded Edges**: Uses `DwmSetWindowAttribute(hwnd, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, DWMWCP_ROUND)` plus rounded GDI cards and buttons.
- **Fullscreen Mode (`F11` / `Full` button)**: True borderless monitor-filling fullscreen with exact bounds restore on exit.

### Floating Always-On-Top Widget HUD (`W` / `Widget` button)
- Compact, rounded, draggable, always-on-top overlay with customizable opacity (`Op%` cycles 69% / 90% / 100%).
- Live toggle pills to show/hide: **CPU %**, **RAM %**, **Per-Core Heatmap**, **GPU VRAM**, **Net/Disk I/O**, and **Top Process**.
- 1-click **Expand** button restores the full Task Manager window.

### Upgraded Performance Suite (4 Sub-Tabs)
1. **CPU & Cores**: In-depth overall CPU graph with 0%/50%/100% scale labels, **Kernel (red overlay)** vs User split, Peak %, Base MHz, plus a **live per-core grid** for every logical processor (`NtQuerySystemInformation` class 8).
2. **Memory**: Physical RAM graph with In Use, Available, Committed, System Cache, Paged Pool, and Non-Paged Pool (`GetPerformanceInfo`).
3. **GPU & VRAM**: Displays video card model(s), **Dedicated VRAM (GB & MB)**, Vendor, Driver Version, and Driver Date from registry display class keys.
4. **Disk & Net I/O**: Real-time dual-series throughput graphs for Disk Read/Write KB/s and Network Download/Upload KB/s (`GetIfTable`).

### Hardware Fingerprinter (CPU-Z Style) & OS Info (`Hardware ID` Tab)
- **Processor**: Brand string, vendor, architecture (`x64`/`ARM64`/`x86`), base clock MHz, logical core count.
- **Motherboard & BIOS (SMBIOS)**: BaseBoard manufacturer & product, system model, BIOS vendor/version/date.
- **Windows OS**: Product name, DisplayVersion, Build & UBR, hostname, active user.
- **GPU & VRAM**: Adapter name, dedicated VRAM, driver info.
- **Storage Drives**: All logical drives with live used/free GB and color-coded capacity bars.

### Process Explorer / System Informer + 10 Power-User Features
1. **Freeze / Pause Process List (`Space`)** — lock rows in place while inspecting/killing.
2. **Process Tree View Toggle** (`Tree View` / `Flat View`) — indents child processes under parents.
3. **Live TCP Connections / Open Ports Tab** (`GetExtendedTcpTable`) — PID, process name, local/remote IP:Port, state (`LISTEN`, `ESTABLISHED`, etc.).
4. **Batch Kill by Name** (`Kill All` button) — kills every instance of the selected process name and refreshes immediately.
5. **1-Click RAM Trimmer** (`Trim RAM` button via `EmptyWorkingSet`) — reclaims unused working set memory across processes.
6. **CPU Affinity Quick Controls** (`All`, `Half 1`, `Half 2` via `SetProcessAffinityMask`) in Deep Inspector.
7. **Watchdog / Spike Highlighter** — tracks Peak CPU % per process and flags runaway processes with danger dots.
8. **Quick Copy Forensic Summary** (`Copy` button in Deep Inspector) — copies PID, PPID, CPU, Peak, Memory, and Path to clipboard.
9. **Online Process Lookup** (`Search` button in Deep Inspector) — opens a quick browser search for unknown processes.
10. **Elevated CMD Launcher (`Run CMD`) & Forensic Reports (HTML / CSV / JSON)** — reports now include hardware fingerprint, motherboard/BIOS, GPU VRAM, OS version, and peak CPU data.

### About Tab
- Direct clickable links to:
  - **FEF9 Language on GitHub**: https://github.com/ciphersson/FEF9
  - **Frankforrester.com**: http://Frankforrester.com

## Keyboard Shortcuts

| Key | Action |
|-----|--------|
| `Space` | Freeze / Resume process list |
| `F11` | Toggle Fullscreen mode |
| `W` | Toggle Floating Widget HUD |
| `T` | Toggle Dark / Light theme |
| `1` – `9` | Switch tabs |
| `Enter` | Open Deep Inspector for selected process |
| `Delete` | Terminate selected process (with immediate refresh) |
| `F5` | Force refresh all tabs |
| `Esc` | Exit Fullscreen or Widget mode |
| `Up` / `Down` | Move selection |

## Building from Source (FEF9 + LLVM 20 + Icon Resource)

```powershell
# 1. Generate icon and compile resource object (once; wintask9000.ico is already included)
powershell -ExecutionPolicy Bypass -File assets\gen_icon.ps1
cd assets
windres -i app.rc -O coff -o app_res.o
cd ..

# 2. Type-check & emit LLVM IR via FEF9 compiler
..\..\fef9c\target\release\fef9c.exe check src\main.fef9
..\..\fef9c\target\release\fef9c.exe build `
    src\main.fef9 --release --gui `
    -luser32 -lgdi32 -ldwmapi -lkernel32 -ladvapi32 -lshell32 -lpsapi -lntdll -liphlpapi -lpdh `
    -o FEF9_WinTask_9000.exe

# 3. Link embedded icon resource into the final EXE
clang -O3 -march=native `
    FEF9_WinTask_9000.ll assets\app_res.o `
    -o FEF9_WinTask_9000.exe `
    "-Wl,/SUBSYSTEM:WINDOWS,/ENTRY:mainCRTStartup" `
    -luser32 -lgdi32 -ldwmapi -lkernel32 -ladvapi32 -lshell32 -lpsapi -lntdll -liphlpapi -lpdh
```

Keep `FEF9_WinTask_9000.exe.manifest` beside `FEF9_WinTask_9000.exe` for automatic UAC Administrator elevation and Per-Monitor V2 DPI awareness.

## License

MIT — see [LICENSE](LICENSE).
