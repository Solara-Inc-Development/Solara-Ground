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

## 2. Current Automated Test Results (`Phase 11` Baseline)

**Total Passing Tests:** **`28 / 28`** (`0` failures, `0` warnings on `rustc 1.100.0` across Linux `x86_64` and Windows `x86_64`)

| Crate / Target | Tests | Validated Subsystems |
| :--- | :---: | :--- |
| `ground-data` | `1` | Generated MC `26.3` (`777`) item, entity hitbox, sound, particle, mob effect & tool durability/tier specs |
| `ground-effects` | `1` | Active potion effect tracking, `Speed` movement multiplier, `Night Vision` flag & timer formatting |
| `ground-progression` | `1` | Equipped Leather/Iron/Diamond armor defense points & `SET_EXPERIENCE` level state |
| `ground-protocol` | `8` | `VarInt`, network NBT, `AES-128-CFB8` stream cipher, `LoginFinished` `26.3`, `Play` survival/time/effect/experience/`PLAYER_INPUT`/`ABORT_DESTROY_BLOCK`/`minecraft:damage` packet codecs |
| `ground-world` | `9` | `24`-section chunk decoder, `8`-byte 2D Greedy Mesher face culling, `LocalMojangAssets` fallback, AABB collision, `Shift` crouch ledge-guard, mining speed/crack tracker, water buoyancy, ladder climbing, open door pass-through & 3D DDA raycasting |
| `ground-ui` | `2` | `5x7` ASCII pixel-font glyph rasterizer, Survival Hearts/Armor/Hunger/XP/Effect HUD quad generation & `E` Inventory/Quick-Craft layout |
| `ground-audio` | `1` | `16`-bit PCM WAV synthesis & 3D distance sound attenuation |
| `ground-particles` | `1` | Block-break particle bursts, combat hit sparks & rain streak simulation caps |
| `ground-render` | `1` | Camera frustum plane extraction, GPU `Mega-Buffer` sub-allocator & 3D mob/arrow geometry |
| `ground-client` (unit + `client_integration`) | `2` | Redacted `SessionConfig` token safety & cross-crate world/HUD/progression/effects integration |

---

## 3. Live End-to-End Validation Procedures

1. **CLI Help & Server Ping Check:**
   ```bash
   cargo run --bin solara-ground -- --help
   cargo run --bin solara-ground -- --ping 127.0.0.1:25565
   ```
2. **Local Headless E2E Smoke Modes (`--features dev-offline` against a local `26.3` server):**
   - `--smoke-play` (Handshake -> Login -> Configuration -> `49+` chunk decode & greedy mesh)
   - `--smoke-break` (Block break/place round-trip + dynamic Torch/Glowstone light verification)
   - `--smoke-survival` (Combat, XP, Armor equip, Bow `3D` arrow shot, Potion Effects, Bed sleep & Door toggle)
3. **Continuous Integration (`.github/workflows/ci.yml`):**
   - Verifies **`Format Check`**, **`ubuntu-latest`** (with X11/Wayland/Vulkan headers), and **`windows-latest`** on every push and PR.

---

## 4. Known Scope Limitations (Tracked for Phases `11–45`)

- Full mouse drag/drop `CONTAINER_CLICK` container screens, JSON non-cube block models, block-hardness mining timers, durability bars, `Shift` sneak ledge-guard, `.ogg` Vorbis streaming audio, and **Solara Launcher** integration are planned in `PHASES.md` (`Phases 11–45`) and are not marked complete yet.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
