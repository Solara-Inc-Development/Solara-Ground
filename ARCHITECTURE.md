# ARCHITECTURE.md — Solara-Ground Technical Architecture

`Solara-Ground` is a standalone, modular **11-crate** Cargo workspace implementing a native Rust (`wgpu` + `winit`) game client for **Minecraft: Java Edition `26.3` (protocol `777`)**.

---

## 1. Crate Dependency & Layer Map

```mermaid
flowchart TD
    Data["ground-data (Generated 26.3 Registries)"] --> Proto["ground-protocol (Online Auth, Crypto, Packets)"]
    Data --> Effects["ground-effects (Active Potion Buffs & Timers)"]
    Data --> Prog["ground-progression (Armor Defense & XP State)"]
    Data --> World["ground-world (Chunks, Lighting, Greedy Mesher, Physics)"]
    Proto --> World
    Ui["ground-ui (5x7 Pixel Font, HUD, Inventory & Chat)"] --> Render["ground-render (wgpu Mega-Buffer, 3D Entities, Shaders)"]
    Part["ground-particles (3D Break Bursts, Sparks & Rain)"] --> Render
    Effects --> Render
    Prog --> Render
    World --> Render
    Audio["ground-audio (Pure-Rust OGG & sounds.json Mixer)"] --> Client["ground-client (SessionConfig & Multiplayer Runtime)"]
    Proto --> Client
    Render --> Client
```

### Workspace Crates
| Crate | Responsibility |
| :--- | :--- |
| `crates/ground-data` | Generated clean-room MC `26.3` numeric tables (`1,658` items, `161` entity types + hitboxes, `1,991` sounds, `128` particles, `40` mob effect HUD palettes & `46` potion colors/names). |
| `crates/ground-effects` | Client-side active Status Potion Effect tracker across all `40` `Registries.MOB_EFFECT` entries (movement, jump boost, slow falling, Haste/Mining Fatigue, Night Vision, Blindness/Darkness, HUD countdown badges). |
| `crates/ground-progression` | Equipped Armor defense calculator (`SET_PLAYER_INVENTORY` slots `36..=39`) and Player Experience (`SET_EXPERIENCE`) state. |
| `crates/ground-protocol` | `VarInt`, network NBT, zlib framing, online-mode RSA + Mojang session join + `AES-128-CFB8` stream encryption, and Play/Survival client codecs. |
| `crates/ground-world` | `24`-section bit-packed chunk & `4x4x4` biome decoder, `117`-schema block properties, `block_models` runtime JSON `blockstates`/`models` loader, stitched `.mcmeta` `BlockTextureAtlas` + `BiomeColormaps`, 2D Greedy + Non-Cube + Sloped Fluid Mesher (`16`-byte smooth-AO `PackedVoxelVertex`), Mojang `textures` profile decoder & `https://textures.minecraft.net/...` skin/cape loader (`skins.rs`), AABB/sneak/fluid physics, and sub-block + fluid-source DDA raycaster. |
| `crates/ground-ui` | Clean-room `5x7` ASCII bitmap pixel font, Title/Singleplayer/Multiplayer/Options/Pause menus (`options.txt`, `servers.dat`), full two-column `F3` debug overlay, `10` Hearts, `10` Silver Armor icons, `10` Hunger icons, `10` Oxygen Air Bubbles, underwater/on-fire screen overlays, XP bar, durability bars, animated slot glint, potion & enchantment tooltips, interactive mouse Container GUIs (Crafting, Chest, Furnace, Brewing Stand, Enchanting Table, Anvil, Grindstone), Recipe Book sidebar, and `T`/`/` Chat bar. |
| `crates/ground-audio` | Pure-Rust OGG Vorbis (`lewton`) decoder, `sounds.json` asset catalog resolver, polyphonic stereo spatial mixer with `CategoryVolumes` sliders, clean-room 16-bit PCM fallback synthesizer, and non-blocking OS audio playback worker. |
| `crates/ground-particles` | Lightweight 3D voxel block-break bursts, melee combat sparks, love hearts, Bone Meal sparkles, potion splash bursts & swirling area clouds (`LEVEL_EVENT 2002`), and Overworld falling rain streaks. |
| `crates/ground-render` | `wgpu` + `winit` Vulkan/DX12 pipeline, opaque + back-to-front sorted translucent `Mega-Buffer` sub-allocator, frustum culling + `multi_draw_indexed_indirect`, stitched `.mcmeta` animated 2D block atlas, smooth lighting/AO + underwater/lava fog `voxel.wgsl`, GPU scrolling additive enchanted glint pipeline (`glint.wgsl`), `64x64` classic/slim player skin + second layer + `64x32` cape `skin.wgsl` pipeline, `0..=9` mining cracks, `8` 3D Overworld mob models (with baby scaling & sheared Sheep), glowing 3D `EXPERIENCE_ORB`s, `SPLASH_POTION`/`LINGERING_POTION`/`AREA_EFFECT_CLOUD`/tinted `ARROW` visuals, and `F5` camera. |
| `crates/ground-client` | `solara-ground` binary entrypoint, redacted `SessionConfig` interface, Singleplayer `local_server.rs` manager (`127.0.0.1` loopback), and async-to-render bridge. |
| `tools/mc-codegen` | Offline code generator reading official Mojang `--reports` JSON outputs. |

---

## 2. Non-Blocking Concurrency & GPU Pipeline

1. **Async Network Worker (`tokio`):** Handles TCP framing, `AES-128-CFB8` stream decryption, and zlib decompression off the render thread, forwarding typed world/entity events over lock-free channels.
2. **Parallel Chunk Meshing (`rayon`):** Decodes `24`-section paletted chunks, merges coplanar full-cube faces via 2D Greedy Meshing, and emits custom non-cube JSON/procedural model quads with 4-sample smooth lighting & corner AO into cache-line-aligned **`16`-byte `PackedVoxelVertex`** buffers on background worker threads.
3. **Single-VBO GPU Mega-Buffer (`wgpu`):** Sub-allocates chunk meshes inside a unified GPU buffer and submits visible frustum-culled chunks via `multi_draw_indexed_indirect` with zero per-frame vertex buffer re-allocations.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
