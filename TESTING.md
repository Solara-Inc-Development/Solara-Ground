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

## 2. Current Automated Test Results (`Phase 20` — Stage 2)

**Total Passing Tests:** **`41 / 41`** (`0` failures, `0` warnings on `rustc 1.100.0` across `cargo fmt --check`, `clippy --all-targets`, `clippy --all-targets --all-features`, and `cargo test --workspace`)

| Crate / Target | Tests | Validated Subsystems |
| :--- | :---: | :--- |
| `mc-codegen` | `1` | Generated MC `26.3` (`777`) air helper and packet IDs |
| `ground-data` | `1` | Generated MC `26.3` (`777`) item, entity hitbox (incl. potions, clouds, Boats, Minecarts, Equines, `FISHING_BOBBER` & `LEASH_KNOT`), horse armor & vehicle predicates, sound, particle, all `40` mob effect badges, `46` potion palettes & tool durability specs |
| `ground-effects` | `1` | Active potion effect tracking across all `40` effects, `Speed`/`Slowness` movement, `Haste`/`Mining Fatigue` mining, `Jump Boost`, `Slow Falling`, `Night Vision`, `Blindness`/`Darkness` & timer badges |
| `ground-progression` | `1` | Equipped Leather/Iron/Diamond armor defense points & `SET_EXPERIENCE` level state |
| `ground-protocol` | `6` | `VarInt`, network NBT, `AES-128-CFB8` stream cipher, `LoginFinished` `26.3`, `Play` survival/time/effect/experience/`PLAYER_INPUT`/`ABORT_DESTROY_BLOCK`/`minecraft:damage`, container `OPEN_SCREEN`/`MOUNT_SCREEN_OPEN`/`CONTAINER_*`/`CONTAINER_BUTTON_CLICK`/`RENAME_ITEM`/`INTERACT`/`ENTITY_EVENT`, vehicle/mount `MOVE_VEHICLE`/`PADDLE_BOAT`/`PLAYER_COMMAND`/`SET_PASSENGERS`/`SET_ENTITY_LINK`/`SET_EQUIPMENT`, full `DATA_COMPONENT_TYPE` item decoding (`enchantments`/`custom_name`/`repair_cost`/`glint_override`/`stored_enchantments`/`potion_contents=53`), `EntityMetadataUpdate` (`DATA_BABY_ID`/`DATA_WOOL_ID`/`DATA_VALUE`/cloud/arrow/potion/boat/fishing/horse serializers), Recipe Book codecs, `SOUND`/`SOUND_ENTITY`, and `PLAYER_INFO_UPDATE` profile properties |
| `ground-world` | `18` | `24`-section chunk & biome decoder, runtime JSON `blockstates`/`models` inheritance/multipart loader + crop stage/farmland/rail (`rail`/`powered_rail`/`detector_rail`/`activator_rail` straight/curved/ascending)/brewing_stand/enchanting_table/anvil/grindstone procedural models, stitched `.mcmeta` 2D `BlockTextureAtlas` & `BiomeColormaps`, 2D Greedy + Non-Cube + Sloped Fluid Mesher (`translucent` water & emissive lava), `skins` base64 profile parser + strict `textures.minecraft.net` allowlist + legacy `64x32` -> `64x64` upgrade + cape decoder, AABB/sneak/effect/fluid-flow physics, `Shift` ledge-guard, mining speed/crack tracker, ladder climbing, rail pass-through, open door/trapdoor pass-through & sub-block + fluid-source 3D DDA raycasting |
| `ground-ui` | `4` | `5x7` ASCII pixel-font glyph rasterizer, Survival HUD (`10` Hearts, `10` Armor, `10` Hunger, `10` Oxygen Bubbles, underwater/on-fire overlays, XP bar & Mount Jump Charge Bar), `E` Inventory/Quick-Craft, interactive container window slots/hit-testing/Furnace bars/Brewing Stand fuel & progress bars/Enchanting 3-offer cards/Anvil rename box & XP cost/Grindstone/Mount Chest Inventory (`0`/`5` cols)/animated slot glint/potion & multi-line enchantment tooltips, Recipe Book sidebar, `options.txt` & `servers.dat` persistence, Title/Singleplayer/Multiplayer/Options/Pause menu layout & hit-testing, and full `F3` debug overlay |
| `ground-audio` | `2` | Pure-Rust OGG Vorbis (`lewton`) error handling, `sounds.json` catalog lookup, category volume muting/scaling, stereo spatial panning & polyphonic mixer, and `16`-bit PCM WAV synthesis |
| `ground-particles` | `1` | Block-break particle bursts, combat hit sparks, love hearts, Bone Meal sparkles, potion splash bursts & swirling area clouds (`LEVEL_EVENT 2002`) & rain streak simulation caps |
| `ground-render` | `3` | Camera frustum plane extraction, GPU `Mega-Buffer` sub-allocator, `64x64` classic/slim player + cape UV meshes, GPU glint shader (`glint.wgsl`), glowing 3D `EXPERIENCE_ORB`, `SPLASH_POTION`/`LINGERING_POTION`/`AREA_EFFECT_CLOUD`/tinted `ARROW`/Boat+Oars/Minecart/Horse+Saddle+Armor/Fishing Bobber+Line & catenary Leash geometry, baby mob scaling & sheared Sheep geometry |
| `ground-client` (unit + `client_integration`) | `3` | Redacted `SessionConfig` token safety, Singleplayer world lifecycle & path-traversal guard (`local_server`), and cross-crate world/HUD/menus/`options.txt`/`F3`/progression/effects integration |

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
   - `--multiplayer-smoke` (Two-player visibility, combat, XP, Armor, Bow/Arrow, Potion Effects, Bed sleep, Door toggle, `OPEN_SCREEN` + `CONTAINER_CLICK` `3x3` Crafting Table + `CONTAINER_CLOSE`, `PLACE_RECIPE`, `oak_slab` double merge, `oak_stairs` top/east placement, `lava_bucket` + `water_bucket` -> `obsidian` + bucket refill, live `s2c::SOUND` step packet + `64x64` classic/slim skin & cape meshes, **Phase 18 Section 11**: Enchanting Table offer click -> Anvil `RENAME_ITEM` -> Grindstone disenchant `EXPERIENCE_ORB` -> Hoe tilling -> Wheat planting -> Bone Meal `age >= 2` + `EXPERIENCE_ORB`/baby-mob 3D mesh check, **Phase 19 Section 12**: Brewing Stand `OPEN_SCREEN(11)` fuel+brew `CONTAINER_SET_DATA`, `lingering_potion poison` throw -> `AREA_EFFECT_CLOUD` + `LEVEL_EVENT(2002)` + `Poison` effect, `potion swiftness` drink -> `Speed` + `glass_bottle` return, procedural Brewing Stand mesh & UI verification, **Phase 20 Section 13**: `rail`+`detector_rail`+`Minecart` `SET_PASSENGERS`/`MOVE_VEHICLE`/`powered=true`, `OakBoat`+`PADDLE_BOAT`, `FishingRod` cast `FISHING_BOBBER` & reel, `/spawnmob horse` tame+`SADDLE`+`DIAMOND_HORSE_ARMOR` `SET_EQUIPMENT`+`MOUNT_SCREEN_OPEN`+`LEAD` `SET_ENTITY_LINK`+3D meshes/Mount Jump Bar UI, and PvP/Respawn)
   - Singleplayer `--singleplayer-local` loopback E2E (`solara-sky --singleplayer-local <port> --world <path> --seed <seed>` verified with `--ping` + `--headless-smoke`)
3. **Continuous Integration (`.github/workflows/ci.yml`):**
   - Verifies **`Format Check`**, **`ubuntu-latest`** (with X11/Wayland/Vulkan headers), and **`windows-latest`** on every push and PR.

---

## 4. Known Scope Limitations (Tracked for Phases `21–45`)

- Nether/End/Boss visuals (`Phases 21–24`), Redstone rendering (`Phases 26–29`), and **Solara Launcher** integration (`Phase 45`) are planned in `PHASES.md` (`Phases 21–45`) and are not marked complete yet.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
