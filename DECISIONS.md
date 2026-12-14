# DECISIONS.md — Solara-Ground Architecture Decision Records

This document records key technical decisions and the engineering reasoning behind `Solara-Ground`.

---

## ADR-001: Native Rust + `wgpu` / `winit` Graphics Stack (Windows & Linux)
- **Decision:** Build `Solara-Ground` directly on `wgpu` (Vulkan on Linux/Windows, DirectX 12 on Windows) and `winit` in native Rust (`edition = "2024"`, `rust-version = "1.88"`) with WGSL shaders.
- **Reasoning:** Avoids JVM garbage-collection stutters and legacy OpenGL driver bottlenecks while delivering predictable frame pacing and low RAM/VRAM consumption.

## ADR-002: Cache-Line-Aligned `16`-Byte Smooth-AO Voxel Vertices + Dual-Path Greedy/Model Meshing
- **Decision (Updated Phase 14):** Pack `1/1024`-block sub-millimeter position (`3 x 16b`), `11`-bit stitched atlas `tile_id` (`0..2047`), greedy wrap flag, `0.5`-texel `(u, v)`, 4-sample smooth Sky + Block light sums (`0..60`), corner AO (`0..3`), directional shade (`0..3`), and `RGBA8` biome tint into `16` bytes (`4 x u32`, `1` quad = `64` bytes = `1` cache line). Keep fast 2D Greedy Meshing for full cubes alongside a non-cube quad emitter for `blockstates`/`models` JSON shapes.
- **Reasoning:** Supports rotated non-cube JSON models (stairs, fences, torches, lanterns), `2,048` stitched block textures without array-layer limits, and per-vertex smooth lighting + anisotropic AO inside the single-VBO GPU Mega-Buffer with zero extra draw calls.

## ADR-003: Single-VBO GPU Mega-Buffer + `multi_draw_indexed_indirect`
- **Decision:** Store active chunk meshes inside a sub-allocated single GPU Mega-Buffer and batch visible chunk draws using camera frustum culling and indirect draw commands.
- **Reasoning:** Minimizes CPU-to-GPU state changes and eliminates frame-time spikes when streaming new chunks.

## ADR-004: Strict Online-Mode Production Builds & Redacted `SessionConfig`
- **Decision:** Require legitimate Microsoft/Mojang session credentials in default/release builds (`dev-offline` gated strictly behind a non-default local test feature) and redact access tokens in `Debug` / log output.
- **Reasoning:** Respects official Minecraft account ownership rules and prevents accidental credential leaks in logs or crash reports.

## ADR-005: Two-Stage Runtime Asset Loading (Zero Mojang Asset Redistribution)
- **Decision:** Load official `.png` textures and game assets at runtime from the player's local official game directory (`--assets-dir`), with clean-room procedural color/PCM audio fallbacks when absent.
- **Reasoning:** Ensures 100% Mojang EULA compliance and allows headless CI builds on Linux and Windows to run with zero copyrighted files in the repository.

## ADR-006: Playable-First 7-Stage / 46-Phase Roadmap
- **Decision (2026-11-29):** Re-plan from `Phase 0–30` to `Phase 0–45`, grouped into `Stage 0`–`Stage 6`. Stage 1 (`Phases 11–18`) is reserved for everything needed for a fully playable client (mining, mouse container screens, recipe book, real block models + smooth lighting, fluids, `.ogg` audio, skins, title/options menus, singleplayer, enchanting) before dimensions, redstone, and long-tail content.
- **Reasoning:** Delivers a usable client early and keeps each phase small enough to test and CI-verify.

## ADR-007: Singleplayer via a Separate Local Server Process
- **Decision:** Singleplayer will launch a separately installed local server binary bound to `127.0.0.1` and connect to it over the standard protocol, instead of embedding server code in this repository.
- **Reasoning:** Keeps this repository self-contained with zero cross-repository code dependencies, while matching how Vanilla runs an internal server.

## ADR-008: Clean-Room Only — No Code From Other Reimplementations of Uncertain Provenance
- **Decision:** Do not import or port source code from third-party Minecraft reimplementations whose provenance may include decompiled Mojang code, regardless of their stated open-source license. General-purpose crates from `crates.io` remain allowed.
- **Reasoning:** An open-source license on a derivative work does not remove Mojang's rights; importing such code could taint this project and expose it to takedown.

## ADR-009: Pure-Rust OGG Vorbis (`lewton`) + Strict `textures.minecraft.net` Host Allowlist
- **Decision (2026-12-07, Phase 16):** Decode local Mojang `.ogg` Vorbis streams using pure-Rust `lewton` (avoiding C/FFI `libvorbis` toolchains on Windows/Linux CI) with procedural 16-bit PCM fallback when offline assets are absent, and strictly restrict decoded `PLAYER_INFO_UPDATE` profile skin/cape URLs to `https://textures.minecraft.net/texture/...`.
- **Reasoning:** Keeps Windows & Linux cross-compilation self-contained while preventing arbitrary SSRF/third-party image fetches from untrusted multiplayer servers.

## ADR-010: Dedicated Additive Glint Shader (`glint.wgsl`) & Zero-Allocation `UiSlotDisplay`
- **Decision (2026-12-14, Phase 18):** Implement enchanted item shimmer as a dedicated additive WGSL pipeline (`glint.wgsl`, scrolling dual-wave violet bands) for 3D held/dropped items alongside animated diagonal shimmer quads in `ground-ui`, while keeping `UiSlotDisplay` `Copy` with inline enchantment/name metadata (`[(u8, u8); 6]`, `[u8; 32]`).
- **Reasoning:** Avoids heap allocations per HUD frame and keeps enchanted item rendering self-contained without requiring Mojang's `enchanted_glint_*.png` files in CI or clean-room builds.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
