# Old Wolf RX560 — Rust Launcher

A new Rust launcher project inspired by the layout and workflow of **Old Wolf / SimLauncher** from [bymsec/victory-rx580](https://github.com/bymsec/victory-rx580). This repository contains launcher source only; it does not include the game, game data, Lossless Scaling, or the VIctory runtime binary.

## Current direction

- Preserve the Old Wolf dark layout and workflow: game selection, hardware summary, quick presets, display/GPU/memory settings, live output, Prepare Shaders, Play, and Stop.
- Select the Lossless Scaling executable with a native file picker. When launched, the app uses the executable's own folder as its working directory.
- Detect installed display adapters and their reported dedicated memory from Windows registry data.
- Offer a conservative starting profile for a 4 GB GPU and 16 GB system RAM.
- Use the VIctory runtime's documented environment variables for texture size, texture pool, L0 overflow, render scale, and adapter selection.
- Recommend Radeon Vega 11 as the Lossless Scaling secondary GPU when detected, without pretending to change Lossless Scaling's own Preferred GPU setting.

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

These values follow the conservative 4 GB / low-system-memory profile documented in the upstream SimLauncher reference. They are starting points, not measured guarantees for an RX 560.

**Important:** VICTORY_TEXTURE_MAX limits the maximum texture size selected by the runtime. VICTORY_L0_MAX_MB and the pool settings tune the runtime's allocation behavior. They do not impose a universal hardware-level VRAM quota on Windows or prevent every allocation by the game/driver.

## Lossless Scaling and Vega 11

The launcher can open the selected Lossless Scaling executable directly and set its working directory to that executable's parent folder. Set the preferred adapter in the app itself:

**Lossless Scaling → Settings → GPU & Display → Preferred GPU → Radeon Vega 11**

The launcher does not silently edit Lossless Scaling's private configuration or claim the GPU has switched automatically. For dual-GPU LSFG, the Lossless Scaling guide recommends routing the output display through the secondary GPU; the result depends on the motherboard display connection, RAM bandwidth, driver, resolution, and frame-generation settings.

The VIctory runtime's legacy VICTORY_IGPU_FG option is intentionally not used. Lossless Scaling handles its own frame generation.

## Build (Windows)

Requirements:
- Rust stable (the current eframe release requires a recent Rust toolchain).
- Visual Studio Build Tools with the **Desktop development with C++** workload / MSVC linker.
- Windows 10/11 x64.

```powershell
cargo build --release
```

The executable is written to target/release/old-wolf-rx560.exe.

## First run

1. Select the folder containing your own game_scarlett_master.exe using **Browse Folder** or select the executable directly.
2. Select the matching VIctory runtime executable (victory.exe or SimLauncherCore.exe) from a release you obtained separately.
3. Optionally select the Lossless Scaling executable from its install folder.
4. If Vega 11 is listed, launch Lossless Scaling and set its Preferred GPU manually to Vega 11.
5. Use **Prepare Shaders** once for the selected game folder, then **PLAY**.

No game files or proprietary runtime binaries are redistributed by this project. Use only game files and software you are legally entitled to use.

## Notes

- This is an early implementation. It has not yet been built or run on the target RX 560 machine.
- No claim is made that the game is stable or playable on the RX 560. The upstream Old Wolf project reports testing primarily on an RX 580 8 GB and recommends 32 GB RAM; a 16 GB system is below that recommendation.
- The launcher displays detected hardware and runtime output. It does not guarantee prevention of GPU hangs, out-of-memory failures, or driver resets.
- The launcher source is GPL-3.0-or-later. See NOTICE.md for upstream attribution.
