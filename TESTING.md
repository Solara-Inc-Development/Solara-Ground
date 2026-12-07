# TESTING.md — Solara-Ground Build, Test & Validation Guide

---

## 1. Exact Build, Lint & Test Commands

Run all four mandatory quality gates from the repository root (`solara-ground/`):

```bash
# 1. Strict Rustfmt formatting verification
cargo fmt --all -- --check

# 2. Clippy static analysis on default release-safe (online-mode only) build
cargo clippy --workspace --all-targets -- -D warnings

# 3. Clippy static analysis across all local dev-test features
cargo clippy --workspace --all-targets --all-features -- -D warnings

# 4. Full unit & cross-crate integration test suite
cargo test --workspace

# 5. Build optimized release client binary (online-mode only)
cargo build --release --bin solara-ground
```

---

## 2. Current Automated Test Results (`Phase 15` Baseline)

**Total Passing Tests:** **`31 / 31`** (`0` failures, `0` warnings on `rustc 1.100.0` across Linux `x86_64` and Windows `x86_64`)

| Crate / Target | Tests | Validated Subsystems |
| :--- | :---: | :--- |
| `mc-codegen` | `1` | Generated MC `26.3` (`777`) air helper and packet IDs |
| `ground-data` | `1` | Generated MC `26.3` (`777`) item, entity hitbox, sound, particle, mob effect & tool durability/tier specs |
| `ground-effects` | `1` | Active potion effect tracking, `Speed` movement multiplier, `Night Vision` flag & timer formatting |
| `ground-progression` | `1` | Equipped Leather/Iron/Diamond armor defense points & `SET_EXPERIENCE` level state |
| `ground-protocol` | `4` | `VarInt`, network NBT, `AES-128-CFB8` stream cipher, `LoginFinished` `26.3`, `Play` survival/time/effect/experience/`PLAYER_INPUT`/`ABORT_DESTROY_BLOCK`/`minecraft:damage`, container `OPEN_SCREEN`/`CONTAINER_*`, and Recipe Book `RECIPE_BOOK_*`/`PLACE_RECIPE` codecs |
| `ground-world` | `16` | `24`-section chunk & biome decoder, runtime JSON `blockstates`/`models` inheritance/multipart loader, stitched `.mcmeta` 2D `BlockTextureAtlas` & `BiomeColormaps`, 2D Greedy + Non-Cube + Sloped Fluid Mesher (`translucent` water & emissive lava), AABB/sneak/fluid-flow physics, `Shift` ledge-guard, mining speed/crack tracker, ladder climbing, open door/trapdoor pass-through & sub-block + fluid-source 3D DDA raycasting |
| `ground-ui` | `1` | `5x7` ASCII pixel-font glyph rasterizer, Survival HUD (`10` Hearts, `10` Armor, `10` Hunger, `10` Oxygen Bubbles, underwater/on-fire overlays, XP bar), `E` Inventory/Quick-Craft layout, interactive container window slots/hit-testing/Furnace bars, and Recipe Book sidebar |
| `ground-audio` | `1` | `16`-bit PCM WAV synthesis & 3D distance sound attenuation |
| `ground-particles` | `1` | Block-break particle bursts, combat hit sparks & rain streak simulation caps |
| `ground-render` | `2` | Camera frustum plane extraction, GPU `Mega-Buffer` sub-allocator & 3D mob/arrow geometry |
| `ground-client` (unit + `client_integration`) | `2` | Redacted `SessionConfig` token safety & cross-crate world/HUD/progression/effects integration |

---

## 3. Live End-to-End Validation Procedures

1. **CLI Help & Server Ping Check:**
   ```bash
   cargo run --bin solara-ground -- --help
   cargo run --bin solara-ground -- --ping 127.0.0.1:25565
   ```
2. **Local Headless E2E Smoke Modes (`--features dev-offline` against a local `26.3` server):**
   - `--headless-smoke` (Handshake -> Login -> Configuration -> `441` chunks decode & greedy mesh + Mega-Buffer)
   - `--gameplay-smoke` (AABB physics, DDA raycast, block break/place, `/save` Anvil region files)
   - `--multiplayer-smoke` (Two-player visibility, combat, XP, Armor, Bow/Arrow, Potion Effects, Bed sleep, Door toggle, `OPEN_SCREEN` + `CONTAINER_CLICK` `3x3` Crafting Table + `CONTAINER_CLOSE`, `PLACE_RECIPE`, `oak_slab` double merge, `oak_stairs` top/east placement, `lava_bucket` + `water_bucket` -> `obsidian` + bucket refill, and PvP/Respawn)
3. **Continuous Integration (`.github/workflows/ci.yml`):**
   - Verifies **`Format Check`**, **`ubuntu-latest`** (with X11/Wayland/Vulkan headers), and **`windows-latest`** on every push and PR.

---

## 4. Known Scope Limitations (Tracked for Phases `16–45`)

- Pure-Rust `.ogg` Vorbis streaming audio (`sounds.json`) & `64x64` player skins/capes, Title/Options menus, Enchanting/Farming screens, and **Solara Launcher** integration are planned in `PHASES.md` (`Phases 16–45`) and are not marked complete yet.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
