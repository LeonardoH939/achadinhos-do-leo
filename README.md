# Old Wolf RX560 — Rust Launcher

An independent Rust launcher inspired by the layout and workflow of **Old Wolf / SimLauncher** from [bymsec/victory-rx580](https://github.com/bymsec/victory-rx580). This repository contains launcher source only; it does not include the game, game data, Lossless Scaling, or the VIctory runtime binary.

## What is implemented

- Old Wolf-inspired dark interface with game selection, hardware summary, presets, display/GPU/memory settings, live output, Prepare Shaders, Play, and Stop.
- Native file pickers for the game executable, VIctory runtime, and Lossless Scaling executable.
- Lossless Scaling opens from its own install folder when selected.
- Windows display-adapter detection and dedicated-memory reporting.
- Windows physical RAM, active page-file capacity, available RAM, and system-wide commit-limit diagnostics (using GetPerformanceInfo).
- Live system monitor refreshed about once per second: physical RAM used/available, system commit used/available, active page-file capacity, VIctory process private memory, and total CPU utilization.
- Optional memory watchdog using the VIctory runtime process private-byte count and available physical RAM.
- Native VIctory frame generation selection: off, 2x, or 3x; on the same GPU or a selected secondary hardware adapter.
- Conservative profile for a 4 GB GPU and 16 GB system RAM.

## RX 560 / 16 GB starting profile

| Setting | Initial value |
|---|---:|
| Output | 1280×720 |
| Internal render scale | 0.5 |
| Texture size cap | 512 |
| Texture pool block | 8 MB |
| L0 overflow limit | 1536 MB |
| Pool spare / staging blocks | 2 / 1 |
| Extra room for render targets | 256 MB |
| Extra room reserved for GPU buffers | 256 MB |
| Memory watchdog | On |
| Watchdog private-memory limit | 27 GB |
| Minimum available physical RAM | 1.5 GB |

These values follow the conservative 4 GB / low-system-memory profile documented in the upstream SimLauncher reference. They are starting points, not measured guarantees for an RX 560.

**Important:** VICTORY_TEXTURE_MAX limits the maximum texture size selected by the runtime. VICTORY_L0_MAX_MB and the pool settings tune the runtime's allocation behavior. They do not impose a universal hardware-level VRAM quota on Windows or prevent every allocation by the game/driver.

## Page file and system commit

The launcher reads the system-wide commit limit with GetPerformanceInfo and displays:
- Physical RAM installed and currently available.
- Estimated active page-file capacity (system commit limit minus physical RAM).
- Total commit limit (RAM plus page files).
- Remaining commit capacity.

The upstream Old Wolf v0.3.5 README gives a general minimum of a 24 GB page file or more for PCs with 16–24 GB RAM, while allowing a System Managed page file. Its detailed System Check guide is stricter: for a 16 GB RAM PC it lists 48 GB initial / 64 GB maximum on an SSD and warns when total commit is below 56 GB. This launcher displays the measured values and opens Windows' Virtual Memory settings; it does not silently change system paging configuration. With a dynamically sized page file, the displayed value is the currently active capacity, not necessarily the configured maximum.

Microsoft explains that page-file sizing depends on peak system commit and crash-dump requirements. A larger page file increases commit capacity, but it does not turn disk storage into physical RAM or guarantee that a memory-heavy game will run smoothly.

## Live system monitor

The main window includes a compact live monitor intended to stay visible on a second display while the game runs on the primary display. It refreshes approximately once per second and shows:
- System-wide physical RAM in use and available.
- System-wide committed memory and remaining commit capacity.
- Estimated currently active page-file capacity.
- Private memory attributed to the VIctory runtime process.
- Total CPU utilization across logical processors.

The physical RAM and system-commit counters are system-wide and therefore include the game and other running applications. The VIctory private-memory figure is a separate per-process value; if a runtime version delegates the game to another process, that second process is not included in this individual figure. Detected GPU memory is currently adapter capacity only; live per-GPU VRAM usage is not yet reported. The launcher window can be moved to the vertical monitor while the game stays on the horizontal monitor.

## Memory watchdog

The watchdog is enabled by default. Every two seconds it checks the VIctory process and available physical RAM; it stops the runtime if private memory exceeds the configured limit (27 GB by default) or available physical RAM drops below the configured floor (1.5 GB by default). These are the upstream Old Wolf v0.3.5 protection thresholds. The watchdog can be disabled in the interface, but that can allow Windows to become unresponsive if the system runs out of memory.

## Frame generation options

The launcher exposes the frame-generation paths present in the VIctory runtime:
- **Off**
- **2x / 3x on the same GPU**, using VICTORY_IGPU_FG_DEVICE=same.
- **2x / 3x on a secondary GPU**, using VICTORY_IGPU_ADAPTER to select a distinct hardware adapter.

The secondary-adapter path in VIctory v0.3.5 prefers Intel when multiple adapters are available, but its adapter selection can be filtered by name; an AMD Radeon Vega 11 can be selected when detected. This built-in runtime frame generation is separate from Lossless Scaling.

Use only one frame-generation system per run: native VIctory FG or Lossless Scaling FG. Running both on top of one another is not a supported configuration.

## Lossless Scaling and Vega 11

The launcher can open the selected Lossless Scaling executable directly and set its working directory to that executable's parent folder. Set its preferred adapter inside the application:

**Lossless Scaling → Settings → GPU & Display → Preferred GPU → Radeon Vega 11**

For a dual-GPU Lossless Scaling setup, the dual-GPU guide recommends connecting the display to the secondary GPU (for the Vega 11, the motherboard video output) and selecting that GPU as Lossless Scaling's Preferred GPU. Performance depends on the APU's memory bandwidth, display connection, driver, output resolution, and LSFG mode. The launcher does not edit Lossless Scaling's private settings.

## Build (Windows)

Requirements:
- Rust stable.
- Visual Studio Build Tools with the **Desktop development with C++** workload / MSVC linker.
- Windows 10/11 x64.

```powershell
cargo build --release
```

The executable is written to target/release/old-wolf-rx560.exe. The GitHub Actions workflow also builds the Windows executable and uploads it as the `old-wolf-rx560-windows-x64` artifact for 14 days; open the latest successful run on the `rust-rx560-launcher` branch and download it from the Artifacts section.

## First run

1. Select the folder containing your own game_scarlett_master.exe using **Browse Folder** or select the executable directly.
2. Select the matching VIctory runtime executable (victory.exe or SimLauncherCore.exe) from a release you obtained separately.
3. Optionally select the Lossless Scaling executable from its install folder.
4. Check the detected GPUs. For dual-GPU LSFG, set Vega 11 as Preferred GPU inside Lossless Scaling and connect the output display to the motherboard video output.
5. Review the commit/page-file status and use the Virtual Memory Settings button if Windows needs adjustment.
6. Use **Prepare Shaders** once for the selected game folder, then **PLAY**.

No game files or proprietary runtime binaries are redistributed by this project. Use only game files and software you are legally entitled to use.

## Notes

- This is an early implementation. It has not been tested on the target RX 560 / Vega 11 PC.
- The upstream Old Wolf project reports its primary testing on an RX 580 8 GB and recommends 32 GB RAM; a 16 GB system is below that recommendation. Page-file space can help with commit capacity but is not a substitute for physical RAM.
- The launcher does not guarantee prevention of GPU hangs, out-of-memory failures, or driver resets.
- The launcher source is GPL-3.0-or-later. See NOTICE.md for upstream attribution.
