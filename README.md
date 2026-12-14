# Solara-Ground

An open-source **Minecraft: Java Edition** client written in native Rust (`wgpu` + `winit`), focused on maximum FPS, low input latency, compact memory usage, and zero garbage-collection stutters.

> **Status:** Active development — **Stage 0, Stage 1 (`Phases 0–18`) & Stage 2 Phases 19–20 Complete** across **11 modular crates** (`41/41` automated tests passing): MC `26.3` (`777`) online-mode protocol, Title Screen + Singleplayer local server launch (`127.0.0.1`) + Multiplayer `servers.dat` list with async pings + Options/Keybinds (`options.txt`) + clickable `Esc` Pause menu + full `F3` Debug Overlay, runtime JSON `blockstates`/`models` loader + dual-path `rayon` 2D greedy, non-cube (incl. crop growth stages, farmland, rails `rail`/`powered_rail`/`detector_rail`/`activator_rail`, brewing stand, enchanting table, anvil & grindstone) & sloped flowing water/lava voxel mesher (`16`-byte smooth-lit vertices), back-to-front sorted translucent fluid pass, stitched `.png.mcmeta` 2D texture atlas, `BiomeColormaps` grass/foliage/water tinting, per-vertex Smooth Lighting & Ambient Occlusion (`voxel.wgsl`), GPU scrolling enchanted glint shader (`glint.wgsl`), single-VBO GPU Mega-Buffer + `multi_draw_indexed_indirect`, underwater/lava fog, `10` oxygen bubbles & animated on-fire overlay, fluid-source bucket raycast, pure-Rust `.ogg` Vorbis (`lewton`) + `sounds.json` spatial stereo audio mixer (`SOUND`/`SOUND_ENTITY`) with per-category volumes, `64x64` classic/slim 3D player skins with outer layer + `64x32` capes fetched strictly from `https://textures.minecraft.net/...`, interactive mouse Container GUIs (`OPEN_SCREEN` / `MOUNT_SCREEN_OPEN` / `CONTAINER_CLICK` / `CONTAINER_BUTTON_CLICK` / `RENAME_ITEM` — Crafting Table, Chest/Double Chest, Furnace/Smoker/Blast Furnace, Brewing Stand with fuel & brew progress bars, Enchanting Table 3-offer cards, Anvil editable rename box & XP cost banner, Grindstone, and Horse/Donkey/Mule Mount Chest Inventory) + Recipe Book sidebar (`PLACE_RECIPE`), MC `26.3` `potion_contents` tooltips, all `40/40` Status Effect HUD badges & physics/mining modifiers (`Haste`, `Conduit Power`, `Mining Fatigue`, `Jump Boost`, `Slow Falling`, `Blindness`/`Darkness`), 3D `SPLASH_POTION`/`LINGERING_POTION`/`AREA_EFFECT_CLOUD`/tinted `ARROW` geometry & `LEVEL_EVENT(2002)` splash particles, 3D Boats + oars, Minecarts + cargo, Equines (saddle/armor/chest) + Mount Jump Bar, Leads + 3D Fishing Bobber + Line, multi-line enchantment tooltips & animated slot glint shimmer, 3D glowing `EXPERIENCE_ORB`s, baby mob scaling & sheared Sheep models, love hearts & Bone Meal particles, block-hardness mining cracks (`0..=9`), durability bars & `Shift` sneak ledge-guard, water swimming & ladder climbing, `F5` third-person camera, 8 3D Overworld mobs + 3D flying arrows, 3D particles & rain, Armor HUD & XP bar, and `T`/`/` live Chat bar.
> **Target Minecraft Version:** Java Edition **26.3** (*Wilderness Bound*, protocol **`777`**)
> **Supported Platforms:** Windows & Linux (Vulkan / DirectX 12)

## Goals

- **100% Standard Java Server Compatibility:** Connects to any standard Java server — Vanilla, Paper, Purpur, Velocity/BungeeCord proxies, or `Solara-Sky`.
- **Online-Mode Security:** Supports official Mojang/Microsoft online-mode sessions with RSA + AES-128-CFB8 stream encryption (designed for integration with **Solara Launcher**).
- **Voxel-First `wgpu` Renderer:** Background multithreaded chunk meshing (`rayon`), runtime `blockstates`/`models` JSON geometry, stitched `.mcmeta` 2D texture atlas, per-vertex smooth lighting + AO, and camera frustum culling.
- **Fast Version Updates:** Built-in `tools/mc-codegen` imports official Mojang data reports (`--reports`) for packet IDs, block states, and registries.

## Workspace Layout

- `crates/ground-data` — Generated MC `26.3` (`777`) items (`1,658`), entity types (`161`) + hitboxes (incl. `SPLASH_POTION`/`LINGERING_POTION`/`AREA_EFFECT_CLOUD`/Boats/Minecarts/Equines/`FISHING_BOBBER`/`LEASH_KNOT`), sound events (`1,991`), particles (`128`), and all `40` mob effect badges + `46` potion color/name palettes
- `crates/ground-effects` — Client-side active Status Potion Effects covering all `40/40` `Registries.MOB_EFFECT` entries (`0..=39`), HUD timer badges, movement (`Speed`/`Slowness`), jump (`Jump Boost`), fall (`Slow Falling`), mining (`Haste`/`Conduit Power`/`Mining Fatigue`), and vision (`Night Vision`, `Blindness`/`Darkness`) modifiers
- `crates/ground-progression` — Client-side equipped Armor defense calculator and Player Experience (`SET_EXPERIENCE`) tracker
- `crates/ground-protocol` — MC `26.3` (`777`) protocol primitives, online-mode session join & AES-128-CFB8 encryption, and Play/Survival client codecs
- `crates/ground-world` — Bit-packed paletted chunks + `4x4x4` biomes, `SectionLight`, runtime JSON `blockstates`/`models` loader, stitched `.mcmeta` `BlockTextureAtlas` & `BiomeColormaps`, dual-path 2D greedy + non-cube + sloped fluid mesher (`16`-byte smooth-AO vertices), Mojang `textures` profile decoder + `64x64`/`64x32` skin & cape loader (`skins.rs`), AABB/fluid/effect physics & DDA raycaster
- `crates/ground-ui` — Clean-room `5x7` bitmap pixel font, Title/Singleplayer/Multiplayer/Options/Pause menus (`options.txt` & `servers.dat`), full two-column `F3` overlay, Survival Hearts/Armor/Hunger/`10` Oxygen Bubbles/XP & Mount Jump Charge Bar, underwater & on-fire overlays, durability bars, animated enchant glint, potion & enchantment tooltips, interactive Container GUIs (Crafting, Chest, Furnace, Brewing Stand, Enchanting Table, Anvil, Grindstone, Mount Chest Inventory), Recipe Book sidebar & chat feed
- `crates/ground-audio` — Pure-Rust OGG Vorbis (`lewton`) decoder, Mojang `sounds.json` catalog resolver, polyphonic stereo spatial mixer with category volume sliders, and clean-room procedural 16-bit PCM fallback
- `crates/ground-particles` — Lightweight 3D voxel block-break bursts, combat hit sparks, love hearts, Bone Meal sparkles, potion splash bursts/clouds (`LEVEL_EVENT 2002`) & Overworld falling rain streaks
- `crates/ground-render` — `wgpu` + `winit` single-VBO Mega-Buffer + `multi_draw_indexed_indirect` renderer, stitched `.mcmeta` animated 2D block atlas, smooth lighting/AO `voxel.wgsl` shader, GPU additive glint shader (`glint.wgsl`), `64x64` classic/slim player skin & cape pipeline (`skin.wgsl`), `0..=9` crack overlays, 11 3D Overworld/equine mob models (baby scaling, sheared Sheep, Horse/Donkey/Mule saddle/armor/chest bags), 3D Boats/ChestBoats & Minecarts, `FISHING_BOBBER` + 3D fishing line & catenary Leash ropes, glowing 3D `EXPERIENCE_ORB`s, `SPLASH_POTION`/`LINGERING_POTION`/`AREA_EFFECT_CLOUD`/tinted `ARROW` visuals, `F5` camera & FPS mouse-look
- `crates/ground-client` — `solara-ground` client binary (`SessionConfig` with redacted token handling, Singleplayer local server manager `local_server.rs` & live multiplayer bridge)
- `tools/mc-codegen` — Code generator from Mojang official `--reports` JSON

## Documentation Index

- [ARCHITECTURE.md](./ARCHITECTURE.md) — Internal multi-crate architecture & GPU pipeline
- [FEATURES.md](./FEATURES.md) — Implemented, partial, and planned feature matrix
- [PHASES.md](./PHASES.md) — Complete `Phase 0` – `Phase 45` development tracker (7 stages)
- [ROADMAP.md](./ROADMAP.md) — Long-term 7-stage, playable-first Vanilla `26.3` parity & optimization roadmap
- [DECISIONS.md](./DECISIONS.md) — Technical Architecture Decision Records (ADRs)
- [TESTING.md](./TESTING.md) — Build/lint/test commands, `41/41` test breakdown & CI validation
- [SECURITY.md](./SECURITY.md) — Credential hygiene, packet/asset isolation & disclosure policy
- [BRANDING.md](./BRANDING.md) — Solara brand guidelines & Mojang EULA compliance
- [CHANGELOG.md](./CHANGELOG.md) — Chronological milestone & commit history

## Building & Testing

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin solara-ground -- --ping 127.0.0.1:25565
```

## Assets & Mojang EULA Compliance

`Solara-Ground` is a clean-room native Rust client and **does not bundle, host, or redistribute any Mojang code or game assets**. Official Minecraft assets (textures, sounds, models) are downloaded directly from Mojang's official servers onto the player's machine by **Solara Launcher** after authenticating a legitimate paid Microsoft/Minecraft account, while only Solara's own Rust client files are delivered from Solara's servers / GitHub Releases.

## License & Legal Notice

Licensed under the **GNU General Public License v3.0** — see [LICENSE](./LICENSE).

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
