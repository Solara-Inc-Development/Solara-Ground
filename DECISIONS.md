# DECISIONS.md — Solara-Ground Architecture Decision Records

This document records key technical decisions and the engineering reasoning behind `Solara-Ground`.

---

## ADR-001: Native Rust + `wgpu` / `winit` Graphics Stack (Windows & Linux)
- **Decision:** Build `Solara-Ground` directly on `wgpu` (Vulkan on Linux/Windows, DirectX 12 on Windows) and `winit` in native Rust (`edition = "2024"`, `rust-version = "1.88"`) with WGSL shaders.
- **Reasoning:** Avoids JVM garbage-collection stutters and legacy OpenGL driver bottlenecks while delivering predictable frame pacing and low RAM/VRAM consumption.

## ADR-002: Tightly Packed `8`-Byte Voxel Vertices + 2D Greedy Meshing
- **Decision:** Pack voxel position, face normal, greedy quad dimensions, texture/color index, and `4`-bit Sky + Block light into `8` bytes per vertex, merged across coplanar `16x16` slices on `rayon` worker threads.
- **Reasoning:** Cuts vertex memory bandwidth by `4x–8x` compared to naive `32–48` byte float vertex layouts and dramatically reduces rendered quad counts.

## ADR-003: Single-VBO GPU Mega-Buffer + `multi_draw_indexed_indirect`
- **Decision:** Store active chunk meshes inside a sub-allocated single GPU Mega-Buffer and batch visible chunk draws using camera frustum culling and indirect draw commands.
- **Reasoning:** Minimizes CPU-to-GPU state changes and eliminates frame-time spikes when streaming new chunks.

## ADR-004: Strict Online-Mode Production Builds & Redacted `SessionConfig`
- **Decision:** Require legitimate Microsoft/Mojang session credentials in default/release builds (`dev-offline` gated strictly behind a non-default local test feature) and redact access tokens in `Debug` / log output.
- **Reasoning:** Respects official Minecraft account ownership rules and prevents accidental credential leaks in logs or crash reports.

## ADR-005: Two-Stage Runtime Asset Loading (Zero Mojang Asset Redistribution)
- **Decision:** Load official `.png` textures and game assets at runtime from the player's local official game directory (`--assets-dir`), with clean-room procedural color/PCM audio fallbacks when absent.
- **Reasoning:** Ensures 100% Mojang EULA compliance and allows headless CI builds on Linux and Windows to run with zero copyrighted files in the repository.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
